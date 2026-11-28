//! Windows-реализация платформенного слоя.

use std::path::Path;

use crate::error::FsError;

/// Открывает файл или каталог приложением по умолчанию.
///
/// `explorer.exe` вызывается без оболочки, поэтому имя файла не может
/// превратиться в команду.
pub fn open_path(path: &Path) -> Result<(), FsError> {
    std::process::Command::new("explorer.exe")
        .arg(path)
        .spawn()
        .map(|_| ())
        .map_err(|error| FsError::io(path, &error))
}

/// Путь для показа пользователю: без служебного verbatim-префикса `\\?\`.
pub fn display_path(path: &Path) -> String {
    let text = path.display().to_string();
    if let Some(rest) = text.strip_prefix(r"\\?\UNC\") {
        return format!(r"\\{rest}");
    }
    text.strip_prefix(r"\\?\").unwrap_or(&text).to_string()
}
