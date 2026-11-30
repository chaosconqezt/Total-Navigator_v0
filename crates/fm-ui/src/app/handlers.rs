//! Обработчики действий клавиатуры и корневой рендер окна.
//!
//! Каждый `on_*` — тонкая обёртка над методом своей зоны; вся логика живёт в
//! остальных подмодулях, а здесь только маппинг «действие → вызов».

use fm_core::entry::SortKey;
use fm_core::state::PaneSide;
use gpui_kit::component::ActiveTheme as _;
use gpui_kit::component::{h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    Context, InteractiveElement as _, IntoElement, ParentElement as _, Render, Styled as _, Window,
};

use super::{
    Activate, BranchView, CalculateAllSizes, CalculateSize, ClearMarks, CloseShowcase, CloseTab,
    Copy, CreateDir, CreateFile, CursorDown, CursorFirst, CursorLast, CursorLeft, CursorRight,
    CursorUp, Delete, DeselectByMask, DriveLeft, DriveRight, Edit, ExtendDown, ExtendPageDown,
    ExtendPageUp, ExtendUp, FocusFilter, GoBack, GoForward, InvertMarks, KEY_CONTEXT,
    KEY_CONTEXT_OVERLAY, Leave, MarkAll, MassRename, Move, NewTab, NextTab, PageDown, PageUp,
    PreviousTab, Properties, Quit, Refresh, Rename, SelectByMask, SelectSameExtension, SortByKind,
    SortByModified, SortByName, SortBySize, SwitchPane, ToggleHidden, ToggleMark, ToggleQuickView,
    ToggleShowcase, ToggleThumbnails, TotalNavigator, View,
};
use crate::theme;
use crate::theme::TextToken as _;
use crate::views;

impl TotalNavigator {
    fn on_cursor_up(&mut self, _: &CursorUp, _: &mut Window, cx: &mut Context<Self>) {
        let step = self.grid_step();
        self.move_cursor(-step, false, cx);
    }

    fn on_cursor_down(&mut self, _: &CursorDown, _: &mut Window, cx: &mut Context<Self>) {
        let step = self.grid_step();
        self.move_cursor(step, false, cx);
    }

    fn on_cursor_left(&mut self, _: &CursorLeft, _: &mut Window, cx: &mut Context<Self>) {
        if self.is_thumbnails() {
            self.move_cursor(-1, false, cx);
        }
    }

    fn on_cursor_right(&mut self, _: &CursorRight, _: &mut Window, cx: &mut Context<Self>) {
        if self.is_thumbnails() {
            self.move_cursor(1, false, cx);
        }
    }

    fn on_cursor_first(&mut self, _: &CursorFirst, _: &mut Window, cx: &mut Context<Self>) {
        let side = self.state.active();
        self.state.active_pane_mut().tab_mut().move_first(false);
        self.cursor_changed(side, cx);
    }

    fn on_cursor_last(&mut self, _: &CursorLast, _: &mut Window, cx: &mut Context<Self>) {
        let side = self.state.active();
        self.state.active_pane_mut().tab_mut().move_last(false);
        self.cursor_changed(side, cx);
    }

    fn on_page_up(&mut self, _: &PageUp, window: &mut Window, cx: &mut Context<Self>) {
        let page = self.page_size(window) * self.grid_step();
        self.move_cursor(-page, false, cx);
    }

    fn on_page_down(&mut self, _: &PageDown, window: &mut Window, cx: &mut Context<Self>) {
        let page = self.page_size(window) * self.grid_step();
        self.move_cursor(page, false, cx);
    }

    fn on_extend_up(&mut self, _: &ExtendUp, _: &mut Window, cx: &mut Context<Self>) {
        let step = self.grid_step();
        self.move_cursor(-step, true, cx);
    }

    fn on_extend_down(&mut self, _: &ExtendDown, _: &mut Window, cx: &mut Context<Self>) {
        let step = self.grid_step();
        self.move_cursor(step, true, cx);
    }

    fn on_extend_page_up(&mut self, _: &ExtendPageUp, window: &mut Window, cx: &mut Context<Self>) {
        let page = self.page_size(window) * self.grid_step();
        self.move_cursor(-page, true, cx);
    }

    fn on_extend_page_down(
        &mut self,
        _: &ExtendPageDown,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let page = self.page_size(window) * self.grid_step();
        self.move_cursor(page, true, cx);
    }

