//! Копирование, перенос, удаление и создание элементов.
//!
//! Операции синхронные и рассчитаны на вызов из фонового исполнителя GPUI;
//! копирование и перенос проверяют флаг отмены между файлами.

use std::io::Write as _;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use fm_core::{CancelToken, JobProgress};

use crate::boundary::Boundary;
use crate::error::FsError;

/// Контекст длинной операции: отмена и прогресс.
///
/// Репортер вызывается на границах элементов, а не на каждом байте: этого
/// достаточно для статусной строки и будущего диалога прогресса.
pub struct OpContext<'a> {
    cancel: &'a CancelToken,
    report: &'a mut dyn FnMut(JobProgress),
    progress: JobProgress,
}

impl<'a> OpContext<'a> {
    pub fn new(cancel: &'a CancelToken, report: &'a mut dyn FnMut(JobProgress)) -> Self {
        Self {
            cancel,
            report,
            progress: JobProgress::default(),
        }
    }

    pub fn check(&self) -> Result<(), FsError> {
        if self.cancel.is_cancelled() {
            Err(FsError::Canceled)
        } else {
            Ok(())
        }
    }

    pub fn cancel_token(&self) -> &CancelToken {
        self.cancel
    }

    pub fn set_total(&mut self, total: usize) {
        self.progress.items_total = Some(total as u64);
        self.progress.bytes_total = None;
        self.report();
    }

    /// Добавляет элементы к общему счёту операции.
    ///
    /// Счётчики растут по мере обхода источников: каталог сначала измеряется,
    /// затем копируется, поэтому полоса прогресса знает и число файлов, и байты.
    pub fn add_total(&mut self, items: u64, bytes: u64) {
        *self.progress.items_total.get_or_insert(0) += items;
        *self.progress.bytes_total.get_or_insert(0) += bytes;
        self.report();
    }

    /// Засчитывает сразу несколько готовых элементов (пропуск, rename).
    pub fn advance(&mut self, items: u64, bytes: u64) {
        self.progress.items_done += items;
        self.progress.bytes_done += bytes;
        self.report();
    }

    pub fn begin_item(&mut self, path: &Path) {
        self.progress.current = Some(crate::platform::display_path(path));
        self.report();
    }

    pub fn finish_item(&mut self, bytes: u64) {
        self.progress.item_done(bytes);
        self.report();
    }

    pub fn report(&mut self) {
        (self.report)(self.progress.clone());
    }
}

/// Итог пакетной операции.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct OpOutcome {
    pub files: usize,
    pub dirs: usize,
    pub bytes: u64,
    pub skipped: usize,
    /// Источники, которые при переносе остались на месте из-за пропусков:
    /// удалять их нельзя, иначе пропущенный элемент исчезнет с обоих дисков.
    pub kept_sources: usize,
}

impl OpOutcome {
    fn add(&mut self, other: OpOutcome) {
        self.files += other.files;
        self.dirs += other.dirs;
        self.bytes += other.bytes;
        self.skipped += other.skipped;
        self.kept_sources += other.kept_sources;
    }

    pub fn items(&self) -> usize {
        self.files + self.dirs
    }
}

/// Поведение при совпадении имени в каталоге назначения.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ConflictPolicy {
    /// Свободное имя с суффиксом ` (2)`.
    #[default]
    Rename,
    /// Заменить существующий элемент.
    Overwrite,
    /// Не трогать существующий элемент.
    Skip,
}

/// Создаёт каталог и возвращает его путь.
pub fn create_dir(boundary: &Boundary, path: impl AsRef<Path>) -> Result<PathBuf, FsError> {
    let path = boundary.resolve(path)?;
    std::fs::create_dir(&path).map_err(|error| FsError::io(&path, &error))?;
    Ok(path)
}

/// Создаёт пустой файл и возвращает его путь.
pub fn create_file(boundary: &Boundary, path: impl AsRef<Path>) -> Result<PathBuf, FsError> {
    let path = boundary.resolve(path)?;
    std::fs::File::create(&path).map_err(|error| FsError::io(&path, &error))?;
    Ok(path)
}

