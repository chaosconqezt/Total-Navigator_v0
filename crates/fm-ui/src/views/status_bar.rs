//! Статусная строка: выделение, текущая операция и результат.

use gpui_kit::component::ActiveTheme as _;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::progress::Progress;
use gpui_kit::component::tag::Tag;
use gpui_kit::component::{Sizable as _, h_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    AnyElement, Context, FontWeight, IntoElement, ParentElement as _, SharedString, Styled as _,
    div,
};

use fm_core::entry::format_size;

use crate::app::TotalNavigator;
use crate::theme;
use crate::theme::TextToken as _;
use crate::views::pane_view::{current_entry_label, marked_label, row_count_label};

pub(crate) fn render(app: &TotalNavigator, cx: &mut Context<TotalNavigator>) -> impl IntoElement {
    let theme = cx.theme();
    let background = theme.status_bar;
    let border = theme.status_bar_border;
    let muted_foreground = theme.muted_foreground;
    let danger = theme.danger;

    let side = app.state().active();
    let tab = app.state().pane(side).tab();
    let (marked_count, marked_size) = tab.marked_stats();
    let other_marked = app.state().pane(side.other()).tab().marked_stats().0;
    let summary = if marked_count > 0 {
        marked_label(marked_count, marked_size, other_marked)
    } else {
        row_count_label(tab.entries().len())
    };
    let total_size = format_size(tab.total_size());
    let size_label = match app.disk_free(side) {
        Some(free) => {
            rust_i18n::t!("status.disk", size = total_size, free = format_size(free)).to_string()
        }
        None => rust_i18n::t!("status.directory_size", size = total_size).to_string(),
    };
    let current = tab.current().map(current_entry_label).unwrap_or_default();

    let sandbox_badge = app.is_sandboxed().map(|enabled| {
        if enabled {
            Tag::secondary()
                .outline()
                .small()
                .text_body()
                .child(SharedString::from(rust_i18n::t!("app.sandbox").to_string()))
        } else {
            Tag::warning().small().text_body().child(SharedString::from(
                rust_i18n::t!("app.unrestricted").to_string(),
            ))
        }
    });

    let busy = app.busy_snapshot().map(|snapshot| {
        let label = match snapshot.progress.items_total {
            Some(total) if total > 0 => rust_i18n::t!(
                "status.progress",
                label = snapshot.label,
                done = snapshot.progress.items_done,
                total = total
            )
            .to_string(),
            _ => snapshot.label,
        };
        let fraction = match (snapshot.progress.items_total, snapshot.progress.bytes_total) {
            (Some(total), _) if total > 0 => {
                Some((snapshot.progress.items_done as f32 / total as f32 * 100.0).clamp(0.0, 100.0))
            }
            (_, Some(total)) if total > 0 => {
                Some((snapshot.progress.bytes_done as f32 / total as f32 * 100.0).clamp(0.0, 100.0))
            }
            _ => None,
        };
        let current = snapshot
            .progress
            .current
            .as_deref()
            .and_then(|path| path.rsplit(['\\', '/']).next())
            .filter(|name| !name.is_empty())
            .map(str::to_owned);
        (
            label,
            current,
            fraction,
            app.busy_cancellable(),
            app.queued_count(),
        )
    });
    let notice = app.notice().map(|(text, error)| (text.to_owned(), error));

    let right: AnyElement = if let Some((label, current, fraction, cancellable, queued)) = busy {
        let mut row = h_flex()
            .gap_2()
            .child(div().flex_none().child(SharedString::from(label)))
            .child(
                Progress::new("status-progress")
                    .small()
                    .w(theme::progress_width())
                    .loading(fraction.is_none())
                    .value(fraction.unwrap_or(0.0)),
            );
        if let Some(current) = current {
            row = row.child(
                div()
                    .max_w(theme::progress_current_width())
                    .min_w_0()
                    .truncate()
                    .child(SharedString::from(current)),
            );
        }
        if queued > 0 {
            row = row.child(div().flex_none().child(SharedString::from(rust_i18n::t!(
                "status.queued",
                count = queued
            ))));
        }
        if cancellable {
            row = row.child(
                Button::new("cancel-operation")
                    .small()
                    .ghost()
                    .w(theme::button_width())
                    .label(rust_i18n::t!("common.cancel").to_string())
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.cancel_operation();
                        cx.notify();
                    })),
            );
        }
        row.into_any_element()
    } else if let Some((text, error)) = notice {
        div()
            .text_color(if error { danger } else { muted_foreground })
            .child(SharedString::from(text))
            .into_any_element()
    } else {
        div()
            .child(SharedString::from(rust_i18n::t!("status.hint").to_string()))
            .into_any_element()
    };

    h_flex()
        .h(theme::bar_height())
        .px_2()
        .gap_3()
        .text_body()
        .bg(background)
        .border_t_1()
        .border_color(border)
        .text_color(muted_foreground)
        .child(
            div()
                .font_weight(FontWeight::SEMIBOLD)
                .child(SharedString::from(summary)),
        )
        .child(div().flex_none().child(SharedString::from(size_label)))
        .when_some(sandbox_badge, |this, badge| this.child(badge))
        .child(
            div()
                .flex_1()
                .min_w_0()
                .truncate()
                .child(SharedString::from(current)),
        )
        .child(right)
}
