//! Верхнее меню, попап дисков и командная палитра.
//!
//! Состав и порядок пунктов описывает [`fm_core::menu`]; здесь только
//! открытие/закрытие попапов, состояние пунктов и запуск команды.

use std::cell::Cell;
use std::path::PathBuf;

use fm_core::command::Command;
use fm_core::entry::{SortOrder, format_size};
use fm_core::menu::{MenuState, TopMenu};
use fm_core::pane::PaneSource;
use fm_core::state::PaneSide;
use gpui_kit::component::command::{Command as CommandPalette, CommandItem};
use gpui_kit::component::menu::{PopupMenu, PopupMenuItem};
use gpui_kit::component::{ActiveTheme as _, WindowExt as _};
use gpui_kit::{
    Context, DismissEvent, Focusable as _, ParentElement as _, Styled as _, Window, div,
};

use super::TotalNavigator;
use super::operations::focus_on_open;
use crate::theme::TextToken as _;
use crate::views;
use crate::views::drive_menu::DriveChoice;

impl TotalNavigator {
    /// Панель, для которой открыт попап дисков.
    pub(crate) fn drive_menu_side(&self) -> Option<PaneSide> {
        self.drive_menu
    }

    /// Готовый попап дисков для отрисовки в шапке панели.
    pub(crate) fn drive_popup(&self) -> Option<gpui_kit::Entity<PopupMenu>> {
        self.drive_popup.clone()
    }

    /// Открывает или закрывает попап дисков для `side`.
    pub(crate) fn toggle_drive_menu(
        &mut self,
        side: PaneSide,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if window.has_active_dialog(cx) {
            return;
        }
        if self.drive_menu == Some(side) {
            self.close_drive_menu(window, cx);
            return;
        }
        self.drive_menu = Some(side);
        self.drive_popup = None;
        self._drive_subscription = None;
        self.build_drive_popup(side, window, cx);
        cx.notify();
    }

    fn build_drive_popup(&mut self, side: PaneSide, window: &mut Window, cx: &mut Context<Self>) {
        let weak = cx.entity().downgrade();
        let choices = self.drive_choices();
        let popup = PopupMenu::build(window, cx, move |popup, _window, _cx| {
            let mut popup = popup;
            for choice in choices {
                let path = choice.path;
                let label = choice.label;
                let detail = choice.detail;
                let item = PopupMenuItem::element(move |_window, cx| {
                    views::drive_menu::row(&label, &detail, cx)
                });
                let item = if choice.enabled {
                    let weak = weak.clone();
                    item.on_click(move |_event, window, cx| {
                        let path = path.clone();
                        let _ = weak.update(cx, |this, cx| this.pick_drive(side, path, window, cx));
                    })
                } else {
                    item.disabled(true)
                };
                popup = popup.item(item);
            }
            popup
        });
        popup.focus_handle(cx).focus(window, cx);
        self._drive_subscription = Some(cx.subscribe_in(
            &popup,
            window,
            |this, _, _: &DismissEvent, window, cx| this.close_drive_menu(window, cx),
        ));
        self.drive_popup = Some(popup);
    }

    fn drive_choices(&self) -> Vec<DriveChoice> {
        if let Some(root) = self.boundary.as_ref().and_then(fm_fs::Boundary::root) {
            return vec![DriveChoice {
                path: root.to_path_buf(),
                label: rust_i18n::t!("pane.drives.sandbox").to_string(),
                detail: fm_fs::platform::display_path(root),
                enabled: true,
            }];
        }

        self.options
            .drives
            .iter()
            .map(|drive| {
                let mut parts = Vec::new();
                if drive.removable {
                    parts.push(rust_i18n::t!("pane.drives.removable").to_string());
                }
                if !drive.label.is_empty() {
                    parts.push(drive.label.clone());
                }
                parts.push(
                    rust_i18n::t!("pane.drives.free", size = format_size(drive.available))
                        .to_string(),
                );
                DriveChoice {
                    path: drive.mount.clone(),
                    label: fm_fs::platform::display_path(&drive.mount),
                    detail: parts.join(" · "),
                    enabled: true,
                }
            })
            .collect()
    }

    fn pick_drive(
        &mut self,
        side: PaneSide,
        path: PathBuf,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.drive_menu = None;
        self.drive_popup = None;
        self._drive_subscription = None;
        self.state.set_active(side);
        self.navigate(side, path, cx);
        self.focus_handle.focus(window, cx);
        cx.notify();
    }

