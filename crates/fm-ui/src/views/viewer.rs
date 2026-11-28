//! Просмотрщик текста (F3): строки в виртуализированном списке.

use std::rc::Rc;

use fm_core::entry::format_size;
use gpui_kit::component::{ActiveTheme as _, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    AnyElement, Context, FontWeight, IntoElement, ParentElement as _, SharedString, Styled as _,
    div, uniform_list,
};

use crate::app::TotalNavigator;
use crate::theme;
use crate::views::pane_view::error_message;

pub(crate) fn render(app: &TotalNavigator, cx: &mut Context<TotalNavigator>) -> AnyElement {
    let theme = cx.theme();
    let background = theme.background;
    let border = theme.border;
    let foreground = theme.foreground;
    let muted_foreground = theme.muted_foreground;

    let Some(viewer) = app.viewer() else {
        return div().into_any_element();
    };

    let title = viewer.title.clone();
    let size = format_size(viewer.size);
    let loading = viewer.loading;
    let truncated = viewer.truncated;
    let error = viewer.error.as_ref().map(error_message);
    let lines: Rc<Vec<String>> = viewer.lines.clone();
    let count = lines.len();

    let body: AnyElement = if let Some(error) = error {
        v_flex()
            .flex_1()
            .min_h_0()
            .items_center()
            .justify_center()
            .child(
                div()
                    .text_color(theme.danger)
                    .child(SharedString::from(error)),
            )
            .into_any_element()
    } else if loading {
        v_flex()
            .flex_1()
            .min_h_0()
            .items_center()
            .justify_center()
            .child(
                div()
                    .text_color(muted_foreground)
                    .child(rust_i18n::t!("viewer.loading").to_string()),
            )
            .into_any_element()
    } else if count == 0 {
        v_flex()
            .flex_1()
            .min_h_0()
            .items_center()
            .justify_center()
            .child(
                div()
                    .text_color(muted_foreground)
                    .child(rust_i18n::t!("viewer.empty").to_string()),
            )
            .into_any_element()
    } else {
        let render_lines = lines.clone();
        uniform_list(
            SharedString::from("viewer-lines"),
            count,
            move |range, _, _| {
                range
                    .map(|index| {
                        let line = &render_lines[index];
                        h_flex()
                            .h(theme::row_height())
                            .w_full()
                            .px_2()
                            .gap_2()
                            .child(
                                h_flex()
                                    .w(theme::line_number_width())
                                    .flex_none()
                                    .justify_end()
                                    .text_color(muted_foreground)
                                    .child(SharedString::from(format!("{}", index + 1))),
                            )
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .truncate()
                                    .text_color(foreground)
                                    .child(SharedString::from(line.clone())),
                            )
                            .into_any_element()
                    })
                    .collect::<Vec<AnyElement>>()
            },
        )
        .track_scroll(app.viewer_scroll())
        .flex_1()
        .min_h_0()
        .w_full()
        .into_any_element()
    };

    v_flex()
        .flex_1()
        .min_h_0()
        .w_full()
        .bg(background)
        .child(
            h_flex()
                .h(theme::bar_height())
                .px_2()
                .gap_2()
                .bg(theme.muted)
                .border_b_1()
                .border_color(border)
                .child(
                    div()
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(foreground)
                        .child(SharedString::from(title)),
                )
                .child(
                    div()
                        .text_color(muted_foreground)
                        .child(SharedString::from(size)),
                )
                .when(truncated, |this| {
                    this.child(
                        div()
                            .text_color(theme.warning)
                            .child(rust_i18n::t!("viewer.truncated").to_string()),
                    )
                })
                .child(div().flex_1())
                .child(
                    div()
                        .text_color(muted_foreground)
                        .child(rust_i18n::t!("viewer.hint").to_string()),
                ),
        )
        .child(body)
        .into_any_element()
}
