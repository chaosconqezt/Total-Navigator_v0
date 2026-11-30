//! Рекурсивный подсчёт размера каталога в фоне.
//!
//! `directory_size_with` уважает [`CancelToken`]: на каждом элементе проверяет
//! флаг и возвращает [`FsError::Canceled`]. Отмена останавливает остаток, но
//! не откатывает уже посчитанное; отменённый результат не применяется.
//! `directory_size` оставлен тонкой обёрткой без отмены.

use std::path::Path;

use fm_core::CancelToken;

use crate::error::FsError;

/// Предел вложенности, чтобы ссылочные каталоги и петли не подвесили подсчёт.
const MAX_DEPTH: usize = 128;

/// Суммарный размер всех файлов внутри каталога.
///
/// Символические ссылки и reparse points не раскрываются: это защищает от
/// циклов. Нечитаемые вложенные элементы пропускаются, а не роняют подсчёт;
/// ошибка возвращается только для самого каталога.
pub fn directory_size(path: impl AsRef<Path>) -> Result<u64, FsError> {
    // Никогда не отменяемая обёртка: сохраняет прежнее поведение и тесты.
    directory_size_with(path, &CancelToken::new())
}

/// Как [`directory_size`], но уважает отмену.
///
/// Токен проверяется перед чтением каталога и на каждом элементе; при отмене
/// возвращается [`FsError::Canceled`], а не частичная сумма.
pub fn directory_size_with(path: impl AsRef<Path>, cancel: &CancelToken) -> Result<u64, FsError> {
    let path = path.as_ref();
    if cancel.is_cancelled() {
        return Err(FsError::Canceled);
    }
    let metadata = std::fs::symlink_metadata(path).map_err(|error| FsError::io(path, &error))?;
    if !metadata.is_dir() {
        return Err(FsError::NotADirectory(path.to_path_buf()));
    }
    let mut total = 0u64;
    sum_dir(path, 0, cancel, &mut total)?;
    Ok(total)
}

/// Суммирует в `total`; `Err(Canceled)` прерывает обход. Прочие ошибки
/// вложенных элементов по-прежнему пропускаются.
fn sum_dir(
    path: &Path,
    depth: usize,
    cancel: &CancelToken,
    total: &mut u64,
) -> Result<(), FsError> {
    if cancel.is_cancelled() {
        return Err(FsError::Canceled);
    }
    if depth >= MAX_DEPTH {
        return Ok(());
    }
    let Ok(reader) = std::fs::read_dir(path) else {
        return Ok(());
    };

    for entry in reader.flatten() {
        if cancel.is_cancelled() {
            return Err(FsError::Canceled);
        }
        let entry_path = entry.path();
        let Ok(metadata) = std::fs::symlink_metadata(&entry_path) else {
            continue;
        };
        let file_type = metadata.file_type();
        if file_type.is_symlink() || crate::platform::is_reparse_point(&metadata) {
            continue;
        }
        if file_type.is_dir() {
            sum_dir(&entry_path, depth + 1, cancel, total)?;
        } else {
            *total = total.saturating_add(metadata.len());
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use std::fs;

    use super::*;

    /// Уникальный временный каталог; тесты не трогают песочницу.
    fn temp_tree() -> std::path::PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "tn-size-{}-{}",
            std::process::id(),
            fm_core::JobId::next().get()
        ));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).expect("temp tree");
        dir
    }

    #[test]
    fn cancelled_before_start_returns_canceled() {
        let dir = temp_tree();
        fs::write(dir.join("a.txt"), b"hello").expect("write");

        let cancel = CancelToken::new();
        cancel.cancel();
        let result = directory_size_with(&dir, &cancel);

        assert!(matches!(result, Err(FsError::Canceled)));
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn pre_cancelled_on_large_tree_and_no_midway_hook() {
        // Большое дерево + предварительная отмена → `Canceled`, не частичная
        // сумма. ОТДЕЛЬНОГО ТЕСТА НА ОТМЕНУ ПОСЛЕ ПЕРВОГО ФАЙЛА НЕТ:
        // `directory_size_with` не вызывает внешний колбэк, а детерминированно
        // отменить между `read_dir`-итерациями из теста нельзя без тестового
        // хука; флаг `is_cancelled` проверяется на каждом элементе (код виден
        // в `sum_dir`), что и реализует отмену в середине обхода.
        let dir = temp_tree();
        for i in 0..64 {
            let sub = dir.join(format!("d{i:03}"));
            fs::create_dir_all(&sub).expect("mkdir");
            for j in 0..8 {
                fs::write(sub.join(format!("f{j}.txt")), b"x").expect("write");
            }
        }

        let cancel = CancelToken::new();
        cancel.cancel();
        let result = directory_size_with(&dir, &cancel);
        assert!(matches!(result, Err(FsError::Canceled)));

        // Без отмены — полная сумма по тому же дереву.
        let full = directory_size(&dir).expect("size");
        assert_eq!(full, 64 * 8);

        let _ = fs::remove_dir_all(&dir);
    }
}
