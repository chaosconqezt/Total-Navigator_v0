//! Окно просмотрщика (F3): текст и изображения в отдельном окне.
//!
//! Содержимое живёт в [`PreviewView`]: он читает файл в фоне, строит индекс
//! строк для больших файлов и отдаёт страницы в `uniform_list`. Окно держит
//! только шапку, фокус и клавиши.

use std::collections::HashSet;
use std::path::PathBuf;

use fm_fs::Boundary;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::{ActiveTheme as _, Selectable as _, Sizable as _, h_flex, v_flex};
use gpui_kit::{
    AnyWindowHandle, App, AppContext as _, Bounds, Context, FocusHandle, FontWeight,
    InteractiveElement as _, IntoElement, KeyBinding, ParentElement as _, Render, SharedString,
    Styled as _, Window, WindowBounds, WindowOptions, actions, div, size,
};

use crate::theme;
use crate::theme::TextToken as _;
use crate::views::preview::PreviewView;

/// Контекст клавиатуры окна просмотрщика.
pub(crate) const VIEWER_CONTEXT: &str = "TotalNavigatorViewer";

actions!(
    total_navigator_viewer,
    [
        CloseViewerWindow,
        ZoomIn,
        ZoomOut,
        ZoomReset,
        NextProblem,
        PreviousProblem,
        ToggleAnsi,
        ToggleWrap,
        OpenSearch,
        ScrollLeft,
        ScrollRight,
    ]
);

/// Регистрирует клавиши окна просмотрщика. Новые фичевые шорткаты F3
/// добавляются здесь, а не в `app.rs`.
pub(crate) fn init(cx: &mut App) {
    cx.bind_keys([
        KeyBinding::new("escape", CloseViewerWindow, Some(VIEWER_CONTEXT)),
        KeyBinding::new("ctrl-w", CloseViewerWindow, Some(VIEWER_CONTEXT)),
        KeyBinding::new("ctrl-=", ZoomIn, Some(VIEWER_CONTEXT)),
        KeyBinding::new("ctrl-shift-=", ZoomIn, Some(VIEWER_CONTEXT)),
        KeyBinding::new("ctrl-+", ZoomIn, Some(VIEWER_CONTEXT)),
        KeyBinding::new("ctrl--", ZoomOut, Some(VIEWER_CONTEXT)),
        KeyBinding::new("ctrl-0", ZoomReset, Some(VIEWER_CONTEXT)),
        KeyBinding::new("f8", NextProblem, Some(VIEWER_CONTEXT)),
        KeyBinding::new("shift-f8", PreviousProblem, Some(VIEWER_CONTEXT)),
        KeyBinding::new("ctrl-shift-a", ToggleAnsi, Some(VIEWER_CONTEXT)),
        KeyBinding::new("ctrl-f", OpenSearch, Some(VIEWER_CONTEXT)),
        KeyBinding::new("alt-z", ToggleWrap, Some(VIEWER_CONTEXT)),
        KeyBinding::new("alt-left", ScrollLeft, Some(VIEWER_CONTEXT)),
        KeyBinding::new("alt-right", ScrollRight, Some(VIEWER_CONTEXT)),
    ]);
}

/// Реестр открытых окон просмотрщика: одно окно на путь.
///
/// Живёт в модуле фичи, чтобы открытие, фокус и будущие команды F3
/// не требовали правок общего `app.rs`.
#[derive(Default)]
pub(crate) struct ViewerHost {
    windows: Vec<OpenViewer>,
}

impl ViewerHost {
    /// Открывает окно для пути или активирует уже открытое.
    ///
    /// При ошибке создания окна возвращает готовое для статусной строки
    /// сообщение; состояние приложения остаётся прежним.
    pub(crate) fn open(
        &mut self,
        boundary: Boundary,
        path: PathBuf,
        title: String,
        cx: &mut App,
    ) -> Result<(), String> {
        let open: HashSet<_> = cx
            .windows()
            .iter()
            .map(|handle| handle.window_id())
            .collect();
        self.windows
            .retain(|viewer| open.contains(&viewer.window.window_id()));

        if let Some(existing) = self.windows.iter().find(|viewer| viewer.path == path) {
            let view = existing.view.clone();
            let _ = existing.window.update(cx, |_, window, cx| {
                window.activate_window();
                view.update(cx, |view, cx| view.focus(window, cx));
            });
            return Ok(());
        }

        let view_boundary = boundary.clone();
        let view_path = path.clone();
        let result = gpui_kit::open_window(
            WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(Bounds::centered(
                    None,
                    size(theme::viewer_window_width(), theme::viewer_window_height()),
                    cx,
                ))),
                ..WindowOptions::default()
            },
            cx,
            move |window, cx| {
                window.set_window_title(&format!("{title} — Total Navigator"));
                cx.new(|cx| ViewerWindow::new(window, cx, view_boundary, view_path))
            },
        );

        match result {
            Ok((window, view)) => {
                self.windows.push(OpenViewer { path, window, view });
                Ok(())
            }
            Err(error) => {
                Err(rust_i18n::t!("viewer.open_failed", message = error.to_string()).to_string())
            }
        }
    }
}

