//! Доменная логика файлового менеджера.
//!
//! Крейт не зависит от `gpui` и `tokio`: только модели, состояние, команды и конфиг.

pub mod attributes;
pub mod brackets;
pub mod color;
pub mod command;
pub mod config;
pub mod entry;
pub mod highlight;
pub mod indent;
pub mod job;
pub mod json;
pub mod keys;
pub mod markdown;
pub mod mask;
pub mod massrename;
pub mod menu;
pub mod pane;
pub mod preview;
pub mod source;
pub mod state;
pub mod toml_check;

pub use entry::{EntryKind, EntryLocation, FileEntry, Filter, SortKey, SortOrder, SortSpec};
pub use job::{
    CancelToken, JobHandle, JobId, JobKind, JobLane, JobProgress, JobSnapshot, JobStatus,
};
pub use massrename::{
    Counter, CounterParse, RenamePlan, RenamePlanItem, RenameRule, RenameSource, RenameStatus,
    parse_counter, plan as mass_rename_plan,
};
pub use pane::{Activation, Pane, PaneTab, PaneView, row_is_marked};
pub use preview::{HexRow, PreviewMode, format_hex_window, hex_line_count};
pub use source::{PaneSource, WatchTarget};
pub use state::{AppState, PaneSide};
