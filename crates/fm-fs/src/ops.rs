//! Копирование, перенос, удаление и создание элементов.
//!
//! Операции синхронные и рассчитаны на вызов из фонового исполнителя GPUI;
//! копирование и перенос проверяют флаг отмены между файлами.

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
}

impl OpOutcome {
    fn add(&mut self, other: OpOutcome) {
        self.files += other.files;
        self.dirs += other.dirs;
        self.bytes += other.bytes;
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
pub fn rename(
    boundary: &Boundary,
    from: impl AsRef<Path>,
    to: impl AsRef<Path>,
) -> Result<PathBuf, FsError> {
    let from = boundary.existing(from)?;
    let to = boundary.resolve(to)?;
    if to.exists() {
        return Err(FsError::Io {
            path: to,
            message: "destination already exists".to_string(),
        });
    }
    std::fs::rename(&from, &to).map_err(|error| FsError::io(&from, &error))?;
    Ok(to)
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
    context.set_total(sources.len());

    for source in sources {
        context.check()?;
        let source = boundary.existing(source)?;
        context.begin_item(&source);
        let before = outcome.bytes;

        let Some(destination) = destination_for(&target_dir, &source, policy)? else {
            outcome.skipped += 1;
            context.finish_item(0);
            continue;
        };
        ensure_not_into_itself(&source, &destination)?;
        copy_entry(
            boundary,
            &source,
            &destination,
            context.cancel_token(),
            &mut outcome,
        )?;
        context.finish_item(outcome.bytes.saturating_sub(before));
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
    context.set_total(sources.len());

    for source in sources {
        context.check()?;
        let source = boundary.existing(source)?;
        context.begin_item(&source);
        let before = outcome.bytes;
        let Some(destination) = destination_for(&target_dir, &source, policy)? else {
            outcome.skipped += 1;
            context.finish_item(0);
            continue;
        };
        ensure_not_into_itself(&source, &destination)?;

        // Метаданные снимаем до операции: после успешного rename источник уже
        // не существует и `is_dir`/`metadata` дали бы ложный результат.
        let metadata =
            std::fs::symlink_metadata(&source).map_err(|error| FsError::io(&source, &error))?;
        let overwrite = policy == ConflictPolicy::Overwrite && destination.exists();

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
                }
                Err(error) if error.kind() == std::io::ErrorKind::CrossesDevices => {
                    let mut copied = OpOutcome::default();
                    copy_entry(
                        boundary,
                        &source,
                        &destination,
                        context.cancel_token(),
                        &mut copied,
                    )?;
                    remove_one(&source)?;
                    outcome.add(copied);
                }
                Err(error) => return Err(FsError::io(&source, &error)),
            }
            context.finish_item(outcome.bytes.saturating_sub(before));
            continue;
        }

        match std::fs::rename(&source, &destination) {
            Ok(()) => record_metadata(&mut outcome, &metadata),
            Err(error) if error.kind() == std::io::ErrorKind::CrossesDevices => {
                let mut copied = OpOutcome::default();
                copy_entry(
                    boundary,
                    &source,
                    &destination,
                    context.cancel_token(),
                    &mut copied,
                )?;
                remove_one(&source)?;
                outcome.add(copied);
            }
            Err(error) => return Err(FsError::io(&source, &error)),
        }
        context.finish_item(outcome.bytes.saturating_sub(before));
    }