/// Независимое окно просмотрщика, открытое из панели.
struct OpenViewer {
    path: PathBuf,
    window: AnyWindowHandle,
    view: gpui_kit::Entity<ViewerWindow>,
}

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

        let preview = cx.new(|cx| PreviewView::new(window, cx, boundary, path));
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

    fn on_close(&mut self, _: &CloseViewerWindow, window: &mut Window, cx: &mut Context<Self>) {
        if self.preview.read(cx).search_open() {
            self.preview
                .update(cx, |preview, cx| preview.close_search(cx));
            self.focus(window, cx);
        } else {
            self.request_close(window);
        }
    }

    fn on_toggle_wrap(&mut self, _: &ToggleWrap, _: &mut Window, cx: &mut Context<Self>) {
        self.preview
            .update(cx, |preview, cx| preview.toggle_wrap(cx));
    }

    fn on_open_search(&mut self, _: &OpenSearch, window: &mut Window, cx: &mut Context<Self>) {
        self.preview
            .update(cx, |preview, cx| preview.open_search(window, cx));
    }

    fn on_scroll_left(&mut self, _: &ScrollLeft, _: &mut Window, cx: &mut Context<Self>) {
        self.preview
            .update(cx, |preview, cx| preview.scroll_horizontal(-1.0, cx));
    }

    fn on_scroll_right(&mut self, _: &ScrollRight, _: &mut Window, cx: &mut Context<Self>) {
        self.preview
            .update(cx, |preview, cx| preview.scroll_horizontal(1.0, cx));
    }

    fn on_zoom_in(&mut self, _: &ZoomIn, _: &mut Window, cx: &mut Context<Self>) {
        self.preview
            .update(cx, |preview, cx| preview.zoom_by(1, cx));
    }

    fn on_zoom_out(&mut self, _: &ZoomOut, _: &mut Window, cx: &mut Context<Self>) {
        self.preview
            .update(cx, |preview, cx| preview.zoom_by(-1, cx));
    }

    fn on_zoom_reset(&mut self, _: &ZoomReset, _: &mut Window, cx: &mut Context<Self>) {
        self.preview
            .update(cx, |preview, cx| preview.zoom_reset(cx));
    }

    fn on_next_problem(&mut self, _: &NextProblem, _: &mut Window, cx: &mut Context<Self>) {
        self.preview
            .update(cx, |preview, cx| preview.jump_problem(true, cx));
    }

    fn on_previous_problem(&mut self, _: &PreviousProblem, _: &mut Window, cx: &mut Context<Self>) {
        self.preview
            .update(cx, |preview, cx| preview.jump_problem(false, cx));
    }

    fn on_toggle_ansi(&mut self, _: &ToggleAnsi, _: &mut Window, cx: &mut Context<Self>) {
        self.preview
            .update(cx, |preview, cx| preview.toggle_ansi(cx));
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
        let (
            size,
            loading,
            indexing,
            lines,
            binary,
            encoding,
            is_image,
            is_markdown,
            is_diff,
            ansi,
            has_ansi,
            wrap,
            zoom,
            notice,
        ) = {
            let preview = self.preview.read(cx);
            (
                fm_core::entry::format_size(preview.size()),
                preview.is_loading(),
                preview.is_indexing(),
                preview.known_line_count(),
                preview.binary(),
                preview.encoding_label(),
                preview.is_image(),
                preview.is_markdown(),
                preview.is_diff(),
                preview.ansi_enabled(),
                preview.has_ansi(),
                preview.wrap(),
                preview.zoom_label(),
                preview.notice().map(str::to_string),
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
            )
            .child(
                div()
                    .flex_none()
                    .text_color(muted_foreground)
                    .child(SharedString::from(zoom)),
            );

        if is_image {
            header = header.child(
                div()
                    .flex_none()
                    .text_color(muted_foreground)
                    .child(rust_i18n::t!("viewer.image").to_string()),
            );
        }
        if is_markdown {
            header = header.child(
                div()
                    .flex_none()
                    .text_color(muted_foreground)
                    .child(rust_i18n::t!("viewer.markdown").to_string()),
            );
        }
        if is_diff {
            header = header.child(
                div()
                    .flex_none()
                    .text_color(muted_foreground)
                    .child(rust_i18n::t!("viewer.diff").to_string()),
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

        if let Some(notice) = notice {
            header = header.child(
                div()
                    .flex_none()
                    .text_color(muted_foreground)
                    .child(SharedString::from(notice)),
            );
        }
        if has_ansi {
            header = header.child(
                Button::new("viewer-ansi")
                    .small()
                    .ghost()
                    .selected(ansi)
                    .w(theme::button_width())
                    .label("ANSI")
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.preview
                            .update(cx, |preview, cx| preview.toggle_ansi(cx));
                    })),
            );
        }
        if !is_image {
            header = header.child(
                Button::new("viewer-find")
                    .small()
                    .ghost()
                    .w(theme::button_width())
                    .label(rust_i18n::t!("viewer.find").to_string())
                    .on_click(cx.listener(|this, _, window, cx| {
                        this.preview
                            .update(cx, |preview, cx| preview.open_search(window, cx));
                    })),
            );
        }
        if !is_image && !is_markdown {
            header = header.child(
                Button::new("viewer-wrap")
                    .small()
                    .ghost()
                    .selected(wrap)
                    .w(theme::button_width())
                    .label(rust_i18n::t!("viewer.wrap").to_string())
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.preview
                            .update(cx, |preview, cx| preview.toggle_wrap(cx));
                    })),
            );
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
            .on_action(cx.listener(Self::on_zoom_in))
            .on_action(cx.listener(Self::on_zoom_out))
            .on_action(cx.listener(Self::on_zoom_reset))
            .on_action(cx.listener(Self::on_next_problem))
            .on_action(cx.listener(Self::on_previous_problem))
            .on_action(cx.listener(Self::on_toggle_ansi))
            .on_action(cx.listener(Self::on_toggle_wrap))
            .on_action(cx.listener(Self::on_open_search))
            .on_action(cx.listener(Self::on_scroll_left))
            .on_action(cx.listener(Self::on_scroll_right))
            .bg(background)
            .text_color(foreground)
            .child(header)
            .child(self.preview.clone())
    }
}
