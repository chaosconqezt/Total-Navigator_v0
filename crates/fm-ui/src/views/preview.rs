//! Переиспользуемое содержимое превью: текст, изображения и постраничная
//! загрузка больших файлов.
//!
//! Вьюха не ходит на диск из `render`: страницы читаются в фоне по запросу
//! `ensure_window`, а кадр рисует только то, что уже лежит в кэше. Это общий
//! код для F3, будущего Quick View и Markdown-превью в редакторе.

use std::collections::{HashMap, HashSet, VecDeque};
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use fm_core::CancelToken;
use fm_fs::{
    Boundary, FsError, OpenedPreview, PREVIEW_PAGE_LINES, PagedFile, PreviewFile, TextEncoding,
};
use gpui_kit::component::ActiveTheme as _;
use gpui_kit::component::{h_flex, v_flex};
use gpui_kit::{
    AnyElement, App, AppContext as _, Context, Entity, Hsla, InteractiveElement as _, IntoElement,
    ObjectFit, ParentElement as _, Render, ScrollEvent, SharedString, Styled as _,
    StyledImage as _, UniformListScrollHandle, Window, div, img, uniform_list,
};

use crate::theme;
use crate::theme::TextToken as _;
use crate::views::pane_view::error_message;

/// Сколько страниц держим в кэше.
const MAX_PAGES: usize = 16;

/// Сколько строк догружаем выше и ниже видимой области.
const PREFETCH_BACK: usize = 64;
const PREFETCH_AHEAD: usize = PREVIEW_PAGE_LINES * 3;

static NEXT_INSTANCE: AtomicU64 = AtomicU64::new(1);

/// Что именно открыто и как это читать.
enum OpenedState {
    Image(PathBuf),
    Buffered(Arc<Vec<String>>),
    Paged(PagedFile),
}

/// Состояние одного окна превью (F3, Quick View, MD-превью).
pub(crate) struct PreviewView {
    instance: u64,
    path: PathBuf,
    boundary: Boundary,
    loading: bool,
    error: Option<FsError>,
    opened: Option<OpenedState>,
    size: u64,
    encoding: Option<TextEncoding>,
    binary: bool,
    cancel: CancelToken,
    indexing: bool,
    known_lines: usize,
    visible_top: usize,
    pages: HashMap<usize, Rc<Vec<String>>>,
    partial_pages: HashSet<usize>,
    loading_pages: HashSet<usize>,
    page_order: VecDeque<usize>,
    scroll: UniformListScrollHandle,
}

impl PreviewView {
    pub(crate) fn new(cx: &mut Context<Self>, boundary: Boundary, path: PathBuf) -> Self {
        let mut this = Self {
            instance: NEXT_INSTANCE.fetch_add(1, Ordering::Relaxed),
            path,
            boundary,
            loading: true,
            error: None,
            opened: None,
            size: 0,
            encoding: None,
            binary: false,
            cancel: CancelToken::new(),
            indexing: false,
            known_lines: 0,
            visible_top: 0,
            pages: HashMap::new(),
            partial_pages: HashSet::new(),
            loading_pages: HashSet::new(),
            page_order: VecDeque::new(),
            scroll: UniformListScrollHandle::new(),
        };
        this.load(cx);
        this.start_scroll_watch(cx);
        this
    }

