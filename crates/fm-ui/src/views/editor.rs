//! Редактор текста (F4) на `Textarea`.

use gpui_kit::component::input::{Textarea, TextareaState};
use gpui_kit::component::{ActiveTheme as _, h_flex, v_flex};
use gpui_kit::{
    AnyElement, Context, Entity, FontWeight, IntoElement, ParentElement as _, SharedString,
    Styled as _, div,
};

use crate::app::TotalNavigator;
use crate::theme;

/// Состояние открытого редактора.
pub(crate) struct Editor {
    pub(crate) path: std::path::PathBuf,
    pub(crate) title: String,
    pub(crate) textarea: Entity<TextareaState>,
    pub(crate) dirty: bool,
    pub(crate) saving: bool,
    pub(crate) loading: bool,
    pub(crate) error: Option<fm_fs::FsError>,
}

pub(crate) fn render(app: &TotalNavigator, cx: &mut Context<TotalNavigator>) -> AnyElement {
    let theme = cx.theme();
    let border = theme.border;
    let foreground = theme.foreground;
    let muted_foreground = theme.muted_foreground;
    let warning = theme.warning;

    let Some(editor) = app.editor() else {
        return div().into_any_element();
    };

    let title = editor.title.clone();
    let dirty = editor.dirty;
    let saving = editor.saving;
    let loading = editor.loading;
    let error = editor
        .error
        .as_ref()
        .map(crate::views::pane_view::error_message);

    let mut header = h_flex()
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
        );

    if dirty {
        header = header.child(
            div()
                .text_color(warning)
                .child(rust_i18n::t!("editor.dirty").to_string()),
        );
    }
    if saving {
        header = header.child(
            div()
                .text_color(muted_foreground)
                .child(rust_i18n::t!("editor.saving").to_string()),
        );
    }
    if loading {
        header = header.child(
            div()
                .text_color(muted_foreground)
                .child(rust_i18n::t!("editor.loading").to_string()),
        );
    }

    let header = header.child(div().flex_1()).child(
        div()
            .text_color(muted_foreground)
            .child(rust_i18n::t!("editor.hint").to_string()),
    );

    let body: AnyElement = if let Some(error) = error {
        v_flex()
            .w_full()
            .px_2()
            .py_1()
            .border_b_1()
            .border_color(border)
            .text_color(theme.danger)
            .child(SharedString::from(error))
            .into_any_element()
    } else {
        div().into_any_element()
    };

    v_flex()
        .flex_1()
        .min_h_0()
        .w_full()
        .bg(theme.background)
        .child(header)
        .child(body)
        .child(
            div()
                .flex_1()
                .min_h_0()
                .p_2()
                .child(Textarea::new(&editor.textarea).h_full()),
        )
        .into_any_element()
}
