//! Нижняя панель: функциональные клавиши F3–F8, Alt+F4 и UI-токены.

use fm_core::command::Command;
use gpui_kit::component::ActiveTheme as _;
use gpui_kit::component::button::Button;
use gpui_kit::component::{Sizable as _, h_flex};
use gpui_kit::{Context, IntoElement, ParentElement as _, Styled as _, div};

use crate::app::TotalNavigator;
use crate::theme;
use crate::theme::TextToken as _;

pub(crate) fn render(app: &TotalNavigator, cx: &mut Context<TotalNavigator>) -> impl IntoElement {
    let theme = cx.theme();
    let background = theme.status_bar;
    let border = theme.status_bar_border;

    let showcase_label = if app.is_showcase_open() {
        rust_i18n::t!("showcase.close").to_string()
    } else {
        rust_i18n::t!("showcase.open").to_string()
    };

    h_flex()
        .h(theme::bar_height())
        .px_2()
        .gap_2()
        .text_body()
        .bg(background)
        .border_t_1()
        .border_color(border)
        .child(
            div().flex_1().min_w_0().child(
                command_button(
                    "bottom-view",
                    rust_i18n::t!("bottom.view").to_string(),
                    Command::View,
                    cx,
                )
                .w_full(),
            ),
        )
        .child(
            div().flex_1().min_w_0().child(
                command_button(
                    "bottom-edit",
                    rust_i18n::t!("bottom.edit").to_string(),
                    Command::Edit,
                    cx,
                )
                .w_full(),
            ),
        )
        .child(
            div().flex_1().min_w_0().child(
                command_button(
                    "bottom-copy",
                    rust_i18n::t!("bottom.copy").to_string(),
                    Command::Copy,
                    cx,
                )
                .w_full(),
            ),
        )
        .child(
            div().flex_1().min_w_0().child(
                command_button(
                    "bottom-move",
                    rust_i18n::t!("bottom.move").to_string(),
                    Command::Move,
                    cx,
                )
                .w_full(),
            ),
        )
        .child(
            div().flex_1().min_w_0().child(
                command_button(
                    "bottom-create-dir",
                    rust_i18n::t!("bottom.create_dir").to_string(),
                    Command::CreateDir,
                    cx,
                )
                .w_full(),
            ),
        )
        .child(
            div().flex_1().min_w_0().child(
                command_button(
                    "bottom-delete",
                    rust_i18n::t!("bottom.delete").to_string(),
                    Command::Delete,
                    cx,
                )
                .w_full(),
            ),
        )
        .child(
            div().flex_1().min_w_0().child(
                command_button(
                    "bottom-quit",
                    rust_i18n::t!("bottom.quit").to_string(),
                    Command::Quit,
                    cx,
                )
                .w_full(),
            ),
        )
        .child(
            Button::new("toggle-showcase")
                .small()
                .w(theme::button_width())
                .label(showcase_label)
                .on_click(cx.listener(|this, _, _, cx| {
                    this.toggle_showcase_view(cx);
                })),
        )
}

fn command_button(
    id: &'static str,
    label: String,
    command: Command,
    cx: &mut Context<TotalNavigator>,
) -> Button {
    Button::new(id)
        .small()
        .label(label)
        .on_click(cx.listener(move |this, _, window, cx| {
            this.run_command(command, window, cx);
        }))
}