/// Переименовывает элемент; каталог назначения должен существовать.
///
/// Регистр в имени назначения сохраняется: цель сравнивается с источником по
/// каноническому пути, поэтому `readme.txt` → `README.txt` — это переименование,
/// а не конфликт с самим собой.
pub fn rename(
    boundary: &Boundary,
    from: impl AsRef<Path>,
    to: impl AsRef<Path>,
) -> Result<PathBuf, FsError> {
    let from = boundary.entry(from)?;
    let to = boundary.target(to)?;
    match std::fs::symlink_metadata(&to) {
        Ok(_) if !same_path(&from, &to) => {
            return Err(FsError::Io {
                path: to,
                message: "destination already exists".to_string(),
            });
        }
        Ok(_) if to == from => return Ok(to),
        Ok(_) => {
            // Смена только регистра: прямой rename на нечувствительной к
            // регистру ФС может остаться незамеченным, поэтому идём через
            // временное имя в том же каталоге.
            let Some(parent) = to.parent() else {
                return Err(FsError::Io {
                    path: to,
                    message: "destination has no parent".to_string(),
                });
            };
            let temporary = temporary_path(parent);
            std::fs::rename(&from, &temporary).map_err(|error| FsError::io(&from, &error))?;
            if let Err(error) = std::fs::rename(&temporary, &to) {
                let _ = std::fs::rename(&temporary, &from);
                return Err(FsError::io(&to, &error));
            }
        }
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            std::fs::rename(&from, &to).map_err(|error| FsError::io(&from, &error))?;
        }
        Err(error) => return Err(FsError::io(&to, &error)),
    }
    Ok(to)
}

/// Переименовывает пакет элементов по готовому плану.
///
/// План уже проверен на коллизии, поэтому операция просто идёт построчно и
/// останавливается на первой ошибке: частичный результат виден в панели, а
/// ошибка уходит в статусную строку.
pub fn rename_many(
    boundary: &Boundary,
    plan: &[(PathBuf, PathBuf)],
    context: &mut OpContext<'_>,
) -> Result<OpOutcome, FsError> {
    context.set_total(plan.len());
    let mut outcome = OpOutcome::default();

    for (from, to) in plan {
        context.check()?;
        let source = boundary.entry(from)?;
        let metadata =
            std::fs::symlink_metadata(&source).map_err(|error| FsError::io(&source, &error))?;
        context.begin_item(&source);
        rename(boundary, &source, to)?;
        if metadata.is_dir() {
            outcome.dirs += 1;
        } else {
            outcome.files += 1;
        }
        context.advance(1, 0);
    }

    Ok(outcome)
}

/// Копирует элементы в каталог `target_dir` с выбранной политикой конфликтов.
pub fn copy(
    boundary: &Boundary,
    sources: &[PathBuf],
    target_dir: impl AsRef<Path>,
    policy: ConflictPolicy,
    cancel: &CancelToken,
) -> Result<OpOutcome, FsError> {
    let mut report = |_| {};
    let mut context = OpContext::new(cancel, &mut report);
    copy_with(boundary, sources, target_dir, policy, &mut context)
}

/// Копирование с прогрессом и отменой.
pub fn copy_with(
    boundary: &Boundary,
    sources: &[PathBuf],
    target_dir: impl AsRef<Path>,
    policy: ConflictPolicy,
    context: &mut OpContext<'_>,
) -> Result<OpOutcome, FsError> {
    let target_dir = boundary.directory(target_dir)?;
    let mut outcome = OpOutcome::default();

    for source in sources {
        context.check()?;
        // Копируется сама запись: ссылку переносим ссылкой, не раскрывая цель.
        let source = boundary.entry(source)?;
        let (items, bytes) = measure_source(&source);
        context.add_total(items, bytes);

        let Some(destination) = destination_for(&target_dir, &source, policy)? else {
            outcome.skipped += 1;
            context.advance(items, bytes);
            continue;
        };
        ensure_not_into_itself(&source, &destination)?;
        copy_entry(boundary, &source, &destination, context, &mut outcome)?;
    }

    Ok(outcome)
}

/// Переносит элементы в каталог `target_dir` с выбранной политикой конфликтов.
pub fn move_entries(
    boundary: &Boundary,
    sources: &[PathBuf],
    target_dir: impl AsRef<Path>,
    policy: ConflictPolicy,
    cancel: &CancelToken,
) -> Result<OpOutcome, FsError> {
    let mut report = |_| {};
    let mut context = OpContext::new(cancel, &mut report);
    move_entries_with(boundary, sources, target_dir, policy, &mut context)
}