    /// Подстраховка на случай, если список не пробросил scroll-событие
    /// родителю: раз в 150 мс сверяем верхнюю строку и догружаем страницы.
    fn start_scroll_watch(&mut self, cx: &mut Context<Self>) {
        cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor()
                    .timer(Duration::from_millis(150))
                    .await;
                let alive = this.update(cx, |this, cx| {
                    let top = this.scroll_top();
                    if top != this.visible_top {
                        this.visible_top = top;
                        this.ensure_window(
                            top.saturating_sub(PREFETCH_BACK),
                            top.saturating_add(PREFETCH_AHEAD),
                            cx,
                        );
                    }
                });
                if alive.is_err() {
                    break;
                }
            }
        })
        .detach();
    }

    pub(crate) fn size(&self) -> u64 {
        self.size
    }

    pub(crate) fn encoding_label(&self) -> Option<&'static str> {
        self.encoding.map(TextEncoding::label)
    }

    pub(crate) fn binary(&self) -> bool {
        self.binary
    }

    pub(crate) fn is_image(&self) -> bool {
        matches!(self.opened, Some(OpenedState::Image(_)))
    }

    pub(crate) fn is_loading(&self) -> bool {
        self.loading
    }

    pub(crate) fn is_indexing(&self) -> bool {
        self.indexing
    }

    pub(crate) fn known_line_count(&self) -> Option<usize> {
        match &self.opened {
            Some(OpenedState::Buffered(lines)) => Some(lines.len()),
            Some(OpenedState::Paged(file)) => file.known_line_count(),
            Some(OpenedState::Image(_)) | None => None,
        }
    }

    fn load(&mut self, cx: &mut Context<Self>) {
        let boundary = self.boundary.clone();
        let path = self.path.clone();
        let task = cx.background_spawn(async move {
            fm_fs::open_preview(&boundary, &path, fm_fs::PREVIEW_LIMIT)
        });

        cx.spawn(async move |this, cx| {
            let result = task.await;
            this.update(cx, |this, cx| {
                this.loading = false;
                match result {
                    Ok(opened) => this.apply_opened(opened, cx),
                    Err(error) => {
                        this.error = Some(error);
                        cx.notify();
                    }
                }
            })
            .ok();
        })
        .detach();
    }

    fn apply_opened(&mut self, opened: OpenedPreview, cx: &mut Context<Self>) {
        self.size = opened.size;
        self.encoding = opened.encoding;
        self.binary = opened.binary;
        self.error = None;

        match opened.content {
            PreviewFile::Image => {
                self.opened = Some(OpenedState::Image(opened.path));
                self.indexing = false;
                self.known_lines = 0;
            }
            PreviewFile::Buffered(text) => {
                self.known_lines = text.lines.len();
                self.opened = Some(OpenedState::Buffered(text.lines));
                self.indexing = false;
            }
            PreviewFile::Paged(file) => {
                self.known_lines = file.partial_line_count();
                self.indexing = !file.is_indexed();
                self.opened = Some(OpenedState::Paged(file.clone()));
                self.start_index(file, cx);
            }
        }

        self.ensure_window(
            self.visible_top.saturating_sub(PREFETCH_BACK),
            self.visible_top.saturating_add(PREFETCH_AHEAD),
            cx,
        );
        cx.notify();
    }

    fn start_index(&mut self, file: PagedFile, cx: &mut Context<Self>) {
        let cancel = self.cancel.clone();
        let task_file = file.clone();
        let task = cx.background_spawn(async move { task_file.build_index(&cancel, |_| {}) });

        cx.spawn(async move |this, cx| {
            let result = task.await;
            this.update(cx, |this, cx| {
                this.indexing = false;
                if let Err(error) = result
                    && !matches!(error, FsError::Canceled)
                {
                    this.error = Some(error);
                }
                if let Some(OpenedState::Paged(file)) = &this.opened {
                    this.known_lines = file.partial_line_count();
                }
                cx.notify();
            })
            .ok();
        })
        .detach();

        let poll_file = file;
        cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor()
                    .timer(Duration::from_millis(80))
                    .await;
                let partial = poll_file.partial_line_count();
                let complete = poll_file.is_indexed();
                let alive = this.update(cx, |this, cx| {
                    if this.known_lines != partial {
                        this.known_lines = partial;
                        cx.notify();
                    }
                    if complete {
                        this.indexing = false;
                    }
                    let top = this.visible_top;
                    this.ensure_window(
                        top.saturating_sub(PREFETCH_BACK),
                        top.saturating_add(PREFETCH_AHEAD),
                        cx,
                    );
                    this.indexing
                });
                if !matches!(alive, Ok(true)) {
                    break;
                }
            }
        })
        .detach();
    }

    fn ensure_window(&mut self, start: usize, end: usize, cx: &mut Context<Self>) {
        if self.known_lines == 0 {
            return;
        }
        let start = start.min(self.known_lines - 1);
        let end = end.min(self.known_lines);
        if start >= end {
            return;
        }

        let first = start / PREVIEW_PAGE_LINES;
        let last = (end - 1) / PREVIEW_PAGE_LINES;
        for page in first..=last {
            self.ensure_page(page, cx);
        }
    }

    fn ensure_page(&mut self, page: usize, cx: &mut Context<Self>) {
        let Some(OpenedState::Paged(file)) = &self.opened else {
            return;
        };
        let page_start = page * PREVIEW_PAGE_LINES;
        if page_start >= self.known_lines {
            return;
        }

        if self.pages.contains_key(&page) {
            self.page_order.retain(|existing| *existing != page);
            self.page_order.push_back(page);
            let page_end = page_start + PREVIEW_PAGE_LINES;
            if !self.partial_pages.contains(&page) || (self.indexing && self.known_lines < page_end)
            {
                return;
            }
            // Страница была прочитана на неполном индексе и теперь выросла.
            self.pages.remove(&page);
            self.partial_pages.remove(&page);
        }
        if self.loading_pages.contains(&page) {
            return;
        }

        // Первую страницу ждём, пока индекс наберёт хотя бы её целиком:
        // иначе повторные догрузки будут идти на каждый шаг индекса.
        if self.indexing && page == 0 && self.known_lines < PREVIEW_PAGE_LINES {
            return;
        }

        let count = PREVIEW_PAGE_LINES.min(self.known_lines - page_start);
        if count == 0 {
            return;
        }
        let partial = self.indexing && page_start + count == self.known_lines;
        let file = file.clone();
        self.loading_pages.insert(page);
        let task = cx.background_spawn(async move { file.read_lines(page_start, count) });

        cx.spawn(async move |this, cx| {
            let result = task.await;
            this.update(cx, |this, cx| {
                this.loading_pages.remove(&page);
                match result {
                    Ok(lines) => {
                        this.insert_page(page, Rc::new(lines), partial);
                        cx.notify();
                    }
                    Err(error) => {
                        this.error = Some(error);
                        cx.notify();
                    }
                }
            })
            .ok();
        })
        .detach();
    }

    fn insert_page(&mut self, page: usize, lines: Rc<Vec<String>>, partial: bool) {
        self.pages.insert(page, lines);
        self.page_order.retain(|existing| *existing != page);
        self.page_order.push_back(page);
        if partial {
            self.partial_pages.insert(page);
        } else {
            self.partial_pages.remove(&page);
        }

        while self.page_order.len() > MAX_PAGES {
            if let Some(oldest) = self.page_order.pop_front() {
                self.pages.remove(&oldest);
                self.partial_pages.remove(&oldest);
            }
        }
    }

    fn on_scroll(&mut self, _: &ScrollEvent, window: &mut Window, cx: &mut Context<Self>) {
        cx.defer_in(window, |this, _, cx| {
            let top = this.scroll_top();
            this.visible_top = top;
            this.ensure_window(
                top.saturating_sub(PREFETCH_BACK),
                top.saturating_add(PREFETCH_AHEAD),
                cx,
            );
        });
    }

    fn scroll_top(&self) -> usize {
        self.scroll.0.borrow().base_handle.logical_scroll_top().0
    }

    fn line_text(&self, index: usize) -> Option<&str> {
        match &self.opened {
            Some(OpenedState::Buffered(lines)) => lines.get(index).map(String::as_str),
            Some(OpenedState::Paged(_)) => {
                let page = index / PREVIEW_PAGE_LINES;
                let offset = index % PREVIEW_PAGE_LINES;
                self.pages
                    .get(&page)
                    .and_then(|lines| lines.get(offset))
                    .map(String::as_str)
            }
            Some(OpenedState::Image(_)) | None => None,
        }
    }

    fn render_line(&self, index: usize, cx: &App) -> AnyElement {
        let theme = cx.theme();
        let (text, color) = match self.line_text(index) {
            Some(text) => (text.to_string(), theme.foreground),
            None => ("…".to_string(), theme.muted_foreground),
        };

        h_flex()
            .h(theme::row_height())
            .w_full()
            .px_2()
            .gap_2()
            .text_body()
            .child(
                h_flex()
                    .w(theme::line_number_width())
                    .flex_none()
                    .justify_end()
                    .text_color(theme.muted_foreground)
                    .child(SharedString::from(format!("{}", index + 1))),
            )
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .text_color(color)
                    .child(SharedString::from(text)),
            )
            .into_any_element()
    }

    fn render_lines(&self, count: usize, entity: Entity<Self>) -> AnyElement {
        let id = SharedString::from(format!("preview-lines-{}", self.instance));
        uniform_list(id, count, move |range, _, cx| {
            let view = entity.read(cx);
            range
                .map(|index| view.render_line(index, cx))
                .collect::<Vec<AnyElement>>()
        })
        .track_scroll(&self.scroll)
        .flex_1()
        .min_h_0()
        .w_full()
        .into_any_element()
    }
}

