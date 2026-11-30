//! Асинхронная работа с файловой системой и ОС-специфика.

pub mod attributes;
pub mod boundary;
pub mod disk;
pub mod drives;
pub mod error;
pub mod ops;
pub mod paged;
pub mod platform;
pub mod preview;
pub mod properties;
pub mod sandbox;
pub mod scanner;
pub mod size;
pub mod textfile;
pub mod watcher;

pub use boundary::{Boundary, filesystem_root};
pub use disk::available_space;
pub use drives::{Drive, drives};
pub use error::FsError;
pub use paged::{
    INDEX_STRIDE, IndexProgress, IndexUpdate, MAX_LINE_BYTES, PREVIEW_PAGE_LINES, PagedFile,
};
pub use preview::{
    BufferedText, EDIT_LIMIT, OpenedPreview, PREVIEW_LIMIT, PreviewFile, is_image, open_preview,
    probe_image,
};
pub use properties::{FileKind, FileProperties, read_attribute_summary, read_properties};
pub use sandbox::{Sandbox, default_root};
pub use scanner::{ScanResult, scan_branch, scan_dir};
pub use size::{directory_size, directory_size_with};
pub use textfile::{
    FileStamp, LineEnding, TextEncoding, TextFile, WrittenText, decode_file_bytes, detect_encoding,
    file_content_hash, file_stamp, read_text_file, write_text_file,
};