/// Перенос с прогрессом и отменой.
pub fn move_entries_with(
    boundary: &Boundary,
    sources: &[PathBuf],
    target_dir: impl AsRef<Path>,
    policy: ConflictPolicy,
    context: &mut OpContext<'_>,
) -> Result<OpOutcome, FsError> {
    let target_dir = boundary.directory(target_dir)?;
    let mut outcome = OpOutcome::default();

    for source in sources {
        context.check()?;
        // Перенос работает с самой записью: ссылка должна переехать ссылкой,
        // а не утащить за собой цель.
        let source = boundary.entry(source)?;
        let (items, bytes) = measure_source(&source);
        context.add_total(items, bytes);
        context.begin_item(&source);

        let Some(destination) = destination_for(&target_dir, &source, policy)? else {
            outcome.skipped += 1;
            context.advance(items, bytes);
            continue;
        };
        ensure_not_into_itself(&source, &destination)?;

        // Метаданные снимаем до операции: после успешного rename источник уже
        // не существует и `is_dir`/`metadata` дали бы ложный результат.
        let metadata =
            std::fs::symlink_metadata(&source).map_err(|error| FsError::io(&source, &error))?;
        let overwrite = policy == ConflictPolicy::Overwrite && entry_exists(&destination);

        if overwrite {
            let Some(parent) = destination.parent() else {
                return Err(FsError::Io {
                    path: destination,
                    message: "destination has no parent".to_string(),
                });
            };
            let temporary = temporary_path(parent);
            match std::fs::rename(&source, &temporary) {
                Ok(()) => {
                    if let Err(error) = replace_with(&temporary, &destination) {
                        // Возвращаем источник на место: старая версия назначения
                        // уже восстановлена внутри `replace_with`.
                        let _ = std::fs::rename(&temporary, &source);
                        return Err(error);
                    }
                    record_metadata(&mut outcome, &metadata);
                    context.advance(items, bytes);
                }
                Err(error) if error.kind() == std::io::ErrorKind::CrossesDevices => {
                    move_across_devices(boundary, &source, &destination, context, &mut outcome)?;
                }
                Err(error) => return Err(FsError::io(&source, &error)),
            }
            continue;
        }

        match std::fs::rename(&source, &destination) {
            Ok(()) => {
                record_metadata(&mut outcome, &metadata);
                context.advance(items, bytes);
            }
            Err(error) if error.kind() == std::io::ErrorKind::CrossesDevices => {
                move_across_devices(boundary, &source, &destination, context, &mut outcome)?;
            }
            Err(error) => return Err(FsError::io(&source, &error)),
        }
    }

    Ok(outcome)
}

/// Перенос между дисками: копия, затем удаление источника.
///
/// Источник удаляется только при полной копии. Если внутри дерева что-то
/// пропущено (занятый файл, нет прав, не создалась ссылка), источник остаётся
/// целиком: иначе пропущенный элемент не существовал бы ни в копии, ни в
/// исходном дереве.
fn move_across_devices(
    boundary: &Boundary,
    source: &Path,
    destination: &Path,
    context: &mut OpContext<'_>,
    outcome: &mut OpOutcome,
) -> Result<(), FsError> {
    let mut copied = OpOutcome::default();
    let report = copy_entry(boundary, source, destination, context, &mut copied)?;
    if report.root && report.skipped == 0 {
        remove_one(source)?;
    } else {
        outcome.kept_sources += 1;
    }
    outcome.add(copied);
    Ok(())
}

/// Находит элементы, чьи имена уже заняты в каталоге назначения.
pub fn find_conflicts(
    boundary: &Boundary,
    sources: &[PathBuf],
    target_dir: impl AsRef<Path>,
) -> Result<Vec<PathBuf>, FsError> {
    let target_dir = boundary.directory(target_dir)?;
    let mut conflicts = Vec::new();

    for source in sources {
        let source = boundary.existing(source)?;
        if entry_exists(&target_candidate(&target_dir, &source)?) {
            conflicts.push(source);
        }
    }

    Ok(conflicts)
}

/// Отправляет элементы в системную корзину.
pub fn delete(
    boundary: &Boundary,
    paths: &[PathBuf],
    cancel: &CancelToken,
) -> Result<OpOutcome, FsError> {
    let mut report = |_| {};
    let mut context = OpContext::new(cancel, &mut report);
    delete_with(boundary, paths, &mut context)
}

