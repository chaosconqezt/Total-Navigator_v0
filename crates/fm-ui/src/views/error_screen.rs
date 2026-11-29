//! Экран ошибки старта: песочница недоступна.

use fm_fs::FsError;
use gpui_kit::component::ActiveTheme as _;
use gpui_kit::component::{Sizable as _, button::Button, v_flex};
use gpui_kit::{Context, FontWeight, IntoElement, ParentElement as _, Styled as _, div};

use crate::app::TotalNavigator;
use crate::theme;
use crate::theme::TextToken as _;
use crate::views::pane_view::error_message;

pub(crate) fn render(error: &FsError, cx: &Context<TotalNavigator>) -> impl IntoElement {
    let theme = cx.theme();
    let muted_foreground = theme.muted_foreground;
    let weak = cx.entity().downgrade();

    v_flex()
        .flex_1()
        .min_h_0()
        .items_center()
        .justify_center()
        .gap_3()
        .p_4()
        .text_body()
        .child(
            v_flex()
                .gap_1()
                .items_center()
                .child(
                    div()
                        .font_weight(FontWeight::SEMIBOLD)
                        .child(rust_i18n::t!("error.sandbox_unavailable").to_string()),
                )
                .child(
                    div()
                        .text_color(muted_foreground)
                        .child(error_message(error)),
                ),
        )
        .child(
            Button::new("retry-sandbox")
                .small()
                .w(theme::button_width())
                .label(rust_i18n::t!("common.retry").to_string())
                .on_click(move |_, _, cx| {
                    weak.update(cx, |this, cx| this.retry_sandbox(cx)).ok();
                }),
        )
}