    Ok(outcome)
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
        if target_candidate(&target_dir, &source)?.exists() {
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
    context.set_total(paths.len());

    for path in paths {
        context.check()?;
        let path = boundary.existing(path)?;
        context.begin_item(&path);
        let before = outcome.bytes;
        let metadata =
            std::fs::symlink_metadata(&path).map_err(|error| FsError::io(&path, &error))?;
        trash::delete(&path).map_err(|error| FsError::Io {
            path: path.clone(),
            message: error.to_string(),
        })?;
        record_metadata(&mut outcome, &metadata);
        context.finish_item(outcome.bytes.saturating_sub(before));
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
pub(crate) fn write_bytes_at(path: &Path, contents: &[u8]) -> Result<(), FsError> {
    let Some(parent) = path.parent() else {
        return Err(FsError::Io {
            path: path.to_path_buf(),
            message: "file has no parent".to_string(),
        });
    };
    let temporary = temporary_path(parent);
    if let Err(error) = std::fs::write(&temporary, contents) {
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
    if !candidate.exists() {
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
        if !candidate.exists() {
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
            if candidate.exists() && same_path(source, &candidate) {
                Ok(None)
            } else {
                Ok(Some(candidate))
            }
        }
    }
}

/// Один и тот же элемент: совпадение после канонизации, когда оба пути есть.
fn same_path(a: &Path, b: &Path) -> bool {
    match (a.canonicalize(), b.canonicalize()) {
        (Ok(a), Ok(b)) => a == b,
        _ => a == b,
    }
}

/// Каталог нельзя копировать или переносить внутрь себя: это бесконечная
/// рекурсия при копировании и потеря источника при переносе.
fn ensure_not_into_itself(source: &Path, destination: &Path) -> Result<(), FsError> {
    if source.is_dir() && destination.starts_with(source) {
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

/// Копирует элемент через временное имя рядом с назначением и подменяет
/// назначение только после полного успеха. При ошибке старая версия остаётся
/// нетронутой, а недописанный временный элемент удаляется.
fn copy_entry(
    boundary: &Boundary,
    source: &Path,
    destination: &Path,
    cancel: &CancelToken,
    outcome: &mut OpOutcome,
) -> Result<(), FsError> {
    let Some(parent) = destination.parent() else {
        return Err(FsError::Io {
            path: destination.to_path_buf(),
            message: "destination has no parent".to_string(),
        });
    };
    let temporary = temporary_path(parent);
    let mut copied = OpOutcome::default();
    if let Err(error) = copy_one(boundary, source, &temporary, cancel, &mut copied) {
        cleanup(&temporary);
        return Err(error);
    }
    if let Err(error) = replace_with(&temporary, destination) {
        cleanup(&temporary);
        return Err(error);
    }
    outcome.add(copied);
    Ok(())
}

fn copy_one(
    boundary: &Boundary,
    source: &Path,
    destination: &Path,
    cancel: &CancelToken,
    outcome: &mut OpOutcome,
) -> Result<(), FsError> {
    check_canceled(cancel)?;
    // Каждый вложенный путь проходит через границу: симлинк или junction
    // внутри копируемого каталога не должен вывести чтение за пределы песочницы.
    let source = boundary.existing(source)?;
    let metadata =
        std::fs::symlink_metadata(&source).map_err(|error| FsError::io(&source, &error))?;

    if metadata.is_dir() {
        std::fs::create_dir_all(destination).map_err(|error| FsError::io(destination, &error))?;
        outcome.dirs += 1;
        let reader = std::fs::read_dir(&source).map_err(|error| FsError::io(&source, &error))?;
        for entry in reader {
            let entry = entry.map_err(|error| FsError::io(&source, &error))?;
            let child_destination = destination.join(entry.file_name());
            copy_one(boundary, &entry.path(), &child_destination, cancel, outcome)?;
        }
        Ok(())
    } else {
        std::fs::copy(&source, destination).map_err(|error| FsError::io(&source, &error))?;
        outcome.files += 1;
        outcome.bytes += metadata.len();
        Ok(())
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
/// Существующее назначение сначала уводится в резервное имя, поэтому при
/// сбое финального rename старая версия возвращается на место.
fn replace_with(source: &Path, destination: &Path) -> Result<(), FsError> {
    if !destination.exists() {
        return std::fs::rename(source, destination)
            .map_err(|error| FsError::io(destination, &error));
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
            Ok(())
        }
        Err(error) => {
            let _ = std::fs::rename(&backup, destination);
            Err(FsError::io(destination, &error))
        }
    }
}

fn cleanup(path: &Path) {
    let _ = remove_one(path);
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

fn check_canceled(cancel: &CancelToken) -> Result<(), FsError> {
    if cancel.is_cancelled() {
        Err(FsError::Canceled)
    } else {
        Ok(())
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
}