/// Удаление с прогрессом и отменой.
pub fn delete_with(
    boundary: &Boundary,
    paths: &[PathBuf],
    context: &mut OpContext<'_>,
) -> Result<OpOutcome, FsError> {
    let mut outcome = OpOutcome::default();

    for path in paths {
        context.check()?;
        let path = boundary.entry(path)?;
        let (items, bytes) = measure_source(&path);
        context.add_total(items, bytes);
        context.begin_item(&path);
        let metadata =
            std::fs::symlink_metadata(&path).map_err(|error| FsError::io(&path, &error))?;
        trash::delete(&path).map_err(|error| FsError::Io {
            path: path.clone(),
            message: error.to_string(),
        })?;
        record_metadata(&mut outcome, &metadata);
        context.advance(items, bytes);
    }
    Ok(outcome)
}

/// Записывает текст в существующий файл.
///
/// Запись идёт во временный файл рядом с целевым и подменяет его только после
/// успешного завершения: сбой посреди записи не обрежет старую версию.
pub fn write_text(
    boundary: &Boundary,
    path: impl AsRef<Path>,
    contents: &str,
) -> Result<u64, FsError> {
    let path = boundary.existing(path)?;
    write_bytes_at(&path, contents.as_bytes())?;
    Ok(contents.len() as u64)
}

/// Атомарно пишет байты в существующий файл.
///
/// Временный файл получает права исходного, иначе сохранение из редактора
/// снимало бы с файла «только чтение». `sync_all` доводит содержимое до диска,
/// чтобы сбой питания не оставил нулевой файл при уже удалённом бэкапе.
pub(crate) fn write_bytes_at(path: &Path, contents: &[u8]) -> Result<(), FsError> {
    let Some(parent) = path.parent() else {
        return Err(FsError::Io {
            path: path.to_path_buf(),
            message: "file has no parent".to_string(),
        });
    };
    let permissions = std::fs::metadata(path)
        .ok()
        .map(|metadata| metadata.permissions());
    let temporary = temporary_path(parent);
    let written = (|| -> std::io::Result<()> {
        let mut file = std::fs::File::create(&temporary)?;
        file.write_all(contents)?;
        file.sync_all()?;
        drop(file);
        if let Some(permissions) = permissions {
            std::fs::set_permissions(&temporary, permissions)?;
        }
        Ok(())
    })();
    if let Err(error) = written {
        cleanup(&temporary);
        return Err(FsError::io(path, &error));
    }
    if let Err(error) = replace_with(&temporary, path) {
        cleanup(&temporary);
        return Err(error);
    }
    Ok(())
}

/// Свободное имя в каталоге: `report (2).txt` при занятом `report.txt`.
pub fn unique_path(target_dir: &Path, source: &Path) -> Result<PathBuf, FsError> {
    let candidate = target_candidate(target_dir, source)?;
    if !entry_exists(&candidate) {
        return Ok(candidate);
    }

    let Some(name) = source.file_name() else {
        return Err(FsError::Io {
            path: source.to_path_buf(),
            message: "source has no file name".to_string(),
        });
    };
    let (stem, extension) = split_name(name);
    for suffix in 2..10_000u32 {
        let file_name = match &extension {
            Some(extension) => format!("{stem} ({suffix}).{extension}"),
            None => format!("{stem} ({suffix})"),
        };
        let candidate = target_dir.join(file_name);
        if !entry_exists(&candidate) {
            return Ok(candidate);
        }
    }

    Err(FsError::Io {
        path: target_dir.to_path_buf(),
        message: "no free name available".to_string(),
    })
}

fn target_candidate(target_dir: &Path, source: &Path) -> Result<PathBuf, FsError> {
    let Some(name) = source.file_name() else {
        return Err(FsError::Io {
            path: source.to_path_buf(),
            message: "source has no file name".to_string(),
        });
    };
    Ok(target_dir.join(name))
}

fn destination_for(
    target_dir: &Path,
    source: &Path,
    policy: ConflictPolicy,
) -> Result<Option<PathBuf>, FsError> {
    let candidate = target_candidate(target_dir, source)?;
    match policy {
        ConflictPolicy::Rename => unique_path(target_dir, source).map(Some),
        ConflictPolicy::Skip => Ok((!candidate.exists()).then_some(candidate)),
        ConflictPolicy::Overwrite => {
            if entry_exists(&candidate) && same_path(source, &candidate) {
                Ok(None)
            } else {
                Ok(Some(candidate))
            }
        }
    }
}

