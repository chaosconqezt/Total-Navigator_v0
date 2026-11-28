//! Локаль: системный язык при старте, английский как фолбэк.

use gpui_kit::component as gpui_component;
use gpui_kit::component::set_locale;

/// Регистрирует переводы приложения поверх встроенных строк gpui-component.
///
/// Вызывать до `gpui_kit::init(cx)`.
pub fn install() {
    rust_i18n::extend!(gpui_component);

    let locale = match sys_locale::get_locale() {
        Some(tag) => supported_locale(&tag),
        None => "en",
    };
    set_locale(locale);
}

/// Переключает язык приложения.
pub fn set_language(locale: &str) {
    set_locale(supported_locale(locale));
}

/// Оставляет только локали, для которых у нас есть ресурсы.
fn supported_locale(tag: &str) -> &'static str {
    if tag.to_ascii_lowercase().starts_with("ru") {
        "ru"
    } else {
        "en"
    }
}