    fn on_activate(&mut self, _: &Activate, window: &mut Window, cx: &mut Context<Self>) {
        self.activate(window, cx);
    }

    fn on_leave(&mut self, _: &Leave, _: &mut Window, cx: &mut Context<Self>) {
        self.go_up(cx);
    }

    fn on_refresh(&mut self, _: &Refresh, _: &mut Window, cx: &mut Context<Self>) {
        let side = self.state.active();
        self.reload(side, cx);
    }

    fn on_back(&mut self, _: &GoBack, _: &mut Window, cx: &mut Context<Self>) {
        self.go_back(cx);
    }

    fn on_forward(&mut self, _: &GoForward, _: &mut Window, cx: &mut Context<Self>) {
        self.go_forward(cx);
    }

    fn on_switch_pane(&mut self, _: &SwitchPane, _: &mut Window, cx: &mut Context<Self>) {
        self.switch_active(cx);
    }

    fn on_drive_left(&mut self, _: &DriveLeft, window: &mut Window, cx: &mut Context<Self>) {
        self.toggle_drive_menu(PaneSide::Left, window, cx);
    }

    fn on_drive_right(&mut self, _: &DriveRight, window: &mut Window, cx: &mut Context<Self>) {
        self.toggle_drive_menu(PaneSide::Right, window, cx);
    }

    fn on_toggle_mark(&mut self, _: &ToggleMark, _: &mut Window, cx: &mut Context<Self>) {
        self.toggle_mark(cx);
    }

    fn on_calculate_size(&mut self, _: &CalculateSize, _: &mut Window, cx: &mut Context<Self>) {
        self.calculate_size(cx);
    }

    fn on_calculate_all_sizes(
        &mut self,
        _: &CalculateAllSizes,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.calculate_all_sizes(cx);
    }

    fn on_mark_all(&mut self, _: &MarkAll, _: &mut Window, cx: &mut Context<Self>) {
        self.mark_all(cx);
    }

    fn on_clear_marks(&mut self, _: &ClearMarks, _: &mut Window, cx: &mut Context<Self>) {
        self.clear_marks(cx);
    }

    fn on_invert_marks(&mut self, _: &InvertMarks, _: &mut Window, cx: &mut Context<Self>) {
        self.invert_marks(cx);
    }

    fn on_select_by_mask(&mut self, _: &SelectByMask, window: &mut Window, cx: &mut Context<Self>) {
        self.open_mask_dialog(true, window, cx);
    }

    fn on_deselect_by_mask(
        &mut self,
        _: &DeselectByMask,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.open_mask_dialog(false, window, cx);
    }

    fn on_select_same_extension(
        &mut self,
        _: &SelectSameExtension,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.select_same_extension(cx);
    }

    fn on_branch_view(&mut self, _: &BranchView, _: &mut Window, cx: &mut Context<Self>) {
        self.toggle_branch_view(cx);
    }

    fn on_toggle_thumbnails(
        &mut self,
        _: &ToggleThumbnails,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.toggle_thumbnails(cx);
    }

    fn on_quit(&mut self, _: &Quit, window: &mut Window, cx: &mut Context<Self>) {
        // `remove_window` обходит `on_window_should_close`, поэтому `Quit`
        // идёт через тот же guard закрытия (полоса A, I7).
        if self.allow_close(window, cx) {
            window.remove_window();
        }
    }

    fn on_new_tab(&mut self, _: &NewTab, _: &mut Window, cx: &mut Context<Self>) {
        self.new_tab(cx);
    }

    fn on_close_tab(&mut self, _: &CloseTab, _: &mut Window, cx: &mut Context<Self>) {
        self.close_active_tab(cx);
    }

    fn on_next_tab(&mut self, _: &NextTab, _: &mut Window, cx: &mut Context<Self>) {
        self.next_tab(cx);
    }

    fn on_previous_tab(&mut self, _: &PreviousTab, _: &mut Window, cx: &mut Context<Self>) {
        self.previous_tab(cx);
    }

    fn on_sort_by_name(&mut self, _: &SortByName, _: &mut Window, cx: &mut Context<Self>) {
        self.sort_by(SortKey::Name, cx);
    }

    fn on_sort_by_size(&mut self, _: &SortBySize, _: &mut Window, cx: &mut Context<Self>) {
        self.sort_by(SortKey::Size, cx);
    }

