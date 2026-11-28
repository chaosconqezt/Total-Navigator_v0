//! Интерфейс файлового менеджера на GPUI + gpui-component.

rust_i18n::i18n!("locales", fallback = "en");

pub mod app;
pub mod i18n;
pub mod showcase;
pub mod theme;
pub mod views;

pub use app::{StartOptions, TotalNavigator};
