//! Строка быстрого фильтра над панелями.

use gpui_kit::component::input::Input;
use gpui_kit::component::{ActiveTheme as _, Sizable as _, h_flex};
use gpui_kit::{Context, IntoElement, ParentElement as _, Styled as _, div};

use crate::app::TotalNavigator;
use crate::theme;
use crate::theme::TextToken as _;

pub(crate) fn render(app: &TotalNavigator, cx: &Context<TotalNavigator>) -> impl IntoElement {
    let theme = cx.theme();
    let muted_foreground = theme.muted_foreground;

    h_flex()
        .h(theme::bar_height())
        .px_2()
        .gap_2()
        .text_body()
        .bg(theme.background)
        .border_b_1()
        .border_color(theme.border)
        .child(
            div()
                .text_color(muted_foreground)
                .child(rust_i18n::t!("pane.filter.label").to_string()),
        )
        .child(
            div()
                .w(theme::filter_width())
                .child(Input::new(app.filter_input()).small()),
        )
        .child(
            div()
                .text_color(muted_foreground)
                .child(rust_i18n::t!("pane.filter.hint").to_string()),
        )
}
