//! Песочница pre-alpha: все пути обязаны оставаться внутри корня.
//!
//! Проверка идёт по каноническим путям, поэтому `..` и символические ссылки не
//! позволяют выйти за пределы корня.

use std::path::{Component, Path, PathBuf};

use crate::error::FsError;

/// Корень, за который приложение не выпускает пользователя.
#[derive(Clone, Debug)]
pub struct Sandbox {
    root: PathBuf,
}

impl Sandbox {
    /// Открывает существующий каталог песочницы.
    pub fn new(root: impl AsRef<Path>) -> Result<Self, FsError> {
        let root = root.as_ref();
        let root = root
            .canonicalize()
            .map_err(|error| FsError::io(root, &error))?;
        if !root.is_dir() {
            return Err(FsError::NotADirectory(root));
        }
        Ok(Self { root })
    }

    /// Открывает песочницу, создавая каталог при первом запуске.
    pub fn open_or_create(root: impl AsRef<Path>) -> Result<Self, FsError> {
        let root = root.as_ref();
        if !root.exists() {
            std::fs::create_dir_all(root).map_err(|error| FsError::io(root, &error))?;
        }
        Self::new(root)
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    /// Канонизирует путь и проверяет, что он внутри корня.
    ///
    /// Несуществующий хвост (новый файл или каталог) проверяется через
    /// канонизацию ближайшего существующего родителя.
    pub fn resolve(&self, path: impl AsRef<Path>) -> Result<PathBuf, FsError> {
        let path = path.as_ref();
        let canonical = canonicalize_allow_missing(path)?;
        self.ensure_within(canonical)
    }

    /// Проверяет уже канонизированный путь.
    pub fn ensure_within(&self, canonical: PathBuf) -> Result<PathBuf, FsError> {
        if canonical.starts_with(&self.root) {
            Ok(canonical)
        } else {
            Err(FsError::OutsideSandbox {
                path: canonical,
                root: self.root.clone(),
            })
        }
    }

    /// Для чтения каталога: путь обязан существовать и быть каталогом.
    pub fn directory(&self, path: impl AsRef<Path>) -> Result<PathBuf, FsError> {
        let path = self.resolve(path)?;
        if path.is_dir() {
            Ok(path)
        } else {
            Err(FsError::NotADirectory(path))
        }
    }

    /// Для операций, которые не должны молча перезаписывать каталог.
    pub fn existing(&self, path: impl AsRef<Path>) -> Result<PathBuf, FsError> {
        let path = self.resolve(path)?;
        if path.exists() {
            Ok(path)
        } else {
            Err(FsError::NotFound(path))
        }
    }

    /// Для операций над самой записью: удаление, переименование, свойства.
    ///
    /// Последний компонент не канонизируется, поэтому символическая ссылка
    /// остаётся ссылкой, а битая ссылка не превращается в `NotFound`. Границу
    /// проверяет её каталог.
    pub fn entry(&self, path: impl AsRef<Path>) -> Result<PathBuf, FsError> {
        let path = self.target(path)?;
        if std::fs::symlink_metadata(&path).is_ok() {
            Ok(path)
        } else {
            Err(FsError::NotFound(path))
        }
    }

    /// Путь записи, которой ещё может не быть: имя сохраняется как введено,
    /// проверяется и канонизируется только каталог.
    pub fn target(&self, path: impl AsRef<Path>) -> Result<PathBuf, FsError> {
        let path = canonicalize_parent(path.as_ref())?;
        self.ensure_within(path)
    }
}

/// Путь песочницы по умолчанию для текущей платформы.
#[cfg(target_os = "windows")]
pub fn default_root() -> PathBuf {
    PathBuf::from(r"C:\vibecode\Copirust\sandbox")
}

/// Путь песочницы по умолчанию для текущей платформы.
#[cfg(not(target_os = "windows"))]
pub fn default_root() -> PathBuf {
    PathBuf::from("/vibecode/Copirust/sandbox")
}

/// Нормализует путь, не разыменовывая последний компонент.
///
/// Так адресуется сама запись каталога: символическая ссылка остаётся ссылкой,
/// а её цель не подменяет путь.
pub(crate) fn canonicalize_parent(path: &Path) -> Result<PathBuf, FsError> {
    let Some(name) = path.file_name() else {
        return canonicalize_allow_missing(path);
    };
    let parent = path.parent().unwrap_or_else(|| Path::new(""));
    let parent = if parent.as_os_str().is_empty() {
        Path::new(".")
    } else {
        parent
    };
    let parent = canonicalize_allow_missing(parent)?;
    Ok(parent.join(name))
}

pub(crate) fn canonicalize_allow_missing(path: &Path) -> Result<PathBuf, FsError> {
    match path.canonicalize() {
        Ok(canonical) => Ok(canonical),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            // Канонизируем ближайшего существующего предка, а несуществующий
            // хвост нормализуем лексически: иначе `missing/../../outside`
            // прошёл бы проверку `starts_with`, хотя ОС уведёт его из корня.
            for ancestor in path.ancestors().skip(1) {
                match ancestor.canonicalize() {
                    Ok(base) => {
                        let suffix = path
                            .strip_prefix(ancestor)
                            .map_err(|_| FsError::NotFound(path.to_path_buf()))?;
                        return Ok(append_normalized(base, suffix));
                    }
                    Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
                    Err(error) => return Err(FsError::io(ancestor, &error)),
                }
            }
            Err(FsError::NotFound(path.to_path_buf()))
        }
        Err(error) => Err(FsError::io(path, &error)),
    }
}

/// Добавляет к существующему пути хвост, разворачивая `.` и `..` на месте.
fn append_normalized(mut base: PathBuf, suffix: &Path) -> PathBuf {
    for component in suffix.components() {
        match component {
            Component::CurDir => {}
            Component::ParentDir => {
                base.pop();
            }
            Component::Normal(name) => base.push(name),
            Component::RootDir => base.push(Path::new(std::path::MAIN_SEPARATOR_STR)),
            Component::Prefix(prefix) => base = PathBuf::from(prefix.as_os_str()),
        }
    }
    base
}