impl Drop for PreviewView {
    fn drop(&mut self) {
        self.cancel.cancel();
    }
}

impl Render for PreviewView {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme();
        let background = theme.background;
        let foreground = theme.foreground;
        let muted_foreground = theme.muted_foreground;
        let danger = theme.danger;
        let error = self.error.as_ref().map(error_message);
        let instance = self.instance;
        let entity = cx.entity();

        let body: AnyElement = if let Some(error) = error {
            v_flex()
                .flex_1()
                .min_h_0()
                .items_center()
                .justify_center()
                .child(
                    div()
                        .text_body()
                        .text_color(danger)
                        .child(SharedString::from(error)),
                )
                .into_any_element()
        } else if self.loading {
            empty_message(
                rust_i18n::t!("viewer.loading").to_string(),
                muted_foreground,
            )
        } else {
            match self.opened.as_ref() {
                Some(OpenedState::Image(path)) => render_image(
                    path,
                    instance,
                    muted_foreground,
                    rust_i18n::t!("viewer.loading_image").to_string(),
                ),
                Some(OpenedState::Buffered(lines)) if lines.is_empty() => {
                    empty_message(rust_i18n::t!("viewer.empty").to_string(), muted_foreground)
                }
                Some(OpenedState::Buffered(lines)) => self.render_lines(lines.len(), entity),
                Some(OpenedState::Paged(_))
                    if self.indexing && self.known_lines < PREVIEW_PAGE_LINES =>
                {
                    empty_message(
                        rust_i18n::t!("viewer.indexing").to_string(),
                        muted_foreground,
                    )
                }
                Some(OpenedState::Paged(_)) if self.known_lines == 0 => {
                    empty_message(rust_i18n::t!("viewer.empty").to_string(), muted_foreground)
                }
                Some(OpenedState::Paged(_)) => self.render_lines(self.known_lines, entity),
                None => empty_message(
                    rust_i18n::t!("viewer.loading").to_string(),
                    muted_foreground,
                ),
            }
        };

