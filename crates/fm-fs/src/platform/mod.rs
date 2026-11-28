//! ОС-специфичный слой: диски, открытие по умолчанию, корзина, атрибуты.

#[cfg(target_os = "windows")]
mod windows;

#[cfg(not(target_os = "windows"))]
mod unix;

#[cfg(target_os = "windows")]
pub use windows::{display_path, open_path};

#[cfg(not(target_os = "windows"))]
pub use unix::{display_path, open_path};
