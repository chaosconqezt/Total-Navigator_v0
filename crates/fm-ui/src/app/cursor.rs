//! Курсор, отметки, сортировка и сетка эскизов активной панели.

use std::collections::HashSet;
use std::path::PathBuf;
use std::rc::Rc;

use fm_core::entry::SortKey;
use fm_core::state::PaneSide;
use gpui_kit::{AppContext as _, Context, Window};

use super::TotalNavigator;
use crate::theme;

/// Предел числа файлов, для которых режим эскизов проверяет сигнатуры:
/// на огромных каталогах сетка показывает иконки.
const THUMBNAIL_SCAN_LIMIT: usize = 5_000;

impl TotalNavigator {
    pub(super) fn cursor_changed(&mut self, side: PaneSide, cx: &mut Context<Self>) {
        let row = self.cursor_row(side);
        self.scroll[side.index()].scroll_to_item(row, gpui_kit::ScrollStrategy::Nearest);
        self.sync_quick_view(cx);
        cx.notify();
    }

    /// Номер строки `uniform_list` для курсора: в сетке эскизов одна строка
    /// списка содержит несколько элементов.
    pub(super) fn cursor_row(&self, side: PaneSide) -> usize {
        let tab = self.state.pane(side).tab();
        if tab.view().is_thumbnails() {
            tab.cursor() / self.thumbnail_columns()
        } else {
            tab.cursor()
        }
    }

    /// На сколько элементов двигать курсор по вертикали.
    pub(super) fn grid_step(&self) -> isize {
        if self.is_thumbnails() {
            self.thumbnail_columns() as isize
        } else {
            1
        }
    }

    pub(super) fn is_thumbnails(&self) -> bool {
        self.state.active_pane().tab().view().is_thumbnails()
    }

    /// Ширина сетки эскизов в ячейках, посчитанная при последнем кадре.
    pub(crate) fn thumbnail_columns(&self) -> usize {
        self.thumbnail_columns.max(1)
    }

    /// Пути файлов текущей панели, у которых сигнатура изображения.
    pub(crate) fn thumbnail_images(&self, side: PaneSide) -> Rc<HashSet<PathBuf>> {
        self.thumbnail_images[side.index()].clone()
    }

    pub(super) fn move_cursor(&mut self, delta: isize, extend: bool, cx: &mut Context<Self>) {
        let side = self.state.active();
        self.state
            .pane_mut(side)
            .tab_mut()
            .move_cursor(delta, extend);
        self.cursor_changed(side, cx);
    }

    pub(super) fn page_size(&self, window: &Window) -> isize {
        let thumbnails = self.state.active_pane().tab().view().is_thumbnails();
        let row = if thumbnails {
            theme::thumbnail_row_height().0
        } else {
            theme::row_height().0
        };
        let rem = f32::from(window.rem_size());
        let viewport = f32::from(window.viewport_size().height);
        if row <= 0.0 || rem <= 0.0 || viewport <= 0.0 {
            return 10;
        }
        // Верхняя панель, заголовок панели и статусная строка не входят в список.
        let rows = (viewport / (row * rem) - 3.0).floor() as isize;
        rows.max(1)
    }

    /// Клик в любом месте панели делает её активной и забирает фокус.
    pub(crate) fn focus_pane(
        &mut self,
        side: PaneSide,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.state.active() != side {
            self.state.set_active(side);
            self.sync_quick_view(cx);
            cx.notify();
        }
        window.focus(&self.focus_handle, cx);
    }

    /// Клик по строке: курсор, Shift-диапазон, Ctrl-отметка.
    pub(crate) fn click_row(
        &mut self,
        side: PaneSide,
        index: usize,
        extend: bool,
        toggle: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.state.set_active(side);
        {
            let tab = self.state.pane_mut(side).tab_mut();
            if toggle {
                if !tab.toggle_mark_at(index) {
                    return;
                }
            } else if extend {
                tab.extend_cursor_to(index);
            } else {
                tab.set_cursor(index, false);
            }
        }
        window.focus(&self.focus_handle, cx);
        self.cursor_changed(side, cx);
    }

    pub(crate) fn double_click_row(
        &mut self,
        side: PaneSide,
        index: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.state.set_active(side);
        self.state.pane_mut(side).tab_mut().set_cursor(index, false);
        self.activate(window, cx);
    }

    pub(super) fn toggle_mark(&mut self, cx: &mut Context<Self>) {
        let side = self.state.active();
        let step = self.grid_step();
        let tab = self.state.pane_mut(side).tab_mut();
        let cursor = tab.cursor();
        if tab.toggle_mark_at(cursor) {
            tab.move_cursor(step, false);
        }
        self.cursor_changed(side, cx);
    }

    pub(super) fn mark_all(&mut self, cx: &mut Context<Self>) {
        self.state.active_pane_mut().tab_mut().mark_all();
        cx.notify();
    }