/// Существование самой записи: битая ссылка — тоже занятое имя.
fn entry_exists(path: &Path) -> bool {
    std::fs::symlink_metadata(path).is_ok()
}

/// Один и тот же элемент: совпадение после канонизации, когда оба пути есть.
pub fn same_path(a: &Path, b: &Path) -> bool {
    match (a.canonicalize(), b.canonicalize()) {
        (Ok(a), Ok(b)) => a == b,
        _ => a == b,
    }
}

/// Каталог нельзя копировать или переносить внутрь себя: это бесконечная
/// рекурсия при копировании и потеря источника при переносе.
fn ensure_not_into_itself(source: &Path, destination: &Path) -> Result<(), FsError> {
    let is_real_dir = std::fs::symlink_metadata(source)
        .map(|metadata| metadata.is_dir() && !crate::platform::is_link(&metadata))
        .unwrap_or(false);
    if is_real_dir && destination.starts_with(source) {
        return Err(FsError::Io {
            path: destination.to_path_buf(),
            message: "cannot copy or move a directory into itself".to_string(),
        });
    }
    Ok(())
}

fn split_name(name: &std::ffi::OsStr) -> (String, Option<String>) {
    let name = name.to_string_lossy();
    match name.rsplit_once('.') {
        Some((stem, extension)) if !stem.is_empty() && !extension.is_empty() => {
            (stem.to_string(), Some(extension.to_string()))
        }
        _ => (name.into_owned(), None),
    }
}

/// Отчёт о копировании одного элемента: скопирован ли корень и сколько
/// вложенных записей пришлось пропустить.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct CopyReport {
    root: bool,
    skipped: usize,
}

/// Копирует элемент через временное имя рядом с назначением и подменяет
/// назначение только после полного успеха. При ошибке старая версия остаётся
/// нетронутой, а недописанный временный элемент удаляется.
fn copy_entry(
    boundary: &Boundary,
    source: &Path,
    destination: &Path,
    context: &mut OpContext<'_>,
    outcome: &mut OpOutcome,
) -> Result<CopyReport, FsError> {
    let Some(parent) = destination.parent() else {
        return Err(FsError::Io {
            path: destination.to_path_buf(),
            message: "destination has no parent".to_string(),
        });
    };
    let temporary = temporary_path(parent);
    let mut copied = OpOutcome::default();
    let mut ancestors = Vec::new();
    if let Err(error) = copy_one(
        boundary,
        source,
        &temporary,
        context,
        &mut copied,
        &mut ancestors,
    ) {
        cleanup(&temporary);
        return Err(error);
    }
    // Корень не удалось скопировать (например, недоступный файл или ссылка,
    // которую платформа не даёт создать). Временный элемент не подменяет
    // назначение, а перенос не должен удалять источник.
    if copied.files + copied.dirs == 0 {
        cleanup(&temporary);
        outcome.add(copied);
        return Ok(CopyReport {
            root: false,
            skipped: copied.skipped,
        });
    }
    if let Err(error) = replace_with(&temporary, destination) {
        cleanup(&temporary);
        return Err(error);
    }
    outcome.add(copied);
    Ok(CopyReport {
        root: true,
        skipped: copied.skipped,
    })
}

/// Предел вложенности копии: защита от патологических деревьев, если цикл
/// всё же не удалось распознать по каноническим путям.
const MAX_COPY_DEPTH: usize = 128;

