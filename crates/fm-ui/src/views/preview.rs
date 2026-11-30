//! Переиспользуемое содержимое превью: текст, изображения и постраничная
//! загрузка больших файлов.
//!
//! Вьюха не ходит на диск из `render`: страницы читаются в фоне по запросу
//! `ensure_window`, а кадр рисует только то, что уже лежит в кэше. Это общий
//! код для F3, будущего Quick View и Markdown-превью в редакторе.

use std::borrow::Cow;
use std::collections::{HashMap, HashSet, VecDeque};
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use fm_core::CancelToken;
use fm_core::highlight::{self, AnsiColor, AnsiSpan, AnsiStyle, DiffKind, LineClass, LogLevel};
use fm_core::markdown::{self, MarkdownKind, MarkdownLine, MarkdownSpan};
use fm_fs::{
    Boundary, FsError, IndexUpdate, OpenedPreview, PREVIEW_PAGE_LINES, PagedFile, PreviewFile,
    TextEncoding,
};
use gpui_kit::component::ActiveTheme as _;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::component::{Sizable as _, Theme, h_flex, v_flex};
use gpui_kit::{
    AnyElement, App, AppContext as _, Context, Entity, Focusable as _, FontWeight, Hsla,
    InteractiveElement as _, IntoElement, ObjectFit, ParentElement as _, Pixels, Render,
    ScrollDelta, ScrollEvent, ScrollStrategy, SharedString, Styled as _, StyledImage as _,
    Subscription, UniformListScrollHandle, Window, div, img, uniform_list,
};

use crate::theme;
use crate::theme::TextToken as _;
use crate::views::pane_view::error_message;

/// Сколько страниц держим в кэше.
const MAX_PAGES: usize = 16;

/// Сколько строк догружаем выше и ниже видимой области.
const PREFETCH_BACK: usize = 64;
const PREFETCH_AHEAD: usize = PREVIEW_PAGE_LINES * 3;

/// Сколько совпадений храним для переходов; общее число считается всегда.
const MAX_SEARCH_MATCHES: usize = 50_000;

/// Пауза перед запуском поиска: набор текста не должен запускать полный
/// проход по файлу на каждый символ.
const SEARCH_DEBOUNCE: Duration = Duration::from_millis(180);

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
    md_lines: Option<Rc<Vec<MarkdownLine>>>,
    cancel: CancelToken,
    indexing: bool,
    known_lines: usize,
    visible_top: usize,
    pages: HashMap<usize, Rc<Vec<String>>>,
    partial_pages: HashSet<usize>,
    loading_pages: HashSet<usize>,
    page_order: VecDeque<usize>,
    scroll: UniformListScrollHandle,
    load_generation: u64,
    /// Поколение страниц: дописывание файла сбрасывает устаревшие загрузки.
    page_epoch: u64,
    reload_pending: bool,
    diff: bool,
    zoom: usize,
    zoom_accum: f32,
    ansi: bool,
    ansi_touched: bool,
    has_ansi: bool,
    notice: Option<String>,
    jump_cancel: CancelToken,
    wrap: bool,
    wrap_columns: usize,
    /// Ширина окна из последнего кадра: нужна, чтобы пересчитать перенос
    /// при зуме, не дожидаясь следующего `render`.
    viewport: Pixels,
    /// Ширина окна, которую ждём применить: пересчёт переноса идёт не в кадре.
    wrap_pending_columns: Option<usize>,
    /// То же значение, увиденное на прошлом тике: ширина устоялась.
    wrap_seen_columns: Option<usize>,
    wrap_page_offsets: Vec<usize>,
    /// Префиксные суммы display-строк загруженной страницы: `prefix[i]` — сколько
    /// display-строк занимают логические строки до `i`.
    wrap_page_prefix: HashMap<usize, Rc<Vec<usize>>>,
    wrap_buffered_rows: Vec<usize>,
    wrap_buffered_offsets: Vec<usize>,
    h_offset: f32,
    search: Entity<InputState>,
    search_open: bool,
    search_query: String,
    search_matches: Vec<usize>,
    search_total: usize,
    search_current: usize,
    searching: bool,
    search_generation: u64,
    search_debounce: u64,
    search_covered: usize,
    search_cancel: CancelToken,
    _search_subscription: Subscription,
}

