//! Верхний тулбар: навигация и частые команды.

use fm_core::command::Command;
use gpui_kit::component::{
    ActiveTheme as _, Disableable as _, Icon, IconName, Sizable as _, Size, WindowExt as _,
    button::{Button, ButtonVariants as _},
    h_flex,
};
use gpui_kit::{
    AnyElement, Context, Hsla, IntoElement, ParentElement as _, Pixels, Styled as _, Window, div,
};

use crate::app::TotalNavigator;
use crate::theme;

/// Квадратная иконочная кнопка тулбара.
#[allow(clippy::too_many_arguments)]
fn button(
    id: &'static str,
    icon: IconName,
    tooltip: String,
    command: Command,
    enabled: bool,
    rem_size: Pixels,
    cx: &mut Context<TotalNavigator>,
) -> Button {
    let icon = Icon::new(icon).with_size(Size::Size(theme::toolbar_icon_size(rem_size)));
    Button::new(id)
        .icon(icon)
        .accessibility_label(tooltip.clone())
        .ghost()
        .small()
        .w(theme::toolbar_control_size())
        .h(theme::toolbar_control_size())
        .tooltip(tooltip)
        .disabled(!enabled)
        .on_click(cx.listener(move |this, _, window, cx| {
            this.run_command(command, window, cx);
        }))
}

/// Погашенная иконка запланированной функции: `✗` и подсказка отличают её
/// от бага.
fn planned(id: &'static str, icon: IconName, label: String, rem_size: Pixels) -> Button {
    let hint = rust_i18n::t!("menu.planned").to_string();
    let tooltip = format!("✗ {label} — {hint}");
    let icon = Icon::new(icon).with_size(Size::Size(theme::toolbar_icon_size(rem_size)));
    Button::new(id)
        .icon(icon)
        .accessibility_label(tooltip.clone())
        .ghost()
        .small()
        .w(theme::toolbar_control_size())
        .h(theme::toolbar_control_size())
        .tooltip(tooltip)
        .disabled(true)
}

fn separator(border: Hsla) -> AnyElement {
    div()
        .w_0p5()
        .h_4()
        .flex_none()
        .bg(border)
        .into_any_element()
}

pub(crate) fn render(
    app: &TotalNavigator,
    window: &mut Window,
    cx: &mut Context<TotalNavigator>,
) -> AnyElement {
    let look = cx.theme();
    let background = look.background;
    let border = look.border;
    let blocked = window.has_active_dialog(cx);

    let side = app.state().active();
    let tab = app.state().pane(side).tab();
    let can_back = !blocked && tab.can_go_back();
    let can_forward = !blocked && tab.can_go_forward();
    let show_hidden = tab.is_showing_hidden();
    let has_current = tab.current().is_some_and(|entry| !entry.is_parent());
    let has_marks = tab.has_visible_marks();
    let can_mark_all = tab.rows().iter().any(|entry| !entry.is_parent());
    let rem_size = window.rem_size();
    let attributes = if cfg!(target_os = "windows") {
        button(
            "toolbar-attributes",
            IconName::Settings2,
            rust_i18n::t!("menu.item.change_attributes").to_string(),
            Command::ChangeAttributes,
            !blocked && (has_current || has_marks),
            rem_size,
            cx,
        )
    } else {
        planned(
            "toolbar-attributes",
            IconName::Settings2,
            rust_i18n::t!("menu.item.change_attributes").to_string(),
            rem_size,
        )
    };

    let mut bar = h_flex()
        .h(theme::toolbar_height())
        .px_1()
        .gap_0p5()
        .items_center()
        .bg(background)
        .border_b_1()
        .border_color(border);

    bar = bar
        .child(button(
            "toolbar-refresh",
            IconName::RefreshCw,
            rust_i18n::t!("toolbar.refresh").to_string(),
            Command::Refresh,
            !blocked,
            rem_size,
            cx,
        ))
        .child(button(
            "toolbar-back",
            IconName::ArrowLeft,
            rust_i18n::t!("toolbar.back").to_string(),
            Command::Back,
            can_back,
            rem_size,
            cx,
        ))
        .child(button(
            "toolbar-forward",
            IconName::ArrowRight,
            rust_i18n::t!("toolbar.forward").to_string(),
            Command::Forward,
            can_forward,
            rem_size,
            cx,
        ))
        .child(separator(border))
        .child(planned(
            "toolbar-settings",
            IconName::Settings,
            rust_i18n::t!("menu.item.options").to_string(),
            rem_size,
        ))
        .child(planned(
            "toolbar-pack",
            IconName::FolderClosed,
            rust_i18n::t!("menu.item.pack").to_string(),
            rem_size,
        ))
        .child(planned(
            "toolbar-unpack",
            IconName::FolderOpen,
            rust_i18n::t!("menu.item.unpack").to_string(),
            rem_size,
        ))
        .child(separator(border))
        .child(button(
            "toolbar-mark-all",
            IconName::Check,
            rust_i18n::t!("menu.item.mark_all").to_string(),
            Command::MarkAll,
            !blocked && can_mark_all,
            rem_size,
            cx,
        ))
        .child(button(
            "toolbar-mass-rename",
            IconName::Replace,
            rust_i18n::t!("menu.item.mass_rename").to_string(),
            Command::MassRename,
            !blocked && has_current,
            rem_size,
            cx,
        ))
        .child(attributes)
        .child(separator(border))
        .child(button(
            "toolbar-hidden",
            if show_hidden {
                IconName::Eye
            } else {
                IconName::EyeOff
            },
            rust_i18n::t!("palette.toggle_hidden").to_string(),
            Command::ToggleHidden,
            !blocked,
            rem_size,
            cx,
        ))
        .child(planned(
            "toolbar-search",
            IconName::Search,
            rust_i18n::t!("menu.item.search_files").to_string(),
            rem_size,
        ))
        .child(planned(
            "toolbar-compare",
            IconName::Copy,
            rust_i18n::t!("menu.item.compare_by_content").to_string(),
            rem_size,
        ))
        .child(button(
            "toolbar-quick-view",
            IconName::PanelRight,
            rust_i18n::t!("menu.item.quick_view").to_string(),
            Command::QuickView,
            !blocked && has_current,
            rem_size,
            cx,
        ))
        .child(button(
            "toolbar-properties",
            IconName::Info,
            rust_i18n::t!("menu.item.properties").to_string(),
            Command::Properties,
            !blocked && has_current,
            rem_size,
            cx,
        ));

    bar.into_any_element()
}
