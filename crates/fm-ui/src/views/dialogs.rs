//! Модалки: подтверждение, переименование, прогресс.
//!
//! Содержимое диалога собирается из стандартных частей `Dialog`, поэтому
//! клавиатура, фокус и закрытие ведут себя как в остальном приложении.

use gpui_kit::component::Sizable as _;
use gpui_kit::component::WindowExt as _;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::dialog::DialogFooter;
use gpui_kit::{
    AnyElement, App, IntoElement, ParentElement as _, SharedString, Styled as _, Window, div,
};

use crate::theme;
use crate::theme::TextToken as _;

/// Заголовок диалога на едином размере текста: `DialogTitle` по умолчанию
/// берёт более крупный шаг.
pub(crate) fn title(text: impl Into<SharedString>) -> AnyElement {
    div().text_body().child(text.into()).into_any_element()
}

/// Футер из «Отмены» и подтверждения; подтверждение закрывает диалог.
pub(crate) fn footer(
    confirm_label: String,
    on_confirm: impl Fn(&mut Window, &mut App) + 'static,
) -> DialogFooter {
    DialogFooter::new()
        .gap_2()
        .child(
            Button::new("dialog-cancel")
                .small()
                .outline()
                .w(theme::button_width())
                .label(rust_i18n::t!("common.cancel").to_string())
                .on_click(|_, window, cx| window.close_dialog(cx)),
        )
        .child(
            Button::new("dialog-confirm")
                .small()
                .primary()
                .w(theme::button_width())
                .label(confirm_label)
                .on_click(move |_, window, cx| {
                    on_confirm(window, cx);
                    window.close_dialog(cx);
                }),
        )
}