    fn close_drive_menu(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let popup_focused = self
            .drive_popup
            .as_ref()
            .is_some_and(|popup| popup.read(cx).focus_handle(cx).contains_focused(window, cx));
        self.drive_menu = None;
        self.drive_popup = None;
        self._drive_subscription = None;
        if popup_focused {
            self.focus_handle.focus(window, cx);
        }
        cx.notify();
    }

    /// Заголовок открытого меню (для отрисовки полосы).
    pub(crate) fn menu_open(&self) -> Option<TopMenu> {
        self.open_menu
    }

    /// Готовый попап открытого меню.
    pub(crate) fn menu_popup(&self) -> Option<gpui_kit::Entity<PopupMenu>> {
        self.menu_popup.clone()
    }

    /// Открывает или закрывает меню.
    pub(crate) fn toggle_menu(
        &mut self,
        menu: TopMenu,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if window.has_active_dialog(cx) {
            return;
        }
        if self.open_menu == Some(menu) {
            self.close_menu(window, cx);
            return;
        }
        self.open_menu = Some(menu);
        self.menu_popup = None;
        self._menu_subscription = None;
        self.build_menu_popup(menu, window, cx);
        cx.notify();
    }

    /// Переключение меню по наведению на соседний заголовок, как в Windows.
    pub(crate) fn menu_hovered(
        &mut self,
        menu: TopMenu,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.open_menu.is_some_and(|open| open != menu) {
            self.toggle_menu(menu, window, cx);
        }
    }

    fn build_menu_popup(&mut self, menu: TopMenu, window: &mut Window, cx: &mut Context<Self>) {
        let state = self.menu_state();
        // Подписи резолвятся из эффективного конфига при каждом открытии:
        // override пользователя виден сразу, второго кэша подписей нет.
        let shortcuts = fm_core::keys::KeyShortcuts::from_specs(&self.options.keys);
        let weak = cx.entity().downgrade();
        let popup = views::menu_bar::build(menu, state, shortcuts, weak, window, cx);
        popup.focus_handle(cx).focus(window, cx);
        self._menu_subscription = Some(cx.subscribe_in(
            &popup,
            window,
            |this, _, _: &DismissEvent, window, cx| this.close_menu(window, cx),
        ));
        self.menu_popup = Some(popup);
    }

    fn close_menu(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let popup_focused = self
            .menu_popup
            .as_ref()
            .is_some_and(|popup| popup.read(cx).focus_handle(cx).contains_focused(window, cx));
        self.open_menu = None;
        self.menu_popup = None;
        self._menu_subscription = None;
        if popup_focused {
            self.focus_handle.focus(window, cx);
        }
        cx.notify();
    }

    /// Состояние панели, по которому меню гасит недоступные пункты и ставит галочки.
    fn menu_state(&self) -> MenuState {
        let side = self.state.active();
        let tab = self.state.pane(side).tab();
        let current = tab.current();
        let has_current = current.is_some_and(|entry| !entry.is_parent());
        let is_file = current.is_some_and(|entry| !entry.is_parent() && !entry.is_dir());
        let can_calculate = current.is_some_and(|entry| !entry.is_parent() && entry.is_dir());
        let can_calculate_all = tab
            .rows()
            .iter()
            .any(|entry| !entry.is_parent() && entry.is_dir());
        let sort = tab.sort();
        let has_marks = tab.has_visible_marks();
        let quick_view = self.quick_view.is_some();
        MenuState {
            can_activate: current.is_some(),
            can_go_back: tab.can_go_back(),
            can_go_forward: tab.can_go_forward(),
            can_go_up: tab.can_go_up(),
            can_rename: has_current,
            can_view: is_file,
            can_edit: is_file,
            can_delete: has_current || has_marks,
            can_transfer: (has_current || has_marks) && self.state.target_dir().is_some(),
            can_mark: has_current,
            can_mark_all: tab.rows().iter().any(|entry| !entry.is_parent()),
            has_marks,
            can_calculate,
            can_calculate_all,
            can_change_attributes: cfg!(target_os = "windows") && (has_current || has_marks),
            can_quick_view: is_file || quick_view,
            tabs: self.state.pane(side).tabs().len(),
            show_hidden: tab.is_showing_hidden(),
            branch_view: matches!(tab.source(), PaneSource::Branch { .. }),
            thumbnails: tab.view().is_thumbnails(),
            quick_view,
            sort_key: sort.key(),
            sort_ascending: sort.order() == SortOrder::Ascending,
            can_filter: true,
        }
    }

