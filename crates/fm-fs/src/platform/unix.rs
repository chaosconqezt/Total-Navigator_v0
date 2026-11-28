//! macOS/Linux-реализация платформенного слоя.

use std::path::Path;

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
