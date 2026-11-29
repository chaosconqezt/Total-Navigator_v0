//! Доменная логика файлового менеджера.
//!
//! Крейт не зависит от `gpui` и `tokio`: только модели, состояние, команды и конфиг.

pub mod color;
pub mod command;
pub mod config;
pub mod entry;
pub mod job;
pub mod json;
pub mod pane;
pub mod preview;
pub mod source;
pub mod state;

pub use entry::{EntryKind, EntryLocation, FileEntry, Filter, SortKey, SortOrder, SortSpec};
pub use job::{
    CancelToken, JobHandle, JobId, JobKind, JobLane, JobProgress, JobSnapshot, JobStatus,
};
pub use pane::{Activation, Pane, PaneTab};
pub use preview::{HexRow, PreviewMode, format_hex_window, hex_line_count};
pub use source::{PaneSource, WatchTarget};
pub use state::{AppState, PaneSide};
