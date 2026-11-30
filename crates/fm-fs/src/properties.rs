//! Метаданные элемента для окна свойств.

use std::path::{Path, PathBuf};
use std::time::SystemTime;

use fm_core::attributes::{AttributeKind, AttributeSummary};

use crate::boundary::Boundary;
use crate::error::FsError;

/// Тип элемента в терминах окна свойств.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FileKind {
    File,
    Directory,
    Symlink,
    Other,
}

/// Полный набор метаданных, который показывает `Alt+Enter`.
#[derive(Clone, Debug)]
pub struct FileProperties {
    pub path: PathBuf,
    pub kind: FileKind,
    pub size: u64,
    pub created: Option<SystemTime>,
    pub modified: Option<SystemTime>,
    pub accessed: Option<SystemTime>,
    pub readonly: bool,
    /// Windows-атрибуты; на других платформах — `None`.
    pub attributes: Option<u32>,
    /// Права Unix; на других платформах — `None`.
    pub unix_mode: Option<u32>,
    pub link_target: Option<PathBuf>,
}

impl FileProperties {
    pub fn is_dir(&self) -> bool {
        self.kind == FileKind::Directory
    }

    pub fn is_symlink(&self) -> bool {
        self.kind == FileKind::Symlink || self.link_target.is_some()
    }

    #[cfg(target_os = "windows")]
    pub fn attribute(&self, mask: u32) -> bool {
        self.attributes.is_some_and(|value| value & mask != 0)
    }

    #[cfg(not(target_os = "windows"))]
    pub fn attribute(&self, _mask: u32) -> bool {
        false
    }
}

// Атрибуты живут в `fm-core`: их использует и модель правки, и UI.
pub use fm_core::attributes::{
    FILE_ATTRIBUTE_ARCHIVE, FILE_ATTRIBUTE_HIDDEN, FILE_ATTRIBUTE_READONLY,
    FILE_ATTRIBUTE_REPARSE_POINT, FILE_ATTRIBUTE_SYSTEM,
};

/// Читает метаданные, не выходя за границы песочницы.
///
/// Путь проверяется `Boundary`, но метаданные снимаются с исходного пути:
/// иначе `canonicalize` раскрыл бы симлинк и свойства описывали бы цель.
pub fn read_properties(
    boundary: &Boundary,
    path: impl AsRef<Path>,
) -> Result<FileProperties, FsError> {
    let path = path.as_ref();
    boundary.entry(path)?;
    let metadata = std::fs::symlink_metadata(path).map_err(|error| FsError::io(path, &error))?;
    let file_type = metadata.file_type();
    let kind = if file_type.is_symlink() {
        FileKind::Symlink
    } else if file_type.is_dir() {
        FileKind::Directory
    } else if file_type.is_file() {
        FileKind::File
    } else {
        FileKind::Other
    };
    let link_target = if kind == FileKind::Symlink || crate::platform::is_reparse_point(&metadata) {
        std::fs::read_link(path).ok()
    } else {
        None
    };

    Ok(FileProperties {
        path: path.to_path_buf(),
        kind,
        size: metadata.len(),
        created: metadata.created().ok(),
        modified: metadata.modified().ok(),
        accessed: metadata.accessed().ok(),
        readonly: metadata.permissions().readonly(),
        attributes: attributes(&metadata),
        unix_mode: unix_mode(&metadata),
        link_target,
    })
}

/// Читает сводку по набору элементов для пакетной правки.
///
/// Для каждого атрибута считается, у скольких элементов он установлен;
/// даты остаются только если они совпадают у всех. Метаданные снимаются с
/// самой записи, поэтому ссылки не раскрываются.
pub fn read_attribute_summary(
    boundary: &Boundary,
    paths: &[PathBuf],
) -> Result<AttributeSummary, FsError> {
    let mut summary = AttributeSummary {
        total: paths.len(),
        ..AttributeSummary::default()
    };
    let mut first = true;

    for path in paths {
        let path = boundary.entry(path)?;
        let metadata =
            std::fs::symlink_metadata(&path).map_err(|error| FsError::io(&path, &error))?;
        if let Some(attributes) = attributes(&metadata) {
            for kind in AttributeKind::ALL {
                if attributes & kind.mask() != 0 {
                    summary.set_counts[kind.index()] += 1;
                }
            }
        }

        let modified = metadata.modified().ok();
        let created = metadata.created().ok();
        if first {
            summary.modified = modified;
            summary.created = created;
            first = false;
        } else {
            if summary.modified != modified {
                summary.modified = None;
            }
            if summary.created != created {
                summary.created = None;
            }
        }
    }

    Ok(summary)
}

#[cfg(target_os = "windows")]
pub(crate) fn attributes(metadata: &std::fs::Metadata) -> Option<u32> {
    use std::os::windows::fs::MetadataExt;
    Some(metadata.file_attributes())
}

#[cfg(not(target_os = "windows"))]
pub(crate) fn attributes(_metadata: &std::fs::Metadata) -> Option<u32> {
    None
}

#[cfg(unix)]
fn unix_mode(metadata: &std::fs::Metadata) -> Option<u32> {
    use std::os::unix::fs::PermissionsExt;
    Some(metadata.permissions().mode())
}

#[cfg(not(unix))]
fn unix_mode(_metadata: &std::fs::Metadata) -> Option<u32> {
    None
}
