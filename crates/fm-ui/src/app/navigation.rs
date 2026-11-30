//! Переходы панели: история Back/Forward, подъём вверх, вкладки и Branch.

use std::path::{Path, PathBuf};

use fm_core::pane::{Activation, PaneSource};
use fm_core::state::PaneSide;
use gpui_kit::component::WindowExt as _;
use gpui_kit::{Context, Focusable as _, Window};

use super::TotalNavigator;
use crate::views::pane_view::error_message;

impl TotalNavigator {
    pub(super) fn switch_active(&mut self, cx: &mut Context<Self>) {
        self.state.toggle_active();
        let side = self.state.active();
        self.sync_quick_view(cx);
        self.refresh_watcher(cx);
        self.refresh_disk_free(side, cx);
        cx.notify();
    }

    /// Переход в каталог активной панели.
    pub(crate) fn navigate(&mut self, side: PaneSide, path: PathBuf, cx: &mut Context<Self>) {
        self.navigate_source(side, PaneSource::directory(path), cx);
    }

    /// Переход к произвольному источнику (каталог, Branch, поиск, корзина).
    pub(crate) fn navigate_source(
        &mut self,
        side: PaneSide,
        source: PaneSource,
        cx: &mut Context<Self>,
    ) {
        self.state.pane_mut(side).tab_mut().enter_source(source);
        self.reload(side, cx);
    }

    /// Клик по сегменту пути в заголовке панели.
    pub(crate) fn click_path(
        &mut self,
        side: PaneSide,
        path: PathBuf,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.state.set_active(side);
        window.focus(&self.focus_handle, cx);
        self.navigate(side, path, cx);
    }

    pub(super) fn go_up(&mut self, cx: &mut Context<Self>) {
        let side = self.state.active();
        if self.state.pane_mut(side).tab_mut().go_up().is_some() {
            self.reload(side, cx);
        }
    }

    pub(super) fn go_back(&mut self, cx: &mut Context<Self>) {
        let side = self.state.active();
        if self.state.pane_mut(side).tab_mut().go_back().is_some() {
            self.reload(side, cx);
        }
    }

    pub(super) fn go_forward(&mut self, cx: &mut Context<Self>) {
        let side = self.state.active();
        if self.state.pane_mut(side).tab_mut().go_forward().is_some() {
            self.reload(side, cx);
        }
    }

    pub(super) fn activate(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let side = self.state.active();
        let activation = self.state.pane(side).tab().activate_current();
        match activation {
            Some(Activation::Enter(source)) => self.navigate_source(side, source, cx),
            Some(Activation::Open(path)) => {
                if let Err(error) = fm_fs::platform::open_path(&path) {
                    window.push_notification(error_message(&error), cx);
                }
            }
            None => {}
        }
    }

    pub(super) fn toggle_branch_view(&mut self, cx: &mut Context<Self>) {
        let side = self.state.active();
        let source = self.state.pane(side).tab().source().clone();
        let target = match source {
            PaneSource::Branch { root } => PaneSource::Directory(root),
            PaneSource::Directory(path) => PaneSource::Branch { root: path },
            other => match other.base_path() {
                Some(path) => PaneSource::Branch {
                    root: path.to_path_buf(),
                },
                None => return,
            },
        };
        self.navigate_source(side, target, cx);
    }

    pub(super) fn new_tab(&mut self, cx: &mut Context<Self>) {
        let side = self.state.active();
        let tab = self.state.pane(side).tab();
        let path = tab
            .path()
            .map(Path::to_path_buf)
            .or_else(|| tab.source().base_path().map(Path::to_path_buf))
            .unwrap_or_else(|| tab.boundary().to_path_buf());
        let boundary = tab.boundary().to_path_buf();
        self.state.pane_mut(side).open_tab(path, boundary);
        self.reload(side, cx);
    }

    pub(super) fn close_active_tab(&mut self, cx: &mut Context<Self>) {
        let side = self.state.active();
        let active = self.state.pane(side).active_ix();
        self.close_tab_at(side, active, cx);
    }

    pub(super) fn next_tab(&mut self, cx: &mut Context<Self>) {
        let side = self.state.active();
        self.state.pane_mut(side).next_tab();
        self.reload(side, cx);
    }

    pub(super) fn previous_tab(&mut self, cx: &mut Context<Self>) {
        let side = self.state.active();
        self.state.pane_mut(side).previous_tab();
        self.reload(side, cx);
    }

    /// Закрывает вкладку по индексу; перечитывает панель, если сменился источник.
    pub(crate) fn close_tab_at(&mut self, side: PaneSide, index: usize, cx: &mut Context<Self>) {
        let pane = self.state.pane_mut(side);
        let source_before = pane.tab().source().clone();
        if !pane.close_tab(index) {
            return;
        }
        let source_after = pane.tab().source().clone();
        if source_after != source_before {
            self.reload(side, cx);
        } else {
            cx.notify();
        }
    }

    pub(crate) fn activate_tab(&mut self, side: PaneSide, index: usize, cx: &mut Context<Self>) {
        self.state.pane_mut(side).activate_tab(index);
        self.reload(side, cx);
    }

    pub(super) fn toggle_hidden(&mut self, cx: &mut Context<Self>) {
        let side = self.state.active();
        let show_hidden = !self.state.pane(side).tab().is_showing_hidden();
        self.state
            .pane_mut(side)
            .tab_mut()
            .set_show_hidden(show_hidden);
        self.cursor_changed(side, cx);
    }

    pub(super) fn focus_filter(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let side = self.state.active();
        let query = self.state.pane(side).tab().filter().query().to_string();
        self.filter_visible = true;
        self.filter
            .update(cx, |state, cx| state.set_value(query, window, cx));
        let handle = self.filter.read(cx).focus_handle(cx);
        handle.focus(window, cx);
        cx.notify();
    }
}