    pub(super) fn clear_marks(&mut self, cx: &mut Context<Self>) {
        self.state.active_pane_mut().tab_mut().clear_marks();
        cx.notify();
    }

    pub(super) fn invert_marks(&mut self, cx: &mut Context<Self>) {
        self.state.active_pane_mut().tab_mut().invert_marks();
        cx.notify();
    }

    pub(super) fn select_same_extension(&mut self, cx: &mut Context<Self>) {
        let count = self.state.active_pane_mut().tab_mut().mark_same_extension();
        let text = if count == 0 {
            rust_i18n::t!("notice.no_matches").to_string()
        } else {
            rust_i18n::t!("notice.selected", count = count).to_string()
        };
        self.set_notice(text, false, cx);
    }

    pub(super) fn apply_mask(&mut self, select: bool, mask: String, cx: &mut Context<Self>) {
        let count = if select {
            self.state.active_pane_mut().tab_mut().mark_by_mask(&mask)
        } else {
            self.state.active_pane_mut().tab_mut().unmark_by_mask(&mask)
        };
        let text = if count == 0 {
            rust_i18n::t!("notice.no_matches").to_string()
        } else if select {
            rust_i18n::t!("notice.selected", count = count).to_string()
        } else {
            rust_i18n::t!("notice.deselected", count = count).to_string()
        };
        self.set_notice(text, false, cx);
    }

    pub(super) fn sort_by(&mut self, key: SortKey, cx: &mut Context<Self>) {
        let side = self.state.active();
        self.sort_column(side, key, cx);
    }

    /// Клик по заголовку колонки: панель становится активной и сортирует список.
    pub(crate) fn click_column(
        &mut self,
        side: PaneSide,
        key: SortKey,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.state.set_active(side);
        window.focus(&self.focus_handle, cx);
        self.sort_column(side, key, cx);
    }

    fn sort_column(&mut self, side: PaneSide, key: SortKey, cx: &mut Context<Self>) {
        self.state.pane_mut(side).tab_mut().toggle_sort(key);
        self.cursor_changed(side, cx);
    }

    /// Переключает активную панель между списком и сеткой эскизов.
    pub(super) fn toggle_thumbnails(&mut self, cx: &mut Context<Self>) {
        let side = self.state.active();
        self.state.pane_mut(side).tab_mut().toggle_view();
        self.sync_thumbnails(side, cx);
        self.cursor_changed(side, cx);
    }

    /// Досчитывает набор изображений панели в фоне.
    ///
    /// Сетка эскизов показывает картинку только там, где сигнатура файла
    /// действительно изображение: расширению не доверяем. Уже проверенные
    /// пути кэшируются и повторно не открываются, а кэш живёт только для
    /// текущего содержимого панели.
    pub(super) fn sync_thumbnails(&mut self, side: PaneSide, cx: &mut Context<Self>) {
        let index = side.index();
        self.thumbnail_generation[index] = self.thumbnail_generation[index].wrapping_add(1);
        let generation = self.thumbnail_generation[index];
        if !self.state.pane(side).tab().view().is_thumbnails() {
            self.thumbnail_images[index] = Rc::new(HashSet::new());
            cx.notify();
            return;
        }
        let paths: Vec<PathBuf> = self
            .state
            .pane(side)
            .tab()
            .entries()
            .iter()
            .filter(|entry| !entry.is_dir() && !entry.is_parent())
            .map(|entry| entry.path().to_path_buf())
            .collect();
        let current: HashSet<PathBuf> = paths.iter().cloned().collect();
        // Кэш не должен расти вместе с историей каталогов.
        Rc::make_mut(&mut self.thumbnail_images[index]).retain(|path| current.contains(path));
        Rc::make_mut(&mut self.thumbnail_probed[index]).retain(|path| current.contains(path));

        if paths.is_empty() || paths.len() > THUMBNAIL_SCAN_LIMIT {
            cx.notify();
            return;
        }
        let probed = self.thumbnail_probed[index].clone();
        let pending: Vec<PathBuf> = paths
            .into_iter()
            .filter(|path| !probed.contains(path))
            .collect();
        if pending.is_empty() {
            cx.notify();
            return;
        }

        let task = cx.background_spawn(async move {
            let mut found = HashSet::new();
            for path in &pending {
                if fm_fs::probe_image(path) {
                    found.insert(path.clone());
                }
            }
            (pending, found)
        });
        cx.spawn(async move |this, cx| {
            let (scanned, found) = task.await;
            this.update(cx, |this, cx| {
                if this.thumbnail_generation[index] != generation {
                    return;
                }
                Rc::make_mut(&mut this.thumbnail_images[index]).extend(found);
                Rc::make_mut(&mut this.thumbnail_probed[index]).extend(scanned);
                cx.notify();
            })
            .ok();
        })
        .detach();
        cx.notify();
    }
}