impl PreviewView {
    pub(crate) fn new(
        window: &mut Window,
        cx: &mut Context<Self>,
        boundary: Boundary,
        path: PathBuf,
    ) -> Self {
        let diff = is_diff_path(&path);
        let zoom = theme::VIEWER_ZOOM_STEPS
            .iter()
            .position(|step| *step == theme::VIEWER_ZOOM_DEFAULT)
            .unwrap_or(0);
        let zoom_percent = theme::VIEWER_ZOOM_STEPS[zoom];
        let wrap_columns =
            theme::viewer_wrap_columns(cx.theme(), window.bounds().size.width, zoom_percent);
        let search = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder(rust_i18n::t!("viewer.search_placeholder").to_string())
        });
        let search_subscription = cx.subscribe_in(
            &search,
            window,
            |this, state, event: &InputEvent, _window, cx| match event {
                InputEvent::Change => {
                    this.search_query = state.read(cx).value().to_string();
                    this.schedule_search(cx);
                }
                InputEvent::PressEnter { secondary, .. } => {
                    if this.search_matches.is_empty() {
                        // Enter до истечения паузы: не ждём дебаунс.
                        this.search_debounce = this.search_debounce.wrapping_add(1);
                        this.start_search(cx);
                    } else {
                        this.search_step(if *secondary { -1 } else { 1 }, cx);
                    }
                }
                _ => {}
            },
        );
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
            md_lines: None,
            cancel: CancelToken::new(),
            indexing: false,
            known_lines: 0,
            visible_top: 0,
            pages: HashMap::new(),
            partial_pages: HashSet::new(),
            loading_pages: HashSet::new(),
            page_order: VecDeque::new(),
            scroll: UniformListScrollHandle::new(),
            load_generation: 0,
            page_epoch: 0,
            reload_pending: false,
            diff,
            zoom,
            zoom_accum: 0.0,
            ansi: false,
            ansi_touched: false,
            has_ansi: false,
            notice: None,
            jump_cancel: CancelToken::new(),
            wrap: false,
            wrap_columns,
            viewport: window.bounds().size.width,
            wrap_pending_columns: None,
            wrap_seen_columns: None,
            wrap_page_offsets: Vec::new(),
            wrap_page_prefix: HashMap::new(),
            wrap_buffered_rows: Vec::new(),
            wrap_buffered_offsets: Vec::new(),
            h_offset: 0.0,
            search,
            search_open: false,
            search_query: String::new(),
            search_matches: Vec::new(),
            search_total: 0,
            search_current: 0,
            searching: false,
            search_generation: 0,
            search_debounce: 0,
            search_covered: 0,
            search_cancel: CancelToken::new(),
            _search_subscription: search_subscription,
        };
        this.load(cx);
        this.start_scroll_watch(cx);
        this.start_reload_watch(cx);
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
                    this.apply_pending_wrap(cx);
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

    pub(crate) fn is_markdown(&self) -> bool {
        self.md_lines.is_some()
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

    pub(crate) fn is_diff(&self) -> bool {
        self.diff
    }

    pub(crate) fn notice(&self) -> Option<&str> {
        self.notice.as_deref()
    }

    pub(crate) fn has_ansi(&self) -> bool {
        self.has_ansi
    }

    pub(crate) fn ansi_enabled(&self) -> bool {
        self.ansi
    }

    fn zoom_percent(&self) -> u16 {
        theme::VIEWER_ZOOM_STEPS[self.zoom]
    }

    pub(crate) fn zoom_label(&self) -> String {
        format!("{}%", self.zoom_percent())
    }

    pub(crate) fn zoom_by(&mut self, steps: isize, cx: &mut Context<Self>) {
        let last = theme::VIEWER_ZOOM_STEPS.len().saturating_sub(1);
        let index = (self.zoom as isize + steps).clamp(0, last as isize) as usize;
        if index != self.zoom {
            self.zoom = index;
            self.refresh_wrap_columns(cx);
            cx.notify();
        }
    }

    pub(crate) fn zoom_reset(&mut self, cx: &mut Context<Self>) {
        let default = theme::VIEWER_ZOOM_STEPS
            .iter()
            .position(|step| *step == theme::VIEWER_ZOOM_DEFAULT)
            .unwrap_or(0);
        if self.zoom != default {
            self.zoom = default;
            self.refresh_wrap_columns(cx);
            cx.notify();
        }
    }

    pub(crate) fn toggle_ansi(&mut self, cx: &mut Context<Self>) {
        self.ansi_touched = true;
        self.ansi = !self.ansi;
        self.notice = None;
        cx.notify();
    }

    pub(crate) fn wrap(&self) -> bool {
        self.wrap
    }

    pub(crate) fn toggle_wrap(&mut self, cx: &mut Context<Self>) {
        if self.md_lines.is_some() || self.is_image() {
            return;
        }
        self.wrap_pending_columns = None;
        self.wrap_seen_columns = None;
        self.wrap = !self.wrap;
        self.h_offset = 0.0;
        if self.wrap {
            self.rebuild_wrap();
        } else {
            self.wrap_page_offsets.clear();
            self.wrap_page_prefix.clear();
            self.wrap_buffered_rows.clear();
            self.wrap_buffered_offsets.clear();
        }
        let display = self.line_to_display(self.visible_top);
        self.scroll.scroll_to_item(display, ScrollStrategy::Top);
        self.notice = None;
        cx.notify();
    }

    /// Запоминает ширину окна для переноса. Ширина известна только в `render`,
    /// поэтому сам пересчёт offsets делает сторожевой тик, когда ширина
    /// устоялась: иначе перетаскивание границы окна перестраивало бы весь
    /// индекс display-строк на каждый кадр.
    fn request_wrap_columns(&mut self, viewport: Pixels, theme: &Theme) {
        let columns = theme::viewer_wrap_columns(theme, viewport, self.zoom_percent());
        if columns == self.wrap_columns {
            self.wrap_pending_columns = None;
            self.wrap_seen_columns = None;
            return;
        }
        if !self.wrap {
            self.wrap_columns = columns;
            self.wrap_pending_columns = None;
            self.wrap_seen_columns = None;
            return;
        }
        if self.wrap_pending_columns != Some(columns) {
            self.wrap_pending_columns = Some(columns);
            self.wrap_seen_columns = None;
        }
    }

    /// Немедленно пересчитывает колонки переноса: зум — разовое действие,
    /// откладывать раскладку до тика не нужно.
    fn refresh_wrap_columns(&mut self, cx: &mut Context<Self>) {
        let columns = theme::viewer_wrap_columns(cx.theme(), self.viewport, self.zoom_percent());
        self.wrap_pending_columns = None;
        self.wrap_seen_columns = None;
        if columns != self.wrap_columns {
            self.wrap_columns = columns;
            if self.wrap {
                self.rebuild_wrap();
            }
        }
    }

    /// Применяет отложенную ширину, когда она продержалась целый тик.
    fn apply_pending_wrap(&mut self, cx: &mut Context<Self>) {
        let Some(columns) = self.wrap_pending_columns else {
            return;
        };
        if self.wrap_seen_columns != Some(columns) {
            self.wrap_seen_columns = Some(columns);
            return;
        }
        self.wrap_pending_columns = None;
        self.wrap_seen_columns = None;
        self.wrap_columns = columns;
        if self.wrap {
            self.rebuild_wrap();
            // Держим ту же логическую строку у верхней границы после
            // переразбиения: иначе при сужении окна текст «уезжает».
            let display = self.line_to_display(self.visible_top);
            self.scroll.scroll_to_item(display, ScrollStrategy::Top);
            cx.notify();
        }
    }

    /// Строит индекс display-строк для переноса. Незагруженные страницы
    /// большого файла дают по одной строке на логическую; когда страница
    /// подгружается, её высота уточняется.
    fn rebuild_wrap(&mut self) {
        self.wrap_page_offsets.clear();
        self.wrap_page_prefix.clear();
        self.wrap_buffered_rows.clear();
        self.wrap_buffered_offsets.clear();
        if !self.wrap {
            return;
        }
        let columns = self.wrap_columns.max(1);

        match &self.opened {
            Some(OpenedState::Buffered(lines)) => {
                let markdown = self.md_lines.is_some();
                let mut offsets = Vec::with_capacity(lines.len() + 1);
                offsets.push(0);
                self.wrap_buffered_rows.reserve(lines.len());
                let mut total = 0;
                for line in lines.iter() {
                    let rows = if markdown {
                        1
                    } else {
                        wrap_row_count(line, columns)
                    };
                    self.wrap_buffered_rows.push(rows);
                    total += rows;
                    offsets.push(total);
                }
                self.wrap_buffered_offsets = offsets;
            }
            Some(OpenedState::Paged(_)) => {
                let pages = self.page_count();
                let mut offsets = Vec::with_capacity(pages + 1);
                offsets.push(0);
                let mut total = 0;
                for page in 0..pages {
                    let count =
                        PREVIEW_PAGE_LINES.min(self.known_lines - page * PREVIEW_PAGE_LINES);
                    let rows = if self.pages.contains_key(&page) {
                        let prefix = self.build_page_prefix(page, count, columns);
                        let sum = prefix.last().copied().unwrap_or(0);
                        self.wrap_page_prefix.insert(page, Rc::new(prefix));
                        sum
                    } else {
                        self.wrap_page_prefix.remove(&page);
                        count
                    };
                    total += rows;
                    offsets.push(total);
                }
                self.wrap_page_offsets = offsets;
            }
            Some(OpenedState::Image(_)) | None => {}
        }
    }

    /// Пересчитывает только offsets по уже готовым префиксам страниц.
    ///
    /// Вызывается, когда выросло число известных строк при индексации:
    /// содержимое загруженных страниц не изменилось, поэтому обёртку строк
    /// заново считать не нужно — меняется лишь вклад ещё не загруженных страниц.
    fn refresh_wrap_offsets(&mut self) {
        if !self.wrap {
            return;
        }
        if !matches!(self.opened, Some(OpenedState::Paged(_))) {
            return;
        }
        let columns = self.wrap_columns.max(1);
        let pages = self.page_count();
        let mut offsets = Vec::with_capacity(pages + 1);
        offsets.push(0);
        let mut total = 0;
        for page in 0..pages {
            let count = PREVIEW_PAGE_LINES.min(self.known_lines - page * PREVIEW_PAGE_LINES);
            let rows = if self.pages.contains_key(&page) {
                let cached = self
                    .wrap_page_prefix
                    .get(&page)
                    .filter(|prefix| prefix.len() == count + 1)
                    .and_then(|prefix| prefix.last().copied());
                match cached {
                    Some(rows) => rows,
                    None => {
                        let prefix = Rc::new(self.build_page_prefix(page, count, columns));
                        let rows = prefix.last().copied().unwrap_or(count);
                        self.wrap_page_prefix.insert(page, prefix);
                        rows
                    }
                }
            } else {
                self.wrap_page_prefix.remove(&page);
                count
            };
            total += rows;
            offsets.push(total);
        }
        self.wrap_page_offsets = offsets;
    }

    /// Префиксные суммы display-строк одной загруженной страницы.
    fn build_page_prefix(&self, page: usize, count: usize, columns: usize) -> Vec<usize> {
        let mut prefix = Vec::with_capacity(count + 1);
        prefix.push(0);
        let lines = self.pages.get(&page);
        let mut total = 0;
        for offset in 0..count {
            total += lines
                .and_then(|lines| lines.get(offset))
                .map(|line| wrap_row_count(line, columns))
                .unwrap_or(1);
            prefix.push(total);
        }
        prefix
    }

    /// Уточняет высоту одной страницы после подгрузки и сдвигает хвост
    /// offsets. Полный `rebuild_wrap` здесь не нужен: раскладка остальных
    /// страниц не меняется, а на большом файле он стоит O(всех страниц).
    fn refresh_wrap_page(&mut self, page: usize) {
        if !self.wrap || self.wrap_page_offsets.len() <= page + 1 {
            return;
        }
        let columns = self.wrap_columns.max(1);
        let page_start = page * PREVIEW_PAGE_LINES;
        let count = PREVIEW_PAGE_LINES.min(self.known_lines.saturating_sub(page_start));
        let rows = if self.pages.contains_key(&page) {
            let prefix = self.build_page_prefix(page, count, columns);
            let sum = prefix.last().copied().unwrap_or(0);
            self.wrap_page_prefix.insert(page, Rc::new(prefix));
            sum
        } else {
            self.wrap_page_prefix.remove(&page);
            count
        };

        let previous = self.wrap_page_offsets[page + 1] - self.wrap_page_offsets[page];
        if previous == rows {
            return;
        }
        if rows > previous {
            let delta = rows - previous;
            for offset in &mut self.wrap_page_offsets[page + 1..] {
                *offset += delta;
            }
        } else {
            let delta = previous - rows;
            for offset in &mut self.wrap_page_offsets[page + 1..] {
                *offset -= delta;
            }
        }
    }

    fn page_count(&self) -> usize {
        self.known_lines.div_ceil(PREVIEW_PAGE_LINES)
    }

    fn display_count(&self) -> usize {
        if !self.wrap {
            return self.known_lines;
        }
        match &self.opened {
            Some(OpenedState::Buffered(_)) => {
                self.wrap_buffered_offsets.last().copied().unwrap_or(0)
            }
            Some(OpenedState::Paged(_)) => self.wrap_page_offsets.last().copied().unwrap_or(0),
            Some(OpenedState::Image(_)) | None => 0,
        }
    }

    fn line_to_display(&self, line: usize) -> usize {
        if !self.wrap {
            return line;
        }
        match &self.opened {
            Some(OpenedState::Buffered(_)) => {
                self.wrap_buffered_offsets.get(line).copied().unwrap_or(0)
            }
            Some(OpenedState::Paged(_)) => {
                let page = line / PREVIEW_PAGE_LINES;
                let page_start = page * PREVIEW_PAGE_LINES;
                let base = self.wrap_page_offsets.get(page).copied().unwrap_or(0);
                let offset = line.saturating_sub(page_start);
                let rows = self
                    .wrap_page_prefix
                    .get(&page)
                    .and_then(|prefix| prefix.get(offset).copied())
                    .unwrap_or(offset);
                base + rows
            }
            Some(OpenedState::Image(_)) | None => line,
        }
    }

    fn display_to_line(&self, display: usize) -> usize {
        self.display_row(display).map_or(0, |(line, _)| line)
    }

    /// Логическая строка и номер её display-строки для видимой строки списка.
    ///
    /// Внутри страницы используется бинарный поиск по префиксным суммам:
    /// линейный проход по 256 строкам на каждую видимую строку кадра
    /// не нужен.
    fn display_row(&self, display: usize) -> Option<(usize, usize)> {
        if !self.wrap {
            return Some((display, 0));
        }
        match &self.opened {
            Some(OpenedState::Buffered(_)) => {
                let offsets = &self.wrap_buffered_offsets;
                if offsets.len() < 2 {
                    return None;
                }
                let line = offsets
                    .partition_point(|offset| *offset <= display)
                    .saturating_sub(1);
                let chunk = display.saturating_sub(offsets.get(line).copied().unwrap_or(0));
                Some((line.min(self.known_lines.saturating_sub(1)), chunk))
            }
            Some(OpenedState::Paged(_)) => {
                let offsets = &self.wrap_page_offsets;
                if offsets.len() < 2 {
                    return None;
                }
                let page = offsets
                    .partition_point(|offset| *offset <= display)
                    .saturating_sub(1);
                let page_start = page * PREVIEW_PAGE_LINES;
                let count = PREVIEW_PAGE_LINES.min(self.known_lines.saturating_sub(page_start));
                let last = page_start + count.saturating_sub(1);
                let row = display.saturating_sub(offsets[page]);
                let Some(prefix) = self.wrap_page_prefix.get(&page) else {
                    return Some(((page_start + row).min(last), 0));
                };
                let offset = prefix
                    .partition_point(|total| *total <= row)
                    .saturating_sub(1)
                    .min(count.saturating_sub(1));
                let start = prefix.get(offset).copied().unwrap_or(0);
                Some((page_start + offset, row.saturating_sub(start)))
            }
            Some(OpenedState::Image(_)) | None => None,
        }
    }

    // --- Поиск ----------------------------------------------------------

    pub(crate) fn search_open(&self) -> bool {
        self.search_open
    }

    pub(crate) fn open_search(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.is_image() {
            return;
        }
        if !self.search_open {
            self.search_open = true;
            cx.notify();
        }
        if self.search_matches.is_empty() && !self.search_query.trim().is_empty() {
            self.start_search(cx);
        }
        let handle = self.search.read(cx).focus_handle(cx);
        handle.focus(window, cx);
    }

    pub(crate) fn close_search(&mut self, cx: &mut Context<Self>) {
        if !self.search_open {
            return;
        }
        self.search_open = false;
        self.search_generation = self.search_generation.wrapping_add(1);
        self.search_cancel.cancel();
        self.searching = false;
        cx.notify();
    }

    pub(crate) fn search_counter(&self) -> String {
        if self.searching {
            return "…".to_string();
        }
        if self.search_query.trim().is_empty() {
            return String::new();
        }
        let current = if self.search_matches.is_empty() {
            0
        } else {
            self.search_current + 1
        };
        // Храним не больше `MAX_SEARCH_MATCHES` переходов; если совпадений
        // больше, честнее показать предел, чем молча обрезать счётчик.
        if self.search_total > MAX_SEARCH_MATCHES {
            return rust_i18n::t!(
                "viewer.search_count_capped",
                current = current,
                total = MAX_SEARCH_MATCHES
            )
            .to_string();
        }
        rust_i18n::t!(
            "viewer.search_count",
            current = current,
            total = self.search_total
        )
        .to_string()
    }

    /// Планирует поиск с паузой: набор текста запускает один проход по файлу,
    /// а не по одному на каждый символ.
    fn schedule_search(&mut self, cx: &mut Context<Self>) {
        self.search_debounce = self.search_debounce.wrapping_add(1);
        let generation = self.search_debounce;
        self.reset_search_results();
        let pending = !self.search_query.trim().is_empty();
        self.searching = pending;
        cx.notify();
        if !pending {
            return;
        }

        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(SEARCH_DEBOUNCE).await;
            this.update(cx, |this, cx| {
                if this.search_debounce != generation || !this.search_open {
                    return;
                }
                this.start_search(cx);
            })
            .ok();
        })
        .detach();
    }

    /// Сбрасывает результаты и отменяет текущий проход поиска.
    fn reset_search_results(&mut self) {
        self.search_generation = self.search_generation.wrapping_add(1);
        self.search_cancel.cancel();
        self.search_cancel = CancelToken::new();
        self.search_matches.clear();
        self.search_total = 0;
        self.search_current = 0;
        self.search_covered = self.known_lines;
    }

    fn start_search(&mut self, cx: &mut Context<Self>) {
        let query = self.search_query.trim().to_string();
        // Немедленный запуск отменяет все отложенные: иначе после reload
        // или Enter поиск по тому же запросу шёл бы дважды.
        self.search_debounce = self.search_debounce.wrapping_add(1);
        self.reset_search_results();
        let generation = self.search_generation;

        if query.is_empty() {
            self.searching = false;
            cx.notify();
            return;
        }

        let Some(opened) = self.opened.as_ref() else {
            self.searching = false;
            cx.notify();
            return;
        };

        let cancel = self.search_cancel.clone();
        let task_cancel = cancel.clone();
        let task = match opened {
            OpenedState::Buffered(lines) => {
                let lines = lines.clone();
                cx.background_spawn(async move {
                    Ok::<_, FsError>(find_matches(&lines, &query, &task_cancel))
                })
            }
            OpenedState::Paged(file) => {
                let file = file.clone();
                let known = self.known_lines;
                cx.background_spawn(async move {
                    find_matches_paged(&file, known, &query, &task_cancel)
                })
            }
            OpenedState::Image(_) => {
                self.searching = false;
                cx.notify();
                return;
            }
        };
        self.searching = true;
        cx.notify();

        cx.spawn(async move |this, cx| {
            let result = task.await;
            this.update(cx, |this, cx| {
                if this.search_generation != generation || cancel.is_cancelled() {
                    return;
                }
                this.searching = false;
                match result {
                    Ok((matches, total)) => {
                        this.search_matches = matches;
                        this.search_total = total;
                        this.search_current = 0;
                        if let Some(line) = this.search_matches.first().copied() {
                            this.scroll_to_line(line, cx);
                        }
                        if !this.indexing && this.search_covered < this.known_lines {
                            this.start_search(cx);
                        }
                    }
                    Err(FsError::Changed(_)) => this.reload_from_disk(cx),
                    Err(error) => {
                        this.notice = Some(error_message(&error));
                    }
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    fn search_step(&mut self, direction: isize, cx: &mut Context<Self>) {
        if self.search_matches.is_empty() {
            return;
        }
        let len = self.search_matches.len();
        self.search_current =
            (self.search_current as isize + direction).rem_euclid(len as isize) as usize;
        let line = self.search_matches[self.search_current];
        self.scroll_to_line(line, cx);
    }

    pub(crate) fn scroll_horizontal(&mut self, direction: f32, cx: &mut Context<Self>) {
        if self.wrap || self.md_lines.is_some() || self.is_image() {
            return;
        }
        let step = theme::viewer_h_step(cx.theme(), self.zoom_percent()) * direction;
        self.h_offset = (self.h_offset + step).clamp(0.0, theme::VIEWER_H_LIMIT);
        cx.notify();
    }

    /// Переходит к следующей или предыдущей ошибке/предупреждению.
    ///
    /// Для буферизованного файла просмотр идёт в памяти, для большого —
    /// в фоне по страницам `PagedFile`, чтобы не морозить кадр.
    pub(crate) fn jump_problem(&mut self, forward: bool, cx: &mut Context<Self>) {
        self.notice = None;
        self.jump_cancel.cancel();
        self.jump_cancel = CancelToken::new();

        let current = self.visible_top;
        if let Some(OpenedState::Buffered(lines)) = &self.opened {
            let found = search_buffered(lines, current, forward);
            if let Some(index) = found {
                self.scroll_to_line(index, cx);
            } else {
                self.no_problems(cx);
            }
            return;
        }

        let Some(OpenedState::Paged(file)) = &self.opened else {
            return;
        };
        let known = self.known_lines;
        if known == 0 {
            return;
        }
        let file = file.clone();
        let cancel = self.jump_cancel.clone();
        let task_cancel = cancel.clone();
        let generation = self.load_generation;
        let task = cx.background_spawn(async move {
            search_paged(&file, known, current, forward, &task_cancel)
        });

        cx.spawn(async move |this, cx| {
            let result = task.await;
            this.update(cx, |this, cx| {
                if this.load_generation != generation || cancel.is_cancelled() {
                    return;
                }
                match result {
                    Ok(Some(index)) => this.scroll_to_line(index, cx),
                    Ok(None) => this.no_problems(cx),
                    Err(FsError::Changed(_)) => this.reload_from_disk(cx),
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

    fn no_problems(&mut self, cx: &mut Context<Self>) {
        self.notice = Some(rust_i18n::t!("viewer.no_problems").to_string());
        cx.notify();
    }

    fn scroll_to_line(&mut self, index: usize, cx: &mut Context<Self>) {
        self.notice = None;
        let display = self.line_to_display(index);
        self.scroll.scroll_to_item(display, ScrollStrategy::Center);
        self.visible_top = index;
        self.ensure_window(
            index.saturating_sub(PREFETCH_BACK),
            index.saturating_add(PREFETCH_AHEAD),
            cx,
        );
        cx.notify();
    }

    fn load(&mut self, cx: &mut Context<Self>) {
        let boundary = self.boundary.clone();
        let path = self.path.clone();
        let generation = self.load_generation;
        let task = cx.background_spawn(async move {
            let opened = fm_fs::open_preview(&boundary, &path, fm_fs::PREVIEW_LIMIT)?;
            // Разбор Markdown идёт в фоне: файл до 2 МиБ не должен
            // задерживать кадр при открытии и автообновлении.
            let markdown = if is_markdown_path(&opened.path) && !opened.binary {
                match &opened.content {
                    PreviewFile::Buffered(text) => Some(markdown::parse(&text.lines)),
                    _ => None,
                }
            } else {
                None
            };
            Ok::<_, FsError>((opened, markdown))
        });

        cx.spawn(async move |this, cx| {
            let result = task.await;
            this.update(cx, |this, cx| {
                if this.load_generation != generation {
                    return;
                }
                this.loading = false;
                match result {
                    Ok((opened, markdown)) => this.apply_opened(opened, markdown, cx),
                    Err(error) => {
                        this.error = Some(error);
                        cx.notify();
                    }
                }
                if this.reload_pending {
                    this.reload_pending = false;
                    this.reload_from_disk(cx);
                }
            })
            .ok();
        })
        .detach();
    }

    fn apply_opened(
        &mut self,
        opened: OpenedPreview,
        markdown: Option<Vec<MarkdownLine>>,
        cx: &mut Context<Self>,
    ) {
        self.size = opened.size;
        self.encoding = opened.encoding;
        self.binary = opened.binary;
        self.error = None;
        self.md_lines = markdown.map(Rc::new);

        match opened.content {
            PreviewFile::Image => {
                self.opened = Some(OpenedState::Image(opened.path));
                self.indexing = false;
                self.known_lines = 0;
                self.has_ansi = false;
            }
            PreviewFile::Buffered(text) => {
                self.known_lines = text.lines.len();
                self.has_ansi = text.lines.iter().any(|line| highlight::has_ansi(line));
                if !self.ansi_touched {
                    self.ansi = self.has_ansi;
                }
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

        self.visible_top = self.visible_top.min(self.known_lines.saturating_sub(1));
        if self.wrap {
            self.rebuild_wrap();
        }
        if self.search_open && !self.search_query.trim().is_empty() {
            self.start_search(cx);
        }
        self.ensure_window(
            self.visible_top.saturating_sub(PREFETCH_BACK),
            self.visible_top.saturating_add(PREFETCH_AHEAD),
            cx,
        );
        cx.notify();
    }

    /// Следит за файлом и перечитывает его после сохранения из F4 или
    /// внешнего редактора. Флаг снимается раз в 250 мс, чтобы серия событий
    /// от одной записи давала одно обновление.
    fn start_reload_watch(&mut self, cx: &mut Context<Self>) {
        let path = self.path.clone();
        let task = cx.background_spawn(async move { fm_fs::watcher::FileWatcher::new(path) });

        cx.spawn(async move |this, cx| {
            let Ok(watcher) = task.await else {
                return;
            };
            loop {
                cx.background_executor()
                    .timer(Duration::from_millis(250))
                    .await;
                let alive = this.update(cx, |this, cx| {
                    if watcher.take_dirty() {
                        this.on_file_changed(cx);
                    }
                });
                if alive.is_err() {
                    break;
                }
            }
        })
        .detach();
    }

    /// Реакция на изменение файла: большой файл дописывается на месте,
    /// подмена или сокращение перечитываются целиком.
    fn on_file_changed(&mut self, cx: &mut Context<Self>) {
        if self.loading {
            self.reload_pending = true;
            return;
        }
        if self.is_image() {
            return;
        }
        let Some(OpenedState::Paged(file)) = &self.opened else {
            self.reload_from_disk(cx);
            return;
        };
        let file = file.clone();
        let generation = self.load_generation;
        let task = cx.background_spawn(async move { file.refresh() });

        cx.spawn(async move |this, cx| {
            let result = task.await;
            this.update(cx, |this, cx| {
                if this.load_generation != generation {
                    return;
                }
                match result {
                    Ok(IndexUpdate::Unchanged) => {}
                    Ok(IndexUpdate::Appended) => this.apply_index_append(cx),
                    Ok(IndexUpdate::Reset) | Err(_) => this.reload_from_disk(cx),
                }
            })
            .ok();
        })
        .detach();
    }

    /// Дописывание в конец не переиндексирует префикс: готовые страницы
    /// остаются, сбрасывается только последняя (она могла вырасти).
    fn apply_index_append(&mut self, cx: &mut Context<Self>) {
        let Some(OpenedState::Paged(file)) = &self.opened else {
            return;
        };
        let new_known = file.partial_line_count();
        if new_known < self.known_lines {
            self.reload_from_disk(cx);
            return;
        }
        let old_known = self.known_lines;
        self.size = file.size();
        self.known_lines = new_known;
        self.indexing = !file.is_indexed();
        self.page_epoch = self.page_epoch.wrapping_add(1);

        let keep = old_known.div_ceil(PREVIEW_PAGE_LINES).saturating_sub(1);
        self.pages.retain(|page, _| *page < keep);
        self.partial_pages.retain(|page| *page < keep);
        self.loading_pages.retain(|page| *page < keep);
        self.wrap_page_prefix.retain(|page, _| *page < keep);
        self.page_order.retain(|page| *page < keep);

        if self.wrap {
            self.rebuild_wrap();
        }
        if self.search_open && !self.search_query.trim().is_empty() {
            // Не отменяем текущий проход на каждую новую строку лога:
            // результаты помечаются устаревшими, а скан перезапускает дебаунс.
            self.schedule_search(cx);
        }
        let top = self.visible_top;
        self.ensure_window(
            top.saturating_sub(PREFETCH_BACK),
            top.saturating_add(PREFETCH_AHEAD),
            cx,
        );
        cx.notify();
    }

    /// Переключает превью на другой файл, переиспользуя вьюху.
    ///
    /// Нужен Quick View: панель уже держит `Entity<PreviewView>`, а курсор
    /// двигается чаще, чем меняется путь, поэтому новую вьюху на каждый
    /// файл создавать нельзя.
    pub(crate) fn retarget(&mut self, path: PathBuf, cx: &mut Context<Self>) {
        if self.path == path {
            return;
        }
        self.path = path;
        self.diff = is_diff_path(&self.path);
        self.load_generation = self.load_generation.wrapping_add(1);
        self.page_epoch = self.page_epoch.wrapping_add(1);
        self.cancel.cancel();
        self.cancel = CancelToken::new();
        self.jump_cancel.cancel();
        self.jump_cancel = CancelToken::new();
        self.search_debounce = self.search_debounce.wrapping_add(1);
        self.reset_search_results();
        self.searching = false;
        self.loading = true;
        self.error = None;
        self.size = 0;
        self.encoding = None;
        self.binary = false;
        self.indexing = false;
        self.known_lines = 0;
        self.visible_top = 0;
        self.has_ansi = false;
        self.ansi = false;
        self.ansi_touched = false;
        self.notice = None;
        self.opened = None;
        self.md_lines = None;
        self.reload_pending = false;
        self.wrap_pending_columns = None;
        self.wrap_seen_columns = None;
        self.wrap_page_offsets.clear();
        self.wrap_page_prefix.clear();
        self.wrap_buffered_rows.clear();
        self.wrap_buffered_offsets.clear();
        self.pages.clear();
        self.partial_pages.clear();
        self.loading_pages.clear();
        self.page_order.clear();
        self.h_offset = 0.0;
        self.scroll = UniformListScrollHandle::new();
        self.load(cx);
        cx.notify();
    }

    /// Перечитывает файл, сохраняя позицию прокрутки. Изображения не
    /// перезагружаются: GPUI кэширует их по пути, а смысла в перечитывании нет.
    fn reload_from_disk(&mut self, cx: &mut Context<Self>) {
        if self.loading {
            self.reload_pending = true;
            return;
        }
        if self.is_image() {
            return;
        }

        self.load_generation = self.load_generation.wrapping_add(1);
        self.page_epoch = self.page_epoch.wrapping_add(1);
        self.cancel.cancel();
        self.cancel = CancelToken::new();
        self.jump_cancel.cancel();
        self.jump_cancel = CancelToken::new();
        self.search_debounce = self.search_debounce.wrapping_add(1);
        self.reset_search_results();
        self.searching = false;
        self.loading = true;
        self.error = None;
        self.indexing = false;
        self.known_lines = 0;
        self.has_ansi = false;
        self.notice = None;
        self.opened = None;
        self.md_lines = None;
        self.wrap_pending_columns = None;
        self.wrap_seen_columns = None;
        self.wrap_page_offsets.clear();
        self.wrap_page_prefix.clear();
        self.wrap_buffered_rows.clear();
        self.wrap_buffered_offsets.clear();
        self.pages.clear();
        self.partial_pages.clear();
        self.loading_pages.clear();
        self.page_order.clear();
        self.load(cx);
    }

    fn start_index(&mut self, file: PagedFile, cx: &mut Context<Self>) {
        let cancel = self.cancel.clone();
        let generation = self.load_generation;
        let task_file = file.clone();
        let task = cx.background_spawn(async move { task_file.build_index(&cancel, |_| {}) });

        cx.spawn(async move |this, cx| {
            let result = task.await;
            this.update(cx, |this, cx| {
                if this.load_generation != generation {
                    return;
                }
                this.indexing = false;
                if let Err(error) = result
                    && !matches!(error, FsError::Canceled)
                {
                    this.error = Some(error);
                }
                if let Some(OpenedState::Paged(file)) = &this.opened {
                    this.known_lines = file.partial_line_count();
                }
                if this.wrap {
                    this.refresh_wrap_offsets();
                }
                let complete = matches!(
                    &this.opened,
                    Some(OpenedState::Paged(file)) if file.is_indexed()
                );
                cx.notify();
                // Файл вырос во время индексации: догоняем хвост без
                // перечитывания уже проиндексированного префикса.
                if !complete {
                    this.on_file_changed(cx);
                }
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
                    if this.load_generation != generation {
                        return false;
                    }
                    if this.known_lines != partial {
                        this.known_lines = partial;
                        if this.wrap {
                            this.refresh_wrap_offsets();
                        }
                        cx.notify();
                    }
                    if complete {
                        this.indexing = false;
                        if this.search_open
                            && !this.search_query.trim().is_empty()
                            && this.search_covered < this.known_lines
                            && !this.searching
                        {
                            this.start_search(cx);
                        }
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

        // Первую страницу не ждём полной индексации: файл из одной гигантской
        // строки (минифицированный JSON, однострочный дамп) иначе держал бы
        // «Индексация…» до конца чтения. Читаем то, что уже проиндексировано,
        // и перечитываем страницу, когда индекс до неё дошёл.
        let count = PREVIEW_PAGE_LINES.min(self.known_lines - page_start);
        if count == 0 {
            return;
        }
        let partial = self.indexing && page_start + count == self.known_lines;
        let file = file.clone();
        let generation = self.load_generation;
        let epoch = self.page_epoch;
        self.loading_pages.insert(page);
        let task = cx.background_spawn(async move { file.read_lines(page_start, count) });

        cx.spawn(async move |this, cx| {
            let result = task.await;
            this.update(cx, |this, cx| {
                // Снимаем флаг всегда: иначе устаревшая загрузка, отменённая
                // дописыванием, навсегда оставит страницу «загружающейся».
                this.loading_pages.remove(&page);
                if this.load_generation != generation || this.page_epoch != epoch {
                    return;
                }
                match result {
                    Ok(lines) => {
                        this.insert_page(page, Rc::new(lines), partial);
                        cx.notify();
                    }
                    Err(FsError::Changed(_)) => this.reload_from_disk(cx),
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
        if !self.has_ansi && lines.iter().any(|line| highlight::has_ansi(line)) {
            self.has_ansi = true;
            if !self.ansi_touched {
                self.ansi = true;
            }
        }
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
                // Префиксы держим только для страниц в кэше, иначе на
                // гигабайтном файле они копились бы за всю прокрутку.
                self.wrap_page_prefix.remove(&oldest);
            }
        }
        self.refresh_wrap_page(page);
    }

    fn on_scroll(&mut self, event: &ScrollEvent, window: &mut Window, cx: &mut Context<Self>) {
        if event.modifiers.secondary(cx) {
            cx.stop_propagation();
            let lines = match event.delta {
                ScrollDelta::Lines(point) => point.y,
                ScrollDelta::Pixels(point) => f32::from(point.y) / 40.0,
            };
            self.zoom_accum += lines;
            let mut steps = 0;
            while self.zoom_accum >= 1.0 {
                steps += 1;
                self.zoom_accum -= 1.0;
            }
            while self.zoom_accum <= -1.0 {
                steps -= 1;
                self.zoom_accum += 1.0;
            }
            if steps != 0 {
                self.zoom_by(steps, cx);
            }
            return;
        }

        if !self.wrap && self.md_lines.is_none() && !self.is_image() {
            let (dx, dy) = match event.delta {
                ScrollDelta::Lines(point) => (point.x, point.y),
                ScrollDelta::Pixels(point) => (f32::from(point.x), f32::from(point.y)),
            };
            let dx = if dx == 0.0 && event.modifiers.shift {
                dy
            } else {
                dx
            };
            if dx != 0.0 {
                cx.stop_propagation();
                let amount = match event.delta {
                    ScrollDelta::Lines(_) => {
                        dx * theme::viewer_h_step(cx.theme(), self.zoom_percent())
                    }
                    ScrollDelta::Pixels(_) => dx,
                };
                self.h_offset = (self.h_offset + amount).clamp(0.0, theme::VIEWER_H_LIMIT);
                cx.notify();
                return;
            }
        }

        self.zoom_accum = 0.0;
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
        let display = self.scroll.0.borrow().base_handle.logical_scroll_top().0;
        self.display_to_line(display)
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

    fn render_line(&self, display: usize, cx: &App) -> AnyElement {
        let theme = cx.theme();
        let Some((index, chunk)) = self.display_row(display) else {
            return placeholder_line(theme, self.zoom_percent());
        };
        if let Some(markdown) = &self.md_lines
            && let Some(line) = markdown.get(index)
        {
            return render_markdown_line(line, theme, self.zoom_percent());
        }

        let Some(raw) = self.line_text(index) else {
            return placeholder_line(theme, self.zoom_percent());
        };
        // Управляющие последовательности ищутся один раз на строку: раньше
        // `has_ansi` сканировала строку повторно для каждого фрагмента.
        let has_ansi = highlight::has_ansi(raw);
        let text: Cow<'_, str> = if self.ansi || !has_ansi {
            Cow::Borrowed(raw)
        } else {
            Cow::Owned(highlight::strip_ansi(raw))
        };
        let class = highlight::classify(&text, self.diff);
        let (color, weight) = line_style(class, theme);
        let columns = self.wrap_columns.max(1);

        let spans = if self.ansi && has_ansi {
            if self.wrap {
                chunk_spans(raw, columns, chunk)
            } else {
                highlight::parse_ansi(raw)
            }
        } else if self.wrap {
            vec![AnsiSpan {
                text: chunk_text(&text, columns, chunk),
                style: AnsiStyle::default(),
            }]
        } else {
            vec![AnsiSpan {
                text: text.into_owned(),
                style: AnsiStyle::default(),
            }]
        };

        let mut text_row = h_flex().flex_none().gap_0();
        for span in spans {
            let span_color = span
                .style
                .color
                .map(|ansi| ansi_color(ansi, theme))
                .unwrap_or(color);
            let span_weight = if span.style.bold {
                FontWeight::SEMIBOLD
            } else {
                weight
            };
            let mut part = div()
                .flex_none()
                .text_color(span_color)
                .font_weight(span_weight);
            if span.style.underline {
                part = part.underline();
            }
            text_row = text_row.child(part.child(SharedString::from(span.text)));
        }

        if !self.wrap && self.h_offset > 0.0 {
            text_row = text_row
                .absolute()
                .top_0()
                .left(theme::viewer_h_offset(self.h_offset));
        }
        let content = div()
            .relative()
            .flex_1()
            .min_w_0()
            .overflow_hidden()
            .child(text_row);

        let line_number = if chunk == 0 {
            format!("{}", index + 1)
        } else {
            String::new()
        };
        let current_match = self
            .search_matches
            .get(self.search_current)
            .copied()
            .is_some_and(|line| line == index);
        let palette = theme::palette(cx);
        let mut row = h_flex()
            .h(theme::viewer_row_height(self.zoom_percent()))
            .w_full()
            .px_2()
            .gap_2()
            .text_body()
            .child(
                h_flex()
                    .w(theme::viewer_line_number_width(self.zoom_percent()))
                    .flex_none()
                    .justify_end()
                    .text_color(theme.muted_foreground)
                    .child(SharedString::from(line_number)),
            )
            .child(content);
        if current_match {
            row = row.bg(theme::selection_background(&palette));
        }
        theme::viewer_zoom(row, theme::viewer_base_size(theme), self.zoom_percent())
            .into_any_element()
    }

    fn render_lines(&self, count: usize, entity: Entity<Self>) -> AnyElement {
        // Шаг зума входит в id: при смене размера текста список должен
        // перемерить высоту строки, а не тянуть её из прошлого кадра.
        let id = SharedString::from(format!(
            "preview-lines-{}-{}",
            self.instance,
            self.zoom_percent()
        ));
        uniform_list(id, count, move |range, _, cx| {
            let view = entity.read(cx);
            range
                .map(|display| view.render_line(display, cx))
                .collect::<Vec<AnyElement>>()
        })
        .track_scroll(&self.scroll)
        .flex_1()
        .min_h_0()
        .w_full()
        .into_any_element()
    }

    fn render_search_bar(&self, cx: &mut Context<Self>) -> AnyElement {
        let theme = cx.theme();
        let counter = self.search_counter();
        h_flex()
            .h(theme::bar_height())
            .px_2()
            .gap_2()
            .text_body()
            .bg(theme.muted)
            .border_b_1()
            .border_color(theme.border)
            .child(Input::new(&self.search).small().cleanable(true).flex_1())
            .child(
                div()
                    .flex_none()
                    .min_w(theme::search_count_width())
                    .text_color(theme.muted_foreground)
                    .child(SharedString::from(counter)),
            )
            .child(
                Button::new("viewer-search-prev")
                    .small()
                    .ghost()
                    .w(theme::button_width())
                    .label("↑")
                    .on_click(cx.listener(|this, _, _, cx| this.search_step(-1, cx))),
            )
            .child(
                Button::new("viewer-search-next")
                    .small()
                    .ghost()
                    .w(theme::button_width())
                    .label("↓")
                    .on_click(cx.listener(|this, _, _, cx| this.search_step(1, cx))),
            )
            .child(
                Button::new("viewer-search-close")
                    .small()
                    .ghost()
                    .w(theme::button_width())
                    .label("×")
                    .on_click(cx.listener(|this, _, _, cx| this.close_search(cx))),
            )
            .into_any_element()
    }
}

impl Drop for PreviewView {
    fn drop(&mut self) {
        self.cancel.cancel();
        self.jump_cancel.cancel();
        self.search_cancel.cancel();
    }
}

impl Render for PreviewView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.viewport = window.bounds().size.width;
        self.request_wrap_columns(self.viewport, cx.theme());
        let theme = cx.theme();
        let background = theme.background;
        let foreground = theme.foreground;
        let muted_foreground = theme.muted_foreground;
        let danger = theme.danger;
        let error = self.error.as_ref().map(error_message);
        let instance = self.instance;
        let entity = cx.entity();
        let display_count = self.display_count();
        let search_bar = if self.search_open {
            Some(self.render_search_bar(cx))
        } else {
            None
        };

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
                Some(OpenedState::Buffered(_)) => self.render_lines(display_count, entity),
                Some(OpenedState::Paged(_)) if display_count == 0 => {
                    let message = if self.indexing {
                        rust_i18n::t!("viewer.indexing").to_string()
                    } else {
                        rust_i18n::t!("viewer.empty").to_string()
                    };
                    empty_message(message, muted_foreground)
                }
                Some(OpenedState::Paged(_)) if self.indexing && self.pages.is_empty() => {
                    empty_message(
                        rust_i18n::t!("viewer.indexing").to_string(),
                        muted_foreground,
                    )
                }
                Some(OpenedState::Paged(_)) => self.render_lines(display_count, entity),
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
            .children(search_bar)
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

fn is_markdown_path(path: &Path) -> bool {
    path.extension()
        .and_then(|extension| extension.to_str())
        .is_some_and(|extension| {
            extension.eq_ignore_ascii_case("md") || extension.eq_ignore_ascii_case("markdown")
        })
}

fn is_diff_path(path: &Path) -> bool {
    path.extension()
        .and_then(|extension| extension.to_str())
        .is_some_and(|extension| {
            extension.eq_ignore_ascii_case("diff") || extension.eq_ignore_ascii_case("patch")
        })
}

/// Сколько display-строк занимает логическая строка при переносе.
fn wrap_row_count(text: &str, columns: usize) -> usize {
    let columns = columns.max(1);
    let count = if highlight::has_ansi(text) {
        highlight::strip_ansi(text).chars().count()
    } else {
        text.chars().count()
    };
    if count == 0 {
        1
    } else {
        count.div_ceil(columns)
    }
}

fn chunk_text(text: &str, columns: usize, chunk: usize) -> String {
    let start = chunk.saturating_mul(columns);
    text.chars().skip(start).take(columns).collect()
}

/// Вырезает один display-сегмент ANSI-строки, сохраняя стили фрагментов.
fn chunk_spans(text: &str, columns: usize, chunk: usize) -> Vec<AnsiSpan> {
    let start = chunk.saturating_mul(columns);
    let end = start.saturating_add(columns);
    let mut spans = Vec::new();
    let mut index = 0;

    'outer: for span in highlight::parse_ansi(text) {
        let mut part = String::new();
        for character in span.text.chars() {
            if index >= end {
                push_span(&mut spans, std::mem::take(&mut part), span.style);
                break 'outer;
            }
            if index >= start {
                part.push(character);
            }
            index += 1;
        }
        push_span(&mut spans, part, span.style);
    }
    spans
}

fn push_span(spans: &mut Vec<AnsiSpan>, text: String, style: AnsiStyle) {
    if text.is_empty() {
        return;
    }
    if let Some(last) = spans.last_mut()
        && last.style == style
    {
        last.text.push_str(&text);
        return;
    }
    spans.push(AnsiSpan { text, style });
}

fn placeholder_line(theme: &Theme, percent: u16) -> AnyElement {
    let row = h_flex()
        .h(theme::viewer_row_height(percent))
        .w_full()
        .px_2()
        .gap_2()
        .text_body()
        .child(
            h_flex()
                .w(theme::viewer_line_number_width(percent))
                .flex_none()
                .justify_end(),
        )
        .child(
            div()
                .flex_1()
                .min_w_0()
                .truncate()
                .text_color(theme.muted_foreground)
                .child("…"),
        );
    theme::viewer_zoom(row, theme::viewer_base_size(theme), percent).into_any_element()
}

/// Регистронезависимый поиск подстроки без аллокации на каждую строку.
///
/// Для ASCII-запроса достаточно побайтового сравнения: многобайтовые символы
/// UTF-8 не содержат байтов < 0x80, поэтому ложных совпадений не бывает.
/// `to_lowercase` нужен только для не-ASCII запроса.
fn contains_ignore_case(haystack: &str, needle: &str) -> bool {
    if needle.is_empty() {
        return true;
    }
    if needle.is_ascii() {
        let haystack = haystack.as_bytes();
        let needle = needle.as_bytes();
        haystack.len() >= needle.len()
            && haystack
                .windows(needle.len())
                .any(|window| window.eq_ignore_ascii_case(needle))
    } else {
        haystack.to_lowercase().contains(needle)
    }
}

fn matches_line(line: &str, needle: &str) -> bool {
    if highlight::has_ansi(line) {
        contains_ignore_case(&highlight::strip_ansi(line), needle)
    } else {
        contains_ignore_case(line, needle)
    }
}

fn find_matches(lines: &[String], query: &str, cancel: &CancelToken) -> (Vec<usize>, usize) {
    let needle = query.to_lowercase();
    let mut matches = Vec::new();
    let mut total = 0;
    for (index, line) in lines.iter().enumerate() {
        if cancel.is_cancelled() {
            break;
        }
        if matches_line(line, &needle) {
            total += 1;
            if matches.len() < MAX_SEARCH_MATCHES {
                matches.push(index);
            }
        }
    }
    (matches, total)
}

fn find_matches_paged(
    file: &PagedFile,
    known: usize,
    query: &str,
    cancel: &CancelToken,
) -> Result<(Vec<usize>, usize), FsError> {
    let needle = query.to_lowercase();
    let mut matches = Vec::new();
    let mut total = 0;
    let pages = known.div_ceil(PREVIEW_PAGE_LINES);
    for page in 0..pages {
        if cancel.is_cancelled() {
            break;
        }
        let start = page * PREVIEW_PAGE_LINES;
        let count = PREVIEW_PAGE_LINES.min(known - start);
        let lines = file.read_lines(start, count)?;
        for (offset, line) in lines.iter().enumerate() {
            if cancel.is_cancelled() {
                return Ok((matches, total));
            }
            if matches_line(line, &needle) {
                total += 1;
                if matches.len() < MAX_SEARCH_MATCHES {
                    matches.push(start + offset);
                }
            }
        }
    }
    Ok((matches, total))
}

fn line_style(class: LineClass, theme: &Theme) -> (Hsla, FontWeight) {
    match class {
        LineClass::Plain => (theme.foreground, FontWeight::NORMAL),
        LineClass::Log(LogLevel::Error) => (theme.danger, FontWeight::SEMIBOLD),
        LineClass::Log(LogLevel::Warn) => (theme.warning, FontWeight::SEMIBOLD),
        LineClass::Log(LogLevel::Info) => (theme.info, FontWeight::MEDIUM),
        LineClass::Log(LogLevel::Debug | LogLevel::Trace) => {
            (theme.muted_foreground, FontWeight::NORMAL)
        }
        LineClass::Diff(DiffKind::Add) => (theme.success, FontWeight::NORMAL),
        LineClass::Diff(DiffKind::Remove) => (theme.danger, FontWeight::NORMAL),
        LineClass::Diff(DiffKind::Hunk) => (theme.primary, FontWeight::MEDIUM),
        LineClass::Diff(DiffKind::Meta) => (theme.muted_foreground, FontWeight::NORMAL),
    }
}

fn ansi_color(color: AnsiColor, theme: &Theme) -> Hsla {
    match color {
        AnsiColor::Black | AnsiColor::BrightBlack => theme.muted_foreground,
        AnsiColor::Red | AnsiColor::BrightRed => theme.danger,
        AnsiColor::Green | AnsiColor::BrightGreen => theme.success,
        AnsiColor::Yellow | AnsiColor::BrightYellow => theme.warning,
        AnsiColor::Blue | AnsiColor::BrightBlue => theme.info,
        AnsiColor::Magenta | AnsiColor::BrightMagenta => theme.primary,
        AnsiColor::Cyan | AnsiColor::BrightCyan => theme.info,
        AnsiColor::White | AnsiColor::BrightWhite => theme.foreground,
    }
}

fn is_problem(line: &str) -> bool {
    highlight::log_level(line).is_some_and(LogLevel::is_problem)
}

fn search_buffered(lines: &[String], current: usize, forward: bool) -> Option<usize> {
    let total = lines.len();
    if total <= 1 {
        return None;
    }
    let start = current.min(total - 1);
    for step in 1..total {
        let index = if forward {
            (start + step) % total
        } else {
            (start + total - step) % total
        };
        if is_problem(&lines[index]) {
            return Some(index);
        }
    }
    None
}

fn search_paged(
    file: &PagedFile,
    known: usize,
    current: usize,
    forward: bool,
    cancel: &CancelToken,
) -> Result<Option<usize>, FsError> {
    if known <= 1 {
        return Ok(None);
    }
    let start = current.min(known - 1);
    let mut cache_page = usize::MAX;
    let mut cache: Vec<String> = Vec::new();

    for step in 1..known {
        if cancel.is_cancelled() {
            return Ok(None);
        }
        let index = if forward {
            (start + step) % known
        } else {
            (start + known - step) % known
        };
        let page = index / PREVIEW_PAGE_LINES;
        if page != cache_page {
            let page_start = page * PREVIEW_PAGE_LINES;
            let count = PREVIEW_PAGE_LINES.min(known - page_start);
            cache = file.read_lines(page_start, count)?;
            cache_page = page;
        }
        let offset = index - page * PREVIEW_PAGE_LINES;
        if cache.get(offset).is_some_and(|line| is_problem(line)) {
            return Ok(Some(index));
        }
    }
    Ok(None)
}

/// Рисует разобранную строку Markdown. Иерархия — весом, цветом и префиксами,
/// без изменения размера текста: размер задаёт тема.
fn render_markdown_line(line: &MarkdownLine, theme: &Theme, percent: u16) -> AnyElement {
    let mut row = h_flex()
        .h(theme::viewer_row_height(percent))
        .w_full()
        .px_2()
        .gap_1()
        .text_body();

    if matches!(line.kind, MarkdownKind::Code) {
        row = row.bg(theme.muted);
    }
    if matches!(line.kind, MarkdownKind::Quote) {
        row = row.text_color(theme.muted_foreground);
    }
    if let MarkdownKind::Heading(level) = line.kind {
        row = row.font_weight(heading_weight(level));
    }

    let prefix = match &line.kind {
        MarkdownKind::Bullet => Some(format!("{}• ", "  ".repeat(line.indent as usize))),
        MarkdownKind::Ordered(marker) => {
            Some(format!("{}{marker} ", "  ".repeat(line.indent as usize)))
        }
        MarkdownKind::Quote => Some(format!("{}│ ", "  ".repeat(line.indent as usize))),
        _ => None,
    };

    let mut content = h_flex().flex_1().min_w_0().truncate().gap_1();
    if let Some(prefix) = prefix {
        content = content.child(
            div()
                .flex_none()
                .text_color(theme.muted_foreground)
                .child(SharedString::from(prefix)),
        );
    }

    match line.kind {
        MarkdownKind::Blank => {}
        MarkdownKind::Rule => {
            content = content.child(
                div()
                    .flex_none()
                    .text_color(theme.muted_foreground)
                    .child(SharedString::from("────────────────────────────────")),
            );
        }
        MarkdownKind::Code => {
            let text: String = line
                .spans
                .iter()
                .map(|span| match span {
                    MarkdownSpan::Text(text)
                    | MarkdownSpan::Strong(text)
                    | MarkdownSpan::Emphasis(text)
                    | MarkdownSpan::Code(text)
                    | MarkdownSpan::Link(text) => text.as_str(),
                })
                .collect();
            if !text.is_empty() {
                content = content.child(
                    div()
                        .flex_none()
                        .text_color(theme.foreground)
                        .child(SharedString::from(text)),
                );
            }
        }
        _ => {
            for span in &line.spans {
                content = content.child(markdown_span(span, theme));
            }
        }
    }

    theme::viewer_zoom(row.child(content), theme::viewer_base_size(theme), percent)
        .into_any_element()
}

fn markdown_span(span: &MarkdownSpan, theme: &Theme) -> AnyElement {
    let element = div().flex_none();
    match span {
        MarkdownSpan::Text(text) => element
            .child(SharedString::from(text.clone()))
            .into_any_element(),
        MarkdownSpan::Strong(text) => element
            .font_weight(FontWeight::SEMIBOLD)
            .child(SharedString::from(text.clone()))
            .into_any_element(),
        MarkdownSpan::Emphasis(text) => element
            .italic()
            .child(SharedString::from(text.clone()))
            .into_any_element(),
        MarkdownSpan::Code(text) => element
            .bg(theme.muted)
            .child(SharedString::from(text.clone()))
            .into_any_element(),
        MarkdownSpan::Link(text) => element
            .text_color(theme.primary)
            .underline()
            .child(SharedString::from(text.clone()))
            .into_any_element(),
    }
}

fn heading_weight(level: u8) -> FontWeight {
    match level {
        1 | 2 => FontWeight::BOLD,
        3 | 4 => FontWeight::SEMIBOLD,
        _ => FontWeight::MEDIUM,
    }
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
