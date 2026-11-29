//! Источник содержимого панели: обычный каталог или виртуальный список.
//!
//! Сортировка, фильтр, курсор и отметки остаются у `PaneTab`; источник решает,
//! есть ли строка «..», куда ведёт Enter, что показывать в заголовке и за чем
//! следить watcher'ом.

use std::path::{Path, PathBuf};

/// Куда смотрит watcher панели.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WatchTarget {
    pub path: PathBuf,
    pub recursive: bool,
}

/// Откуда взялся список строк.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum PaneSource {
    /// Обычный каталог на диске.
    Directory(PathBuf),
    /// Плоский список всех файлов вложенных каталогов.
    Branch { root: PathBuf },
    /// Результаты поиска, сгруппированные в панель.
    Search { root: PathBuf, query: String },
    /// Временный набор файлов из разных мест.
    Basket { id: u64 },
}

impl PaneSource {
    pub fn directory(path: impl Into<PathBuf>) -> Self {
        Self::Directory(path.into())
    }

    pub fn is_directory(&self) -> bool {
        matches!(self, Self::Directory(_))
    }

    /// Каталог, который можно открыть или прочитать. У виртуальных источников
    /// это их корень, у корзины — нет.
    pub fn base_path(&self) -> Option<&Path> {
        match self {
            Self::Directory(path) | Self::Branch { root: path } => Some(path),
            Self::Search { root, .. } => Some(root),
            Self::Basket { .. } => None,
        }
    }

    pub fn dir_path(&self) -> Option<&Path> {
        match self {
            Self::Directory(path) => Some(path),
            _ => None,
        }
    }

    /// Родительский каталог для перехода вверх. Для виртуальных источников
    /// возвращает `None`: у них нет файловой иерархии.
    pub fn parent(&self) -> Option<Self> {
        let Self::Directory(path) = self else {
            return None;
        };
        path.parent()
            .map(|parent| Self::Directory(parent.to_path_buf()))
    }

    /// За чем следить watcher'ом. У поиска и корзины наблюдения нет.
    pub fn watch_target(&self) -> Option<WatchTarget> {
        match self {
            Self::Directory(path) => Some(WatchTarget {
                path: path.clone(),
                recursive: false,
            }),
            Self::Branch { root } => Some(WatchTarget {
                path: root.clone(),
                recursive: true,
            }),
            Self::Search { .. } | Self::Basket { .. } => None,
        }
    }

    /// Подпись вкладки.
    pub fn title(&self) -> String {
        match self {
            Self::Directory(path) => path
                .file_name()
                .map(|name| name.to_string_lossy().into_owned())
                .unwrap_or_else(|| path.display().to_string()),
            Self::Branch { root } => {
                format!("{} — Branch", source_name(root))
            }
            Self::Search { query, .. } => format!("Search: {query}"),
            Self::Basket { .. } => "Basket".to_string(),
        }
    }

    /// Строка для шапки панели, когда кликабельный путь недоступен.
    pub fn display_path(&self) -> String {
        match self {
            Self::Directory(path) => path.display().to_string(),
            other => other.title(),
        }
    }
}

fn source_name(path: &Path) -> String {
    path.file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_else(|| path.display().to_string())
}
