//! Типизированные ошибки файловых операций.
//!
//! UI сам выбирает формулировку: варианты ошибки стабильны, текст — нет.

use std::io;
use std::path::{Path, PathBuf};

/// Ошибка чтения или изменения файловой системы.
#[derive(Debug)]
pub enum FsError {
    NotFound(PathBuf),
    NotADirectory(PathBuf),
    NotText(PathBuf),
    PermissionDenied(PathBuf),
    OutsideSandbox {
        path: PathBuf,
        root: PathBuf,
    },
    /// Файл изменился между построением индекса и чтением.
    Changed(PathBuf),
    Canceled,
    Watch(String),
    Io {
        path: PathBuf,
        message: String,
    },
}

impl FsError {
    /// Ошибка ввода-вывода с сохранением пути и текста ОС.
    pub fn io(path: impl Into<PathBuf>, error: &io::Error) -> Self {
        let path = path.into();
        match error.kind() {
            io::ErrorKind::NotFound => Self::NotFound(path),
            io::ErrorKind::PermissionDenied => Self::PermissionDenied(path),
            _ => Self::Io {
                path,
                message: error.to_string(),
            },
        }
    }

    /// Путь, к которому относится ошибка.
    pub fn path(&self) -> Option<&Path> {
        match self {
            Self::NotFound(path)
            | Self::NotADirectory(path)
            | Self::NotText(path)
            | Self::PermissionDenied(path)
            | Self::Io { path, .. } => Some(path),
            Self::OutsideSandbox { path, .. } => Some(path),
            Self::Changed(path) => Some(path),
            Self::Canceled => None,
            Self::Watch(_) => None,
        }
    }
}

impl std::fmt::Display for FsError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::NotFound(path) => write!(f, "not found: {}", path.display()),
            Self::NotADirectory(path) => write!(f, "not a directory: {}", path.display()),
            Self::NotText(path) => write!(f, "not a text file: {}", path.display()),
            Self::PermissionDenied(path) => write!(f, "permission denied: {}", path.display()),
            Self::OutsideSandbox { path, root } => write!(
                f,
                "outside the sandbox: {} (root {})",
                path.display(),
                root.display()
            ),
            Self::Canceled => write!(f, "operation canceled"),
            Self::Changed(path) => write!(f, "file changed: {}", path.display()),
            Self::Watch(message) => write!(f, "watcher: {message}"),
            Self::Io { path, message } => write!(f, "{}: {message}", path.display()),
        }
    }
}

impl std::error::Error for FsError {}
