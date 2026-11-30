//! macOS/Linux-реализация платформенного слоя.

use std::path::Path;
use std::time::SystemTime;

use crate::error::FsError;

/// Открывает файл или каталог приложением по умолчанию.
pub fn open_path(path: &Path) -> Result<(), FsError> {
    #[cfg(target_os = "macos")]
    let opener = "open";
    #[cfg(not(target_os = "macos"))]
    let opener = "xdg-open";

    std::process::Command::new(opener)
        .arg(path)
        .spawn()
        .map(|_| ())
        .map_err(|error| FsError::io(path, &error))
}

/// Путь для показа пользователю; на Unix служебных префиксов нет.
pub fn display_path(path: &Path) -> String {
    path.display().to_string()
}

/// На Unix reparse points в смысле Windows отсутствуют: любую ссылку
/// покрывает `file_type().is_symlink()`.
pub fn is_reparse_point(_metadata: &std::fs::Metadata) -> bool {
    false
}

/// Windows-атрибуты на Unix не поддерживаются; диалог правки отключён.
pub fn set_file_attributes(path: &Path, _attributes: u32) -> Result<(), FsError> {
    Err(FsError::Io {
        path: path.to_path_buf(),
        message: "file attributes are not supported on this platform".to_string(),
    })
}

/// Времена файла на Unix меняются отдельной задачей вместе с правами.
pub fn set_file_times(
    path: &Path,
    _created: Option<SystemTime>,
    _modified: Option<SystemTime>,
) -> Result<(), FsError> {
    Err(FsError::Io {
        path: path.to_path_buf(),
        message: "file times are not supported on this platform yet".to_string(),
    })
}
