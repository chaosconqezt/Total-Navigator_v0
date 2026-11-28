//! Асинхронная работа с файловой системой и ОС-специфика.

pub mod boundary;
pub mod disk;
pub mod error;
pub mod ops;
pub mod platform;
pub mod preview;
pub mod sandbox;
pub mod scanner;
pub mod size;
pub mod watcher;

pub use boundary::{Boundary, filesystem_root};
pub use disk::available_space;
pub use error::FsError;
pub use preview::{EDIT_LIMIT, PREVIEW_LIMIT, TextPreview, read_text_preview};
pub use sandbox::{Sandbox, default_root};
pub use scanner::{ScanResult, scan_dir};
pub use size::directory_size;