fn copy_one(
    boundary: &Boundary,
    source: &Path,
    destination: &Path,
    context: &mut OpContext<'_>,
    outcome: &mut OpOutcome,
    ancestors: &mut Vec<PathBuf>,
) -> Result<(), FsError> {
    if ancestors.len() > MAX_COPY_DEPTH {
        outcome.skipped += 1;
        return Ok(());
    }
    context.check()?;
    // Каждый вложенный путь проходит через границу, но последний компонент
    // не разыменовывается: ссылку копируем ссылкой, а не её целью. Битая или
    // недоступная запись не должна ронять всё дерево.
    let source = match boundary.entry(source) {
        Ok(source) => source,
        Err(_) => {
            outcome.skipped += 1;
            return Ok(());
        }
    };
    let metadata = match std::fs::symlink_metadata(&source) {
        Ok(metadata) => metadata,
        Err(_) => {
            outcome.skipped += 1;
            return Ok(());
        }
    };

    if crate::platform::is_link(&metadata) {
        context.begin_item(&source);
        match copy_link(&source, destination) {
            Ok(()) => {
                outcome.files += 1;
                outcome.bytes += metadata.len();
            }
            Err(_) => outcome.skipped += 1,
        }
        // Обмер считает ссылку одним элементом; засчитываем его и при
        // пропуске, иначе полоса прогресса не дойдёт до конца.
        context.finish_item(metadata.len());
        return Ok(());
    }

    if metadata.is_dir() {
        // Junction на собственный предок: раскрытие зациклило бы
        // копирование. Ссылку не копируем, но и не роняем всю операцию.
        if ancestors.iter().any(|ancestor| ancestor == &source) {
            outcome.skipped += 1;
            return Ok(());
        }
        // Чтение каталога проверяем до создания назначения: недоступный
        // подкаталог не должен оставить пустую копию и оборвать дерево.
        let reader = match std::fs::read_dir(&source) {
            Ok(reader) => reader,
            Err(_) => {
                outcome.skipped += 1;
                return Ok(());
            }
        };
        ancestors.push(source.clone());
        if std::fs::create_dir_all(destination).is_err() {
            ancestors.pop();
            outcome.skipped += 1;
            return Ok(());
        }
        outcome.dirs += 1;
        for entry in reader {
            let entry = match entry {
                Ok(entry) => entry,
                Err(_) => {
                    outcome.skipped += 1;
                    continue;
                }
            };
            let child_destination = destination.join(entry.file_name());
            copy_one(
                boundary,
                &entry.path(),
                &child_destination,
                context,
                outcome,
                ancestors,
            )?;
        }
        ancestors.pop();
        Ok(())
    } else {
        context.begin_item(&source);
        match std::fs::copy(&source, destination) {
            Ok(_) => {
                outcome.files += 1;
                outcome.bytes += metadata.len();
            }
            Err(_) => {
                // Не оставляем в дереве недописанный файл.
                cleanup(destination);
                outcome.skipped += 1;
            }
        }
        // Обмер уже учёл этот файл: даже пропуск должен двигать прогресс.
        context.finish_item(metadata.len());
        Ok(())
    }
}

/// Пересоздаёт ссылку в назначении, не читая её цель.
///
/// Именно поэтому ссылка за пределы песочницы безопасна: канонизация
/// проверяет только путь самой записи, а цель остаётся строкой.
fn copy_link(source: &Path, destination: &Path) -> Result<(), FsError> {
    let target = std::fs::read_link(source).map_err(|error| FsError::io(source, &error))?;

    #[cfg(unix)]
    {
        std::os::unix::fs::symlink(&target, destination)
            .map_err(|error| FsError::io(destination, &error))
    }

    #[cfg(windows)]
    {
        // Битая ссылка не даёт определить тип цели: создаём файловую ссылку,
        // она же подходит для ссылки на несуществующий файл.
        let is_dir = std::fs::metadata(source)
            .map(|metadata| metadata.is_dir())
            .unwrap_or(false);
        if is_dir {
            std::os::windows::fs::symlink_dir(&target, destination)
                .map_err(|error| FsError::io(destination, &error))
        } else {
            std::os::windows::fs::symlink_file(&target, destination)
                .map_err(|error| FsError::io(destination, &error))
        }
    }

    #[cfg(not(any(unix, windows)))]
    {
        let _ = (target, destination);
        Err(FsError::Io {
            path: source.to_path_buf(),
            message: "copying links is not supported on this platform".to_string(),
        })
    }
}

/// Считает файлы и байты источника для полосы прогресса.
///
/// Ошибки чтения здесь не фатальны: сама операция сообщит о них точнее, а
/// счётчик к этому моменту может быть лишь приблизительным. Ссылки и reparse
/// points считаются одним элементом и не раскрываются, иначе junction на
/// предка зациклил бы обмер.
fn measure_source(path: &Path) -> (u64, u64) {
    measure_entry(path, 0)
}