        v_flex()
            .flex_1()
            .min_h_0()
            .w_full()
            .bg(background)
            .text_color(foreground)
            .on_scroll(cx.listener(Self::on_scroll))
            .child(body)
    }
}

fn empty_message(message: String, color: Hsla) -> AnyElement {
    v_flex()
        .flex_1()
        .min_h_0()
        .items_center()
        .justify_center()
        .child(
            div()
                .text_body()
                .text_color(color)
                .child(SharedString::from(message)),
        )
        .into_any_element()
}

fn render_image(path: &Path, instance: u64, muted_foreground: Hsla, loading: String) -> AnyElement {
    let fallback = rust_i18n::t!("viewer.image_failed").to_string();

    v_flex()
        .flex_1()
        .min_h_0()
        .w_full()
        .p_2()
        .items_center()
        .justify_center()
        .child(
            img(path)
                .id(SharedString::from(format!("preview-image-{instance}")))
                .w_full()
                .h_full()
                .object_fit(ObjectFit::ScaleDown)
                .with_loading(move || {
                    div()
                        .text_body()
                        .text_color(muted_foreground)
                        .child(SharedString::from(loading.clone()))
                        .into_any_element()
                })
                .with_fallback(move || {
                    div()
                        .text_body()
                        .text_color(muted_foreground)
                        .child(SharedString::from(fallback.clone()))
                        .into_any_element()
                }),
        )
        .into_any_element()
}
