//! Рекурсивный подсчёт размера каталога в фоне.

use std::path::Path;

use crate::error::FsError;

/// Предел вложенности, чтобы ссылочные каталоги и петли не подвесили подсчёт.
const MAX_DEPTH: usize = 128;

/// Суммарный размер всех файлов внутри каталога.
///
/// Символические ссылки и reparse points не раскрываются: это защищает от
/// циклов. Нечитаемые вложенные элементы пропускаются, а не роняют подсчёт;
/// ошибка возвращается только для самого каталога.
pub fn directory_size(path: impl AsRef<Path>) -> Result<u64, FsError> {
    let path = path.as_ref();
    let metadata = std::fs::symlink_metadata(path).map_err(|error| FsError::io(path, &error))?;
    if !metadata.is_dir() {
        return Err(FsError::NotADirectory(path.to_path_buf()));
    }
    Ok(sum_dir(path, 0))
}

fn sum_dir(path: &Path, depth: usize) -> u64 {
    if depth >= MAX_DEPTH {
        return 0;
    }
    let Ok(reader) = std::fs::read_dir(path) else {
        return 0;
    };

    let mut total = 0u64;
    for entry in reader.flatten() {
        let entry_path = entry.path();
        let Ok(metadata) = std::fs::symlink_metadata(&entry_path) else {
            continue;
        };
        let file_type = metadata.file_type();
        if file_type.is_symlink() || is_reparse_point(&metadata) {
            continue;
        }
        if file_type.is_dir() {
            total = total.saturating_add(sum_dir(&entry_path, depth + 1));
        } else {
            total = total.saturating_add(metadata.len());
        }
    }
    total
}

#[cfg(target_os = "windows")]
fn is_reparse_point(metadata: &std::fs::Metadata) -> bool {
    use std::os::windows::fs::MetadataExt;
    const FILE_ATTRIBUTE_REPARSE_POINT: u32 = 0x400;
    metadata.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0
}

#[cfg(not(target_os = "windows"))]
fn is_reparse_point(_metadata: &std::fs::Metadata) -> bool {
    false
}
