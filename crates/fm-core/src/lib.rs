//! Доменная логика файлового менеджера.
//!
//! Крейт не зависит от `gpui` и `tokio`: только модели, состояние, команды и конфиг.

pub mod command;
pub mod config;
pub mod entry;
pub mod pane;
pub mod state;

pub use entry::{EntryKind, FileEntry, Filter, SortKey, SortOrder, SortSpec};
pub use pane::{Activation, Pane, PaneTab};
pub use state::{AppState, PaneSide};