fn measure_entry(path: &Path, depth: usize) -> (u64, u64) {
    if depth > MAX_COPY_DEPTH {
        return (1, 0);
    }
    match std::fs::symlink_metadata(path) {
        Ok(metadata) if crate::platform::is_link(&metadata) => (1, metadata.len()),
        Ok(metadata) if metadata.is_dir() => {
            let mut items = 0;
            let mut bytes = 0;
            if let Ok(reader) = std::fs::read_dir(path) {
                for entry in reader.flatten() {
                    let (child_items, child_bytes) = measure_entry(&entry.path(), depth + 1);
                    items += child_items;
                    bytes += child_bytes;
                }
            }
            (items, bytes)
        }
        Ok(metadata) => (1, metadata.len()),
        Err(_) => (1, 0),
    }
}

/// Уникальное временное имя в том же каталоге, чтобы финальный rename не
/// пересекал границу файловой системы.
fn temporary_path(parent: &Path) -> PathBuf {
    static COUNTER: AtomicU64 = AtomicU64::new(0);
    loop {
        let counter = COUNTER.fetch_add(1, Ordering::Relaxed);
        let candidate = parent.join(format!(".tn-tmp-{}-{counter}", std::process::id()));
        // `exists()` следует за симлинком и пропустил бы битую ссылку,
        // созданную заранее; `symlink_metadata` видит саму запись.
        match std::fs::symlink_metadata(&candidate) {
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => return candidate,
            _ => {}
        }
    }
}

/// Атомарно подменяет назначение готовым временным элементом.
///
/// На Unix файл заменяется одним `rename`, поэтому сбой питания не оставляет
/// окно между «старое удалено» и «новое поставлено». Резервное имя нужно только
/// для каталога (rename не заменит непустой каталог) и для Windows, где
/// `rename` не перезаписывает read-only назначение. После успеха каталог
/// синхронизируется, чтобы запись пережила отключение питания.
fn replace_with(source: &Path, destination: &Path) -> Result<(), FsError> {
    let existing = match std::fs::symlink_metadata(destination) {
        Ok(metadata) => Some(metadata),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => None,
        Err(error) => return Err(FsError::io(destination, &error)),
    };

    let directory_target = existing.as_ref().is_some_and(std::fs::Metadata::is_dir);
    #[cfg(windows)]
    let readonly_target = existing
        .as_ref()
        .is_some_and(|metadata| metadata.permissions().readonly());

    #[cfg(windows)]
    let requires_backup = directory_target || readonly_target;
    // На Unix каталог тоже требует резервного имени: rename не заменяет
    // непустой каталог. Для файлов остаётся один rename.
    #[cfg(not(windows))]
    let requires_backup = directory_target;

    if !requires_backup {
        std::fs::rename(source, destination).map_err(|error| FsError::io(destination, &error))?;
        return sync_parent(destination);
    }

    let Some(parent) = destination.parent() else {
        return Err(FsError::Io {
            path: destination.to_path_buf(),
            message: "destination has no parent".to_string(),
        });
    };
    let backup = temporary_path(parent);
    std::fs::rename(destination, &backup).map_err(|error| FsError::io(destination, &error))?;
    match std::fs::rename(source, destination) {
        Ok(()) => {
            cleanup(&backup);
            sync_parent(destination)
        }
        Err(error) => {
            let _ = std::fs::rename(&backup, destination);
            Err(FsError::io(destination, &error))
        }
    }
}

/// Доводит запись каталога до диска. На Windows каталог нельзя открыть
/// обычным `File::open`, поэтому шаг выполняется только на Unix.
fn sync_parent(path: &Path) -> Result<(), FsError> {
    #[cfg(unix)]
    {
        if let Some(parent) = path.parent() {
            let directory =
                std::fs::File::open(parent).map_err(|error| FsError::io(parent, &error))?;
            directory
                .sync_all()
                .map_err(|error| FsError::io(parent, &error))?;
        }
    }
    let _ = path;
    Ok(())
}

fn cleanup(path: &Path) {
    if remove_one(path).is_ok() {
        return;
    }
    // Read-only файл на Windows не удаляется: снимаем защиту и пробуем ещё раз.
    // На Unix `set_readonly(false)` сделал бы файл доступным всему миру, поэтому
    // этот обход существует только для Windows.
    #[cfg(target_os = "windows")]
    {
        let Ok(metadata) = std::fs::symlink_metadata(path) else {
            return;
        };
        let mut permissions = metadata.permissions();
        if permissions.readonly() {
            // Ветка существует только на Windows, где `readonly(false)`
            // означает «снять атрибут R», а не «сделать world-writable».
            #[allow(clippy::permissions_set_readonly_false)]
            permissions.set_readonly(false);
            let _ = std::fs::set_permissions(path, permissions);
            let _ = remove_one(path);
        }
    }
}

