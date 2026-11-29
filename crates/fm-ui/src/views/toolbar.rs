//! Верхний тулбар: навигация и частые команды.

use fm_core::command::Command;
use gpui_kit::component::{
    ActiveTheme as _, Disableable as _, IconName, Sizable as _, WindowExt as _,
    button::{Button, ButtonVariants as _},
    h_flex,
};
use gpui_kit::{
    AnyElement, Context, Hsla, IntoElement, ParentElement as _, Styled as _, Window, div,
};

use crate::app::TotalNavigator;
use crate::theme;

/// Кнопка тулбара на общей ширине; `icon` и `glyph` взаимоисключающие.
fn button(
    id: &'static str,
    icon: IconName,
    tooltip: String,
    command: Command,
    enabled: bool,
    cx: &mut Context<TotalNavigator>,
) -> Button {
    Button::new(id)
        .icon(icon)
        .ghost()
        .small()
        .w(theme::button_width())
        .tooltip(tooltip)
        .disabled(!enabled)
        .on_click(cx.listener(move |this, _, window, cx| {
            this.run_command(command, window, cx);
        }))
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
    let can_up = !blocked && tab.can_go_up();
    let can_close_tab = !blocked && app.state().pane(side).tabs().len() > 1;

    let mut bar = h_flex()
        .h(theme::bar_height())
        .px_1()
        .gap_0p5()
        .items_center()
        .bg(background)
        .border_b_1()
        .border_color(border);

    bar = bar
        .child(button(
            "toolbar-back",
            IconName::ArrowLeft,
            rust_i18n::t!("toolbar.back").to_string(),
            Command::Back,
            can_back,
            cx,
        ))
        .child(button(
            "toolbar-forward",
            IconName::ArrowRight,
            rust_i18n::t!("toolbar.forward").to_string(),
            Command::Forward,
            can_forward,
            cx,
        ))
        .child(button(
            "toolbar-up",
            IconName::ArrowUp,
            rust_i18n::t!("toolbar.up").to_string(),
            Command::Leave,
            can_up,
            cx,
        ))
        .child(button(
            "toolbar-refresh",
            IconName::RefreshCw,
            rust_i18n::t!("toolbar.refresh").to_string(),
            Command::Refresh,
            !blocked,
            cx,
        ))
        .child(separator(border))
        .child(
            Button::new("toolbar-drives")
                .icon(IconName::HardDrive)
                .ghost()
                .small()
                .w(theme::button_width())
                .tooltip(rust_i18n::t!("toolbar.drives").to_string())
                .disabled(blocked)
                .on_click(cx.listener(move |this, _, window, cx| {
                    let side = this.state().active();
                    this.toggle_drive_menu(side, window, cx);
                })),
        )
        .child(separator(border))
        .child(button(
            "toolbar-new-tab",
            IconName::Plus,
            rust_i18n::t!("toolbar.new_tab").to_string(),
            Command::NewTab,
            !blocked,
            cx,
        ))
        .child(button(
            "toolbar-close-tab",
            IconName::Close,
            rust_i18n::t!("toolbar.close_tab").to_string(),
            Command::CloseTab,
            can_close_tab,
            cx,
        ))
        .child(separator(border))
        .child(button(
            "toolbar-commands",
            IconName::Ellipsis,
            rust_i18n::t!("toolbar.commands").to_string(),
            Command::CommandPalette,
            !blocked,
            cx,
        ));

    bar.into_any_element()
}
