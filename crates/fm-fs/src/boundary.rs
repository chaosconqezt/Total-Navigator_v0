//! Граница файловой системы: песочница или свободный доступ.

use std::path::{Path, PathBuf};

use crate::error::FsError;
use crate::sandbox::{Sandbox, canonicalize_allow_missing};

/// Что ограничивает навигацию и файловые операции.
#[derive(Clone, Debug)]
pub enum Boundary {
    /// Pre-alpha режим: всё остаётся внутри корня.
    Sandbox(Sandbox),
    /// Режим без песочницы: доступен весь диск.
    Unrestricted,
}

impl Boundary {
    pub fn directory(&self, path: impl AsRef<Path>) -> Result<PathBuf, FsError> {
        let path = path.as_ref();
        match self {
            Self::Sandbox(sandbox) => sandbox.directory(path),
            Self::Unrestricted => {
                let path = path
                    .canonicalize()
                    .map_err(|error| FsError::io(path, &error))?;
                if path.is_dir() {
                    Ok(path)
                } else {
                    Err(FsError::NotADirectory(path))
                }
            }
        }
    }

    /// Канонизирует путь, допуская несуществующий хвост.
    pub fn resolve(&self, path: impl AsRef<Path>) -> Result<PathBuf, FsError> {
        let path = path.as_ref();
        match self {
            Self::Sandbox(sandbox) => sandbox.resolve(path),
            Self::Unrestricted => canonicalize_allow_missing(path),
        }
    }

    pub fn existing(&self, path: impl AsRef<Path>) -> Result<PathBuf, FsError> {
        let path = self.resolve(path)?;
        if path.exists() {
            Ok(path)
        } else {
            Err(FsError::NotFound(path))
        }
    }

    /// Путь самой записи: последний компонент не разыменовывается.
    ///
    /// Нужен удалению, переименованию и свойствам: там важна ссылка, а не её
    /// цель, и битая ссылка — тоже существующая запись.
    pub fn entry(&self, path: impl AsRef<Path>) -> Result<PathBuf, FsError> {
        match self {
            Self::Sandbox(sandbox) => sandbox.entry(path),
            Self::Unrestricted => {
                let path = crate::sandbox::canonicalize_parent(path.as_ref())?;
                if std::fs::symlink_metadata(&path).is_ok() {
                    Ok(path)
                } else {
                    Err(FsError::NotFound(path))
                }
            }
        }
    }

    /// Путь новой записи: имя не канонизируется, чтобы сохранить регистр.
    pub fn target(&self, path: impl AsRef<Path>) -> Result<PathBuf, FsError> {
        match self {
            Self::Sandbox(sandbox) => sandbox.target(path),
            Self::Unrestricted => crate::sandbox::canonicalize_parent(path.as_ref()),
        }
    }

    /// Корень песочницы, если она включена.
    pub fn root(&self) -> Option<&Path> {
        match self {
            Self::Sandbox(sandbox) => Some(sandbox.root()),
            Self::Unrestricted => None,
        }
    }

    pub fn is_sandboxed(&self) -> bool {
        matches!(self, Self::Sandbox(_))
    }
}

/// Наивысший предок пути: `C:\` на Windows, `/` на Unix.
pub fn filesystem_root(path: &Path) -> PathBuf {
    path.ancestors()
        .last()
        .map(Path::to_path_buf)
        .unwrap_or_else(|| path.to_path_buf())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn filesystem_root_has_no_parent() {
        let root = filesystem_root(&std::env::temp_dir());
        assert!(root.parent().is_none());
        assert_eq!(filesystem_root(&root), root);
    }
}
