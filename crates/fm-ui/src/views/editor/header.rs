//! Шапка, баннер и статусная строка окна редактора.

use fm_core::entry::format_size;
use gpui_kit::component::ActiveTheme as _;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::input::Editor as EditorControl;
use gpui_kit::component::select::Select;
use gpui_kit::component::{Disableable as _, Icon, IconName, Sizable as _, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    AnyElement, Context, FontWeight, Hsla, InteractiveElement as _, IntoElement,
    ParentElement as _, SharedString, Styled as _, div,
};

use super::EditorWindow;
use super::validation::CheckStatus;
use crate::theme;
use crate::theme::TextToken as _;
use crate::views::pane_view::error_message;

impl EditorWindow {
    pub(super) fn render_header(&self, cx: &mut Context<Self>) -> AnyElement {
        let theme = cx.theme();
        let border = theme.border;
        let foreground = theme.foreground;
        let muted = theme.muted;
        let muted_foreground = theme.muted_foreground;
        let warning = theme.warning;
        let danger = theme.danger;
        let success = theme.success;

        let title = self.title.clone();
        let dirty = self.dirty;
        let saving = self.saving;
        let loading = self.loading;
        let ready = self.ready;
        let encoding_auto = self.encoding_auto;
        let wrap = self.wrap;
        let readonly = self.readonly;
        let zoom = self.zoom_label();

        let check_chip: Option<(Option<IconName>, String, Hsla)> = match &self.check {
            CheckStatus::Unsupported => None,
            CheckStatus::Checking(kind) => {
                Some((None, format!("{}…", kind.label()), muted_foreground))
            }
            CheckStatus::Valid(kind) => {
                Some((Some(IconName::Check), kind.label().to_string(), success))
            }
            CheckStatus::TooLarge(kind) => Some((
                None,
                rust_i18n::t!("editor.check_too_large", kind = kind.label()).to_string(),
                muted_foreground,
            )),
            CheckStatus::Invalid { kind, error } => Some((
                None,
                rust_i18n::t!(
                    "editor.check_invalid",
                    kind = kind.label(),
                    line = error.line,
                    column = error.column
                )
                .to_string(),
                danger,
            )),
        };

        let mut header = h_flex()
            .h(theme::bar_height())
            .px_2()
            .gap_2()
            .text_body()
            .bg(muted)
            .border_b_1()
            .border_color(border)
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(foreground)
                    .child(SharedString::from(title)),
            );

        if dirty {
            header = header.child(
                div()
                    .flex_none()
                    .text_color(warning)
                    .child(rust_i18n::t!("editor.dirty").to_string()),
            );
        }
        if saving {
            header = header.child(
                div()
                    .flex_none()
                    .text_color(muted_foreground)
                    .child(rust_i18n::t!("editor.saving").to_string()),
            );
        }
        if loading {
            header = header.child(
                div()
                    .flex_none()
                    .text_color(muted_foreground)
                    .child(rust_i18n::t!("editor.loading").to_string()),
            );
        }

