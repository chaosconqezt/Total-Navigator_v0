//! Окно просмотрщика (F3): текст и изображения в отдельном окне.
//!
//! Содержимое живёт в [`PreviewView`]: он читает файл в фоне, строит индекс
//! строк для больших файлов и отдаёт страницы в `uniform_list`. Окно держит
//! только шапку, фокус и клавиши.

use std::path::PathBuf;

use fm_fs::Boundary;
use gpui_kit::component::button::Button;
use gpui_kit::component::{ActiveTheme as _, Sizable as _, h_flex, v_flex};
use gpui_kit::{
    AppContext as _, Context, FocusHandle, FontWeight, InteractiveElement as _, IntoElement,
    ParentElement as _, Render, SharedString, Styled as _, Window, div,
};

use crate::app::CloseViewerWindow;
use crate::theme;
use crate::theme::TextToken as _;
use crate::views::preview::PreviewView;

/// Контекст клавиатуры окна просмотрщика.
pub(crate) const VIEWER_CONTEXT: &str = "TotalNavigatorViewer";

/// Самостоятельное окно просмотрщика.
pub(crate) struct ViewerWindow {
    title: String,
    focus_handle: FocusHandle,
    preview: gpui_kit::Entity<PreviewView>,
}

impl ViewerWindow {
    pub(crate) fn new(
        window: &mut Window,
        cx: &mut Context<Self>,
        boundary: Boundary,
        path: PathBuf,
    ) -> Self {
        let title = path
            .file_name()
            .map(|name| name.to_string_lossy().into_owned())
            .unwrap_or_else(|| path.to_string_lossy().into_owned());

        let preview = cx.new(|cx| PreviewView::new(cx, boundary, path));
        let mut this = Self {
            title,
            focus_handle: cx.focus_handle().tab_stop(true),
            preview,
        };
        this.focus(window, cx);
        this
    }

    pub(crate) fn focus(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        window.focus(&self.focus_handle, cx);
    }

    fn request_close(&mut self, window: &mut Window) {
        window.remove_window();
    }

    fn on_close(&mut self, _: &CloseViewerWindow, window: &mut Window, _: &mut Context<Self>) {
        self.request_close(window);
    }
}

impl Render for ViewerWindow {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme();
        let background = theme.background;
        let border = theme.border;
        let foreground = theme.foreground;
        let muted = theme.muted;
        let muted_foreground = theme.muted_foreground;
        let warning = theme.warning;

        let title = self.title.clone();
        let (size, loading, indexing, lines, binary, encoding, is_image) = {
            let preview = self.preview.read(cx);
            (
                fm_core::entry::format_size(preview.size()),
                preview.is_loading(),
                preview.is_indexing(),
                preview.known_line_count(),
                preview.binary(),
                preview.encoding_label(),
                preview.is_image(),
            )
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
            )
            .child(
                div()
                    .flex_none()
                    .text_color(muted_foreground)
                    .child(SharedString::from(size)),
            );

        if is_image {
            header = header.child(
                div()
                    .flex_none()
                    .text_color(muted_foreground)
                    .child(rust_i18n::t!("viewer.image").to_string()),
            );
        }
        if let Some(encoding) = encoding {
            header = header.child(
                div()
                    .flex_none()
                    .text_color(muted_foreground)
                    .child(SharedString::from(encoding)),
            );
        }
        if binary {
            header = header.child(
                div()
                    .flex_none()
                    .text_color(warning)
                    .child(rust_i18n::t!("viewer.binary").to_string()),
            );
        }
        if loading {
            header = header.child(
                div()
                    .flex_none()
                    .text_color(muted_foreground)
                    .child(rust_i18n::t!("viewer.loading").to_string()),
            );
        } else if indexing {
            header = header.child(
                div()
                    .flex_none()
                    .text_color(muted_foreground)
                    .child(rust_i18n::t!("viewer.indexing").to_string()),
            );
        } else if let Some(lines) = lines {
            header = header.child(div().flex_none().text_color(muted_foreground).child(
                SharedString::from(rust_i18n::t!("viewer.lines", count = lines).to_string()),
            ));
        }

        header = header
            .child(
                div()
                    .flex_none()
                    .text_color(muted_foreground)
                    .child(rust_i18n::t!("viewer.hint").to_string()),
            )
            .child(
                Button::new("viewer-close")
                    .small()
                    .outline()
                    .w(theme::button_width())
                    .label(rust_i18n::t!("common.close").to_string())
                    .on_click(cx.listener(|this, _, window, _| {
                        this.request_close(window);
                    })),
            );

        v_flex()
            .size_full()
            .text_body()
            .key_context(VIEWER_CONTEXT)
            .track_focus(&self.focus_handle)
            .on_action(cx.listener(Self::on_close))
            .bg(background)
            .text_color(foreground)
            .child(header)
            .child(self.preview.clone())
    }
}