    fn on_sort_by_modified(&mut self, _: &SortByModified, _: &mut Window, cx: &mut Context<Self>) {
        self.sort_by(SortKey::Modified, cx);
    }

    fn on_sort_by_kind(&mut self, _: &SortByKind, _: &mut Window, cx: &mut Context<Self>) {
        self.sort_by(SortKey::Kind, cx);
    }

    fn on_rename(&mut self, _: &Rename, window: &mut Window, cx: &mut Context<Self>) {
        self.open_rename(window, cx);
    }

    fn on_mass_rename(&mut self, _: &MassRename, window: &mut Window, cx: &mut Context<Self>) {
        self.open_mass_rename(window, cx);
    }

    fn on_copy(&mut self, _: &Copy, window: &mut Window, cx: &mut Context<Self>) {
        self.open_transfer(false, window, cx);
    }

    fn on_move(&mut self, _: &Move, window: &mut Window, cx: &mut Context<Self>) {
        self.open_transfer(true, window, cx);
    }

    fn on_create_dir(&mut self, _: &CreateDir, window: &mut Window, cx: &mut Context<Self>) {
        self.open_create(true, window, cx);
    }

    fn on_create_file(&mut self, _: &CreateFile, window: &mut Window, cx: &mut Context<Self>) {
        self.open_create(false, window, cx);
    }

    fn on_delete(&mut self, _: &Delete, window: &mut Window, cx: &mut Context<Self>) {
        self.open_delete(window, cx);
    }

    fn on_toggle_showcase(&mut self, _: &ToggleShowcase, _: &mut Window, cx: &mut Context<Self>) {
        self.showcase_open = !self.showcase_open;
        cx.notify();
    }

    fn on_close_showcase(
        &mut self,
        _: &CloseShowcase,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.showcase_open {
            self.showcase_open = false;
        } else if self.filter_visible {
            self.filter_visible = false;
            let side = self.state.active();
            self.state.pane_mut(side).tab_mut().clear_filter();
            self.filter
                .update(cx, |state, cx| state.set_value("", window, cx));
            window.focus(&self.focus_handle, cx);
        } else if self.quick_view.is_some() {
            self.quick_view = None;
        }
        cx.notify();
    }

    fn on_toggle_quick_view(
        &mut self,
        _: &ToggleQuickView,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.toggle_quick_view(window, cx);
    }

    fn on_view(&mut self, _: &View, window: &mut Window, cx: &mut Context<Self>) {
        self.open_viewer(window, cx);
    }

    fn on_edit(&mut self, _: &Edit, window: &mut Window, cx: &mut Context<Self>) {
        self.open_editor(window, cx);
    }

    fn on_properties(&mut self, _: &Properties, window: &mut Window, cx: &mut Context<Self>) {
        self.open_properties(window, cx);
    }

    fn on_toggle_hidden(&mut self, _: &ToggleHidden, _: &mut Window, cx: &mut Context<Self>) {
        self.toggle_hidden(cx);
    }

    fn on_toggle_command_palette(
        &mut self,
        _: &super::ToggleCommandPalette,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.open_command_palette(window, cx);
    }

    fn on_focus_filter(&mut self, _: &FocusFilter, window: &mut Window, cx: &mut Context<Self>) {
        self.focus_filter(window, cx);
    }
}

impl Render for TotalNavigator {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.thumbnail_columns =
            theme::thumbnail_columns(window.bounds().size.width, window.rem_size());
        let background = cx.theme().background;
        let foreground = cx.theme().foreground;
        let chrome = if self.showcase_open || self.overlay_open() || self.startup_error.is_some() {
            None
        } else {
            Some(
                v_flex()
                    .child(views::menu_bar::render(self, window, cx))
                    .child(views::toolbar::render(self, window, cx))
                    .into_any_element(),
            )
        };