    /// Пункт меню: закрыть попап и выполнить ту же команду, что и клавиша.
    ///
    /// Всё откладывается на следующий update: попап нельзя уничтожать внутри
    /// обработчика его же пункта, а команда, меняющая строки панели
    /// (`ToggleHidden`, сортировка), не должна выполняться в том же кадре, где
    /// снимается меню.
    pub(crate) fn run_menu_command(
        &mut self,
        command: Command,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        cx.defer_in(window, move |this, window, cx| {
            this.close_menu(window, cx);
            this.run_command(command, window, cx);
        });
    }

    pub(super) fn open_command_palette(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let commands = [
            (Command::View, rust_i18n::t!("palette.view").to_string()),
            (Command::Edit, rust_i18n::t!("palette.edit").to_string()),
            (Command::Copy, rust_i18n::t!("palette.copy").to_string()),
            (Command::Move, rust_i18n::t!("palette.move").to_string()),
            (Command::Rename, rust_i18n::t!("palette.rename").to_string()),
            (
                Command::MassRename,
                rust_i18n::t!("palette.mass_rename").to_string(),
            ),
            (
                Command::CreateDir,
                rust_i18n::t!("palette.create_dir").to_string(),
            ),
            (
                Command::CreateFile,
                rust_i18n::t!("palette.create_file").to_string(),
            ),
            (Command::Delete, rust_i18n::t!("palette.delete").to_string()),
            (
                Command::Refresh,
                rust_i18n::t!("palette.refresh").to_string(),
            ),
            (
                Command::ToggleHidden,
                rust_i18n::t!("palette.toggle_hidden").to_string(),
            ),
            (
                Command::SwitchPane,
                rust_i18n::t!("palette.switch_pane").to_string(),
            ),
            (
                Command::BranchView,
                rust_i18n::t!("palette.branch_view").to_string(),
            ),
            (
                Command::Thumbnails,
                rust_i18n::t!("palette.thumbnails").to_string(),
            ),
            (
                Command::SelectByMask,
                rust_i18n::t!("palette.select_by_mask").to_string(),
            ),
            (
                Command::DeselectByMask,
                rust_i18n::t!("palette.deselect_by_mask").to_string(),
            ),
            (
                Command::SelectSameExtension,
                rust_i18n::t!("palette.select_same_extension").to_string(),
            ),
            (
                Command::Properties,
                rust_i18n::t!("palette.properties").to_string(),
            ),
            (
                Command::ChangeAttributes,
                rust_i18n::t!("palette.change_attributes").to_string(),
            ),
            (
                Command::ShowShowcase,
                rust_i18n::t!("palette.showcase").to_string(),
            ),
            (Command::Quit, rust_i18n::t!("palette.quit").to_string()),
        ];
        let state = self.command_palette.clone();
        let weak = self.downgrade(cx);
        let initial_focus = Cell::new(true);
        self.command_palette
            .update(cx, |state, cx| state.set_query("", window, cx));

        window.open_dialog(cx, move |dialog, window, cx| {
            focus_on_open(&initial_focus, &state.read(cx).focus_handle(cx), window, cx);

            let labels: Vec<String> = commands.iter().map(|(_, label)| label.clone()).collect();
            let entries: Vec<Command> = commands.iter().map(|(command, _)| *command).collect();
            let weak = weak.clone();
            let placeholder = rust_i18n::t!("palette.placeholder").to_string();

            dialog
                .title(crate::views::dialogs::title(
                    rust_i18n::t!("palette.title").to_string(),
                ))
                .close_button(false)
                .child(
                    CommandPalette::new(&state)
                        .bordered(false)
                        .placeholder(placeholder)
                        .items(
                            labels
                                .into_iter()
                                .map(|label| CommandItem::new().label(label)),
                        )
                        .empty(|_, _, cx| {
                            div()
                                .text_body()
                                .text_color(cx.theme().muted_foreground)
                                .child(rust_i18n::t!("palette.empty").to_string())
                        })
                        .on_confirm(move |index, window, cx| {
                            let Some(command) = entries.get(index.row).copied() else {
                                return;
                            };
                            window.close_dialog(cx);
                            weak.update(cx, |this, cx| {
                                this.run_command(command, window, cx);
                            })
                            .ok();
                        }),
                )
        });
    }
}