fn record_metadata(outcome: &mut OpOutcome, metadata: &std::fs::Metadata) {
    if metadata.is_dir() {
        outcome.dirs += 1;
    } else {
        outcome.files += 1;
        outcome.bytes += metadata.len();
    }
}

fn remove_one(path: &Path) -> Result<(), FsError> {
    let metadata = std::fs::symlink_metadata(path).map_err(|error| FsError::io(path, &error))?;
    if metadata.is_dir() {
        std::fs::remove_dir_all(path).map_err(|error| FsError::io(path, &error))
    } else {
        std::fs::remove_file(path).map_err(|error| FsError::io(path, &error))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sandbox::Sandbox;
    use std::fs;

    struct TempDir {
        path: PathBuf,
    }

    impl TempDir {
        fn new(name: &str) -> Self {
            let unique = format!(
                "fm-ops-{}-{}-{:?}",
                name,
                std::process::id(),
                std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .map(|duration| duration.as_nanos())
                    .unwrap_or_default()
            );
            let path = std::env::temp_dir().join(unique);
            fs::create_dir_all(&path).expect("create temp dir");
            Self { path }
        }

        fn boundary(&self) -> Boundary {
            Boundary::Sandbox(Sandbox::new(&self.path).expect("sandbox"))
        }
    }

    impl Drop for TempDir {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.path);
        }
    }

    #[test]
    fn cancel_between_sources_keeps_completed_items() {
        let temp = TempDir::new("cancel");
        let boundary = temp.boundary();
        let first = temp.path.join("a.txt");
        let second = temp.path.join("b.txt");
        fs::write(&first, b"a").expect("write first");
        fs::write(&second, b"b").expect("write second");
        let target = temp.path.join("dst");
        fs::create_dir(&target).expect("target");

        let cancel = CancelToken::new();
        let mut report = |progress: JobProgress| {
            if progress.items_done == 1 {
                cancel.cancel();
            }
        };
        let mut context = OpContext::new(&cancel, &mut report);
        let result = copy_with(
            &boundary,
            &[first, second],
            &target,
            ConflictPolicy::Rename,
            &mut context,
        );

        assert!(matches!(result, Err(FsError::Canceled)));
        assert!(target.join("a.txt").exists());
        assert!(!target.join("b.txt").exists());
    }

    #[test]
    fn move_across_devices_keeps_the_source_when_something_was_skipped() {
        let temp = TempDir::new("cross-device-skip");
        let boundary = temp.boundary();
        let source = temp.path.join("tree");
        fs::create_dir(&source).expect("source tree");
        fs::write(source.join("keep.txt"), b"keep").expect("keep");
        let blocked = source.join("blocked.txt");
        fs::write(&blocked, b"blocked").expect("blocked");

        // Делаем один файл недоступным для чтения. Windows держит его
        // открытым без share-режима, Unix снимает права.
        #[cfg(windows)]
        let _lock = {
            use std::os::windows::fs::OpenOptionsExt as _;
            match fs::OpenOptions::new()
                .read(true)
                .share_mode(0)
                .open(&blocked)
            {
                Ok(file) => file,
                Err(_) => return,
            }
        };
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt as _;
            if fs::set_permissions(&blocked, fs::Permissions::from_mode(0o000)).is_err()
                || fs::File::open(&blocked).is_ok()
            {
                // Root или ФС без прав: сценарий невоспроизводим.
                return;
            }
        }
        #[cfg(not(any(unix, windows)))]
        return;

        let destination = temp.path.join("dst").join("tree");
        fs::create_dir(temp.path.join("dst")).expect("target");
        let cancel = CancelToken::new();
        let mut report = |_| {};
        let mut context = OpContext::new(&cancel, &mut report);
        let mut outcome = OpOutcome::default();
        move_across_devices(&boundary, &source, &destination, &mut context, &mut outcome)
            .expect("copy plus keep");

        assert!(source.exists(), "source tree must stay in place");
        assert!(source.join("blocked.txt").exists());
        assert!(destination.join("keep.txt").exists());
        assert!(!destination.join("blocked.txt").exists());
        assert_eq!(outcome.kept_sources, 1);
        assert!(outcome.skipped > 0);
    }
}
