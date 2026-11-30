//! ОС-специфичный слой: диски, открытие по умолчанию, корзина, атрибуты.

#[cfg(target_os = "windows")]
mod windows;

#[cfg(not(target_os = "windows"))]
mod unix;

#[cfg(target_os = "windows")]
pub use windows::{display_path, is_reparse_point, open_path, set_file_attributes, set_file_times};

#[cfg(not(target_os = "windows"))]
pub use unix::{display_path, is_reparse_point, open_path, set_file_attributes, set_file_times};

/// Ссылка в терминах обхода: символическая ссылка или reparse point
/// (Windows junction). Такие записи нельзя раскрывать рекурсивно.
pub fn is_link(metadata: &std::fs::Metadata) -> bool {
    metadata.file_type().is_symlink() || is_reparse_point(metadata)
}