        let body = if self.showcase_open {
            self.showcase.clone().into_any_element()
        } else if let Some(error) = self.startup_error() {
            views::error_screen::render(error, cx).into_any_element()
        } else {
            let filter_bar = if self.filter_visible {
                Some(views::filter_bar::render(self, cx).into_any_element())
            } else {
                None
            };
            let left = if self.quick_view_side() == Some(PaneSide::Left) {
                views::pane_view::render_quick_view(self, PaneSide::Left, cx)
            } else {
                views::pane_view::render_pane(self, PaneSide::Left, cx)
            };
            let right = if self.quick_view_side() == Some(PaneSide::Right) {
                views::pane_view::render_quick_view(self, PaneSide::Right, cx)
            } else {
                views::pane_view::render_pane(self, PaneSide::Right, cx)
            };
            v_flex()
                .flex_1()
                .min_h_0()
                .when_some(filter_bar, |this, bar| this.child(bar))
                .child(
                    h_flex()
                        .flex_1()
                        .min_h_0()
                        .items_stretch()
                        .child(left)
                        .child(right),
                )
                .into_any_element()
        };

        v_flex()
            .size_full()
            .text_body()
            .key_context(if self.overlay_open() {
                KEY_CONTEXT_OVERLAY
            } else {
                KEY_CONTEXT
            })
            .track_focus(&self.focus_handle)
            .on_action(cx.listener(Self::on_cursor_up))
            .on_action(cx.listener(Self::on_cursor_down))
            .on_action(cx.listener(Self::on_cursor_first))
            .on_action(cx.listener(Self::on_cursor_last))
            .on_action(cx.listener(Self::on_cursor_left))
            .on_action(cx.listener(Self::on_cursor_right))
            .on_action(cx.listener(Self::on_page_up))
            .on_action(cx.listener(Self::on_page_down))
            .on_action(cx.listener(Self::on_extend_up))
            .on_action(cx.listener(Self::on_extend_down))
            .on_action(cx.listener(Self::on_extend_page_up))
            .on_action(cx.listener(Self::on_extend_page_down))
            .on_action(cx.listener(Self::on_activate))
            .on_action(cx.listener(Self::on_leave))
            .on_action(cx.listener(Self::on_refresh))
            .on_action(cx.listener(Self::on_back))
            .on_action(cx.listener(Self::on_forward))
            .on_action(cx.listener(Self::on_switch_pane))
            .on_action(cx.listener(Self::on_drive_left))
            .on_action(cx.listener(Self::on_drive_right))
            .on_action(cx.listener(Self::on_toggle_mark))
            .on_action(cx.listener(Self::on_calculate_size))
            .on_action(cx.listener(Self::on_calculate_all_sizes))
            .on_action(cx.listener(Self::on_mark_all))
            .on_action(cx.listener(Self::on_clear_marks))
            .on_action(cx.listener(Self::on_invert_marks))
            .on_action(cx.listener(Self::on_select_by_mask))
            .on_action(cx.listener(Self::on_deselect_by_mask))
            .on_action(cx.listener(Self::on_select_same_extension))
            .on_action(cx.listener(Self::on_new_tab))
            .on_action(cx.listener(Self::on_close_tab))
            .on_action(cx.listener(Self::on_next_tab))
            .on_action(cx.listener(Self::on_previous_tab))
            .on_action(cx.listener(Self::on_branch_view))
            .on_action(cx.listener(Self::on_toggle_thumbnails))
            .on_action(cx.listener(Self::on_sort_by_name))
            .on_action(cx.listener(Self::on_sort_by_size))
            .on_action(cx.listener(Self::on_sort_by_modified))
            .on_action(cx.listener(Self::on_sort_by_kind))
            .on_action(cx.listener(Self::on_rename))
            .on_action(cx.listener(Self::on_mass_rename))
            .on_action(cx.listener(Self::on_copy))
            .on_action(cx.listener(Self::on_move))
            .on_action(cx.listener(Self::on_create_dir))
            .on_action(cx.listener(Self::on_create_file))
            .on_action(cx.listener(Self::on_delete))
            .on_action(cx.listener(Self::on_focus_filter))
            .on_action(cx.listener(Self::on_view))
            .on_action(cx.listener(Self::on_edit))
            .on_action(cx.listener(Self::on_properties))
            .on_action(cx.listener(Self::on_toggle_hidden))
            .on_action(cx.listener(Self::on_toggle_showcase))
            .on_action(cx.listener(Self::on_close_showcase))
            .on_action(cx.listener(Self::on_toggle_command_palette))
            .on_action(cx.listener(Self::on_toggle_quick_view))
            .on_action(cx.listener(Self::on_quit))
            .bg(background)
            .text_color(foreground)
            .when_some(chrome, |this, chrome| this.child(chrome))
            .child(body)
            .child(views::status_bar::render(self, cx))
            .child(views::bottom_bar::render(self, cx))
    }
}