        header = header
            .when_some(check_chip, |this, (icon, text, color)| {
                this.child(
                    h_flex()
                        .flex_none()
                        .gap_1()
                        .text_color(color)
                        .when_some(icon, |this, icon| {
                            this.child(Icon::new(icon).text_color(color))
                        })
                        .child(SharedString::from(text)),
                )
            })
            .child(div().flex_none().text_color(muted_foreground).child(zoom))
            .child(
                Select::new(&self.encoding_select)
                    .small()
                    .disabled(!ready)
                    .w(theme::encoding_select_width()),
            )
            .when(encoding_auto, |this| {
                this.child(
                    div()
                        .flex_none()
                        .text_color(muted_foreground)
                        .child(rust_i18n::t!("editor.auto").to_string()),
                )
            })
            .child(
                Select::new(&self.eol_select)
                    .small()
                    .disabled(!ready)
                    .w(theme::line_ending_select_width()),
            )
            .child(
                Button::new("editor-readonly")
                    .small()
                    .outline()
                    .disabled(!ready)
                    .w(theme::button_width())
                    .label(if readonly {
                        rust_i18n::t!("editor.readonly_disable").to_string()
                    } else {
                        rust_i18n::t!("editor.readonly_enable").to_string()
                    })
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.toggle_readonly(cx);
                    })),
            )
            .child(
                Button::new("editor-wrap")
                    .small()
                    .outline()
                    .disabled(!ready)
                    .w(theme::button_width())
                    .label(if wrap {
                        rust_i18n::t!("editor.wrap_on").to_string()
                    } else {
                        rust_i18n::t!("editor.wrap_off").to_string()
                    })
                    .on_click(cx.listener(|this, _, window, cx| {
                        this.toggle_wrap(window, cx);
                    })),
            )
            .child(
                Button::new("editor-close")
                    .small()
                    .outline()
                    .w(theme::button_width())
                    .label(rust_i18n::t!("common.close").to_string())
                    .on_click(cx.listener(|this, _, window, cx| {
                        this.request_close(window, cx);
                    })),
            );

        header.into_any_element()
    }

    pub(super) fn render_banner(&self, cx: &mut Context<Self>) -> AnyElement {
        let theme = cx.theme();
        let border = theme.border;
        let danger = theme.danger;
        let warning = theme.warning;
        let muted = theme.muted;

        if self.disk_changed {
            return h_flex()
                .w_full()
                .h(theme::bar_height())
                .flex_none()
                .px_2()
                .gap_2()
                .text_body()
                .bg(muted)
                .border_b_1()
                .border_color(border)
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .truncate()
                        .text_color(warning)
                        .child(rust_i18n::t!("editor.external_changed").to_string()),
                )
                .child(
                    Button::new("editor-reload")
                        .small()
                        .primary()
                        .w(theme::button_width())
                        .label(rust_i18n::t!("editor.reload").to_string())
                        .on_click(cx.listener(|this, _, window, cx| {
                            this.reload_from_disk(window, cx);
                        })),
                )
                .child(
                    Button::new("editor-ignore")
                        .small()
                        .outline()
                        .w(theme::button_width())
                        .label(rust_i18n::t!("editor.ignore").to_string())
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.ignore_disk_change(cx);
                        })),
                )
                .child(
                    Button::new("editor-compare")
                        .small()
                        .outline()
                        .disabled(true)
                        .w(theme::button_width())
                        .label(format!("✗ {}", rust_i18n::t!("editor.compare")))
                        .tooltip(rust_i18n::t!("editor.planned").to_string()),
                )
                .into_any_element();
        }

        if let Some(error) = self.error.as_ref() {
            v_flex()
                .w_full()
                .px_2()
                .py_1()
                .text_body()
                .border_b_1()
                .border_color(border)
                .text_color(danger)
                .child(SharedString::from(error_message(error)))
                .into_any_element()
        } else if let Some(notice) = self.notice.as_ref() {
            v_flex()
                .w_full()
                .px_2()
                .py_1()
                .text_body()
                .border_b_1()
                .border_color(border)
                .text_color(warning)
                .child(SharedString::from(notice.clone()))
                .into_any_element()
        } else {
            div().into_any_element()
        }
    }

    pub(super) fn render_body(&self, cx: &mut Context<Self>) -> AnyElement {
        let theme = cx.theme();
        let muted_foreground = theme.muted_foreground;
        let mono_size = theme::editor_base_size(theme);
        let ready = self.ready;
        let loading = self.loading;
        let color_count = self.swatches.len();

        h_flex()
            .flex_1()
            .min_h_0()
            .min_w_0()
            .items_stretch()
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .min_h_0()
                    .p_2()
                    .on_scroll(cx.listener(Self::on_scroll))
                    .when(ready, |this| {
                        this.child(theme::editor_zoom(
                            EditorControl::new(&self.editor)
                                .small()
                                .readonly(self.readonly)
                                .h_full(),
                            mono_size,
                            self.zoom_percent(),
                        ))
                    })
                    .when(!ready && loading, |this| {
                        this.child(
                            v_flex().size_full().items_center().justify_center().child(
                                div()
                                    .text_color(muted_foreground)
                                    .child(rust_i18n::t!("editor.loading").to_string()),
                            ),
                        )
                    }),
            )
            .when(color_count > 0, |this| this.child(self.render_colors(cx)))
            .into_any_element()
    }

    pub(super) fn render_status(&self, cx: &mut Context<Self>) -> AnyElement {
        let theme = cx.theme();
        let border = theme.border;
        let muted = theme.muted;
        let muted_foreground = theme.muted_foreground;
        let danger = theme.danger;

        let position = self.editor.read(cx).cursor_position();
        let encoding = self.encoding.label();
        let line_ending = self.line_ending.label();
        let zoom = self.zoom_label();
        let size = format_size(self.size);
        let check_message = match &self.check {
            CheckStatus::Invalid { error, .. } => Some((error.message.clone(), danger)),
            _ => None,
        };

        h_flex()
            .h(theme::bar_height())
            .flex_none()
            .px_2()
            .gap_3()
            .text_body()
            .bg(muted)
            .border_t_1()
            .border_color(border)
            .text_color(muted_foreground)
            .child(div().child(rust_i18n::t!(
                "editor.position",
                line = position.line + 1,
                col = position.character + 1
            )))
            .child(
                div().flex_1().min_w_0().truncate().when_some(
                    check_message,
                    |this, (message, color)| {
                        this.text_color(color).child(SharedString::from(message))
                    },
                ),
            )
            .child(
                div()
                    .min_w_0()
                    .truncate()
                    .child(rust_i18n::t!("editor.hint").to_string()),
            )
            .child(div().child(SharedString::from(encoding)))
            .child(
                Button::new("editor-status-eol")
                    .small()
                    .ghost()
                    .disabled(!self.ready)
                    .w(theme::button_width())
                    .label(line_ending)
                    .tooltip(rust_i18n::t!("editor.eol_hint").to_string())
                    .on_click(cx.listener(|this, _, window, cx| {
                        this.toggle_line_ending(window, cx);
                    })),
            )
            .child(div().child(zoom))
            .child(div().child(SharedString::from(size)))
            .into_any_element()
    }
}
