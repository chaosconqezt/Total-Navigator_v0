//! Верхнее меню окна: Файл, Правка, Вид, Навигация, Помощь.

use fm_core::command::Command;
use fm_core::entry::SortKey;
use gpui_kit::base::Selectable as _;
use gpui_kit::component::menu::{PopupMenu, PopupMenuItem};
use gpui_kit::component::{
    ActiveTheme as _, Disableable as _, Sizable as _, WindowExt as _,
    button::{Button, ButtonVariants as _},
    h_flex,
};
use gpui_kit::{
    Anchor, AnyElement, App, ClickEvent, Context, Entity, InteractiveElement as _, IntoElement,
    MouseButton, ParentElement as _, SharedString, StatefulInteractiveElement as _, Styled as _,
    WeakEntity, Window, anchored, deferred, div,
};

use crate::app::TotalNavigator;
use crate::theme;
use crate::theme::TextToken as _;

/// Заголовок верхнего меню.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum TopMenu {
    File,
    Edit,
    View,
    Navigation,
    Help,
}

impl TopMenu {
    pub(crate) const ALL: [Self; 5] = [
        Self::File,
        Self::Edit,
        Self::View,
        Self::Navigation,
        Self::Help,
    ];

    pub(crate) const fn index(self) -> usize {
        match self {
            Self::File => 0,
            Self::Edit => 1,
            Self::View => 2,
            Self::Navigation => 3,
            Self::Help => 4,
        }
    }

    fn title(self) -> String {
        match self {
            Self::File => rust_i18n::t!("menu.file").to_string(),
            Self::Edit => rust_i18n::t!("menu.edit").to_string(),
            Self::View => rust_i18n::t!("menu.view").to_string(),
            Self::Navigation => rust_i18n::t!("menu.navigation").to_string(),
            Self::Help => rust_i18n::t!("menu.help").to_string(),
        }
    }
}

/// Снимок состояния панели на момент открытия меню.
///
/// Пункты строятся заново при каждом открытии, поэтому «погашено» и галочки
/// всегда описывают то, что видно в окне сейчас.
#[derive(Clone, Copy)]
pub(crate) struct MenuState {
    pub(crate) can_activate: bool,
    pub(crate) can_go_back: bool,
    pub(crate) can_go_forward: bool,
    pub(crate) can_go_up: bool,
    pub(crate) can_rename: bool,
    pub(crate) can_delete: bool,
    pub(crate) can_view: bool,
    pub(crate) can_edit: bool,
    pub(crate) can_transfer: bool,
    pub(crate) can_mark: bool,
    pub(crate) can_mark_all: bool,
    pub(crate) has_marks: bool,
    pub(crate) tabs: usize,
    pub(crate) show_hidden: bool,
    pub(crate) sort_key: SortKey,
    pub(crate) sort_ascending: bool,
    pub(crate) can_filter: bool,
}

struct MenuEntry {
    label: String,
    shortcut: &'static str,
    command: Option<Command>,
    check: bool,
    enabled: bool,
    separator: bool,
}

impl MenuEntry {
    fn item(label: String, shortcut: &'static str, command: Command, enabled: bool) -> Self {
        Self {
            label,
            shortcut,
            command: Some(command),
            check: false,
            enabled,
            separator: false,
        }
    }

    fn checked(
        label: String,
        shortcut: &'static str,
        command: Command,
        enabled: bool,
        check: bool,
    ) -> Self {
        Self {
            label,
            shortcut,
            command: Some(command),
            check,
            enabled,
            separator: false,
        }
    }

    fn separator() -> Self {
        Self {
            label: String::new(),
            shortcut: "",
            command: None,
            check: false,
            enabled: false,
            separator: true,
        }
    }
}

fn label(key: &'static str) -> String {
    rust_i18n::t!(key).to_string()
}

fn sort_entry(key: SortKey, text: String, shortcut: &'static str, state: &MenuState) -> MenuEntry {
    let checked = state.sort_key == key;
    let text = if checked {
        format!("{text} {}", if state.sort_ascending { "↑" } else { "↓" })
    } else {
        text
    };
    let command = match key {
        SortKey::Name => Command::SortByName,
        SortKey::Size => Command::SortBySize,
        SortKey::Modified => Command::SortByModified,
        SortKey::Kind => Command::SortByKind,
    };
    MenuEntry::checked(text, shortcut, command, true, checked)
}

fn entries(menu: TopMenu, state: &MenuState) -> Vec<MenuEntry> {
    match menu {
        TopMenu::File => vec![
            MenuEntry::item(
                label("menu.item.open"),
                "Enter",
                Command::Activate,
                state.can_activate,
            ),
            MenuEntry::item(label("menu.item.view"), "F3", Command::View, state.can_view),
            MenuEntry::item(label("menu.item.edit"), "F4", Command::Edit, state.can_edit),
            MenuEntry::separator(),
            MenuEntry::item(
                label("menu.item.copy"),
                "F5",
                Command::Copy,
                state.can_transfer,
            ),
            MenuEntry::item(
                label("menu.item.move"),
                "F6",
                Command::Move,
                state.can_transfer,
            ),
            MenuEntry::item(
                label("menu.item.new_folder"),
                "F7",
                Command::CreateDir,
                true,
            ),
            MenuEntry::item(
                label("menu.item.new_file"),
                "Shift+F4",
                Command::CreateFile,
                true,
            ),
            MenuEntry::separator(),
            MenuEntry::item(
                label("menu.item.delete"),
                "F8",
                Command::Delete,
                state.can_delete,
            ),
            MenuEntry::separator(),
            MenuEntry::item(label("menu.item.quit"), "Ctrl+Q", Command::Quit, true),
        ],
        TopMenu::Edit => vec![
            MenuEntry::item(
                label("menu.item.rename"),
                "F2",
                Command::Rename,
                state.can_rename,
            ),
            MenuEntry::separator(),
            MenuEntry::item(
                label("menu.item.toggle_mark"),
                "Insert",
                Command::ToggleMark,
                state.can_mark,
            ),
            MenuEntry::item(
                label("menu.item.mark_all"),
                "Ctrl+A",
                Command::MarkAll,
                state.can_mark_all,
            ),
            MenuEntry::item(
                label("menu.item.clear_marks"),
                "Ctrl+Shift+A",
                Command::ClearMarks,
                state.has_marks,
            ),
            MenuEntry::item(
                label("menu.item.invert_marks"),
                "Ctrl+I",
                Command::InvertMarks,
                state.can_mark_all,
            ),
        ],
        TopMenu::View => vec![
            sort_entry(SortKey::Name, label("menu.item.sort_name"), "Ctrl+1", state),
            sort_entry(SortKey::Size, label("menu.item.sort_size"), "Ctrl+2", state),
            sort_entry(
                SortKey::Modified,
                label("menu.item.sort_modified"),
                "Ctrl+3",
                state,
            ),
            sort_entry(SortKey::Kind, label("menu.item.sort_kind"), "Ctrl+4", state),
            MenuEntry::separator(),
            MenuEntry::item(
                label("menu.item.filter"),
                "Ctrl+F",
                Command::FocusFilter,
                state.can_filter,
            ),
            MenuEntry::checked(
                label("menu.item.hidden"),
                "Ctrl+H",
                Command::ToggleHidden,
                true,
                state.show_hidden,
            ),
        ],
        TopMenu::Navigation => vec![
            MenuEntry::item(
                label("menu.item.back"),
                "Alt+Left",
                Command::Back,
                state.can_go_back,
            ),
            MenuEntry::item(
                label("menu.item.forward"),
                "Alt+Right",
                Command::Forward,
                state.can_go_forward,
            ),
            MenuEntry::item(
                label("menu.item.up"),
                "Backspace",
                Command::Leave,
                state.can_go_up,
            ),
            MenuEntry::separator(),
            MenuEntry::item(
                label("menu.item.switch_pane"),
                "Tab",
                Command::SwitchPane,
                true,
            ),
            MenuEntry::item(
                label("menu.item.drive_left"),
                "Alt+F1",
                Command::DriveLeft,
                true,
            ),
            MenuEntry::item(
                label("menu.item.drive_right"),
                "Alt+F2",
                Command::DriveRight,
                true,
            ),
            MenuEntry::separator(),
            MenuEntry::item(label("menu.item.new_tab"), "Ctrl+T", Command::NewTab, true),
            MenuEntry::item(
                label("menu.item.close_tab"),
                "Ctrl+W",
                Command::CloseTab,
                state.tabs > 1,
            ),
            MenuEntry::item(
                label("menu.item.next_tab"),
                "Ctrl+PgDn",
                Command::NextTab,
                state.tabs > 1,
            ),
            MenuEntry::item(
                label("menu.item.previous_tab"),
                "Ctrl+PgUp",
                Command::PreviousTab,
                state.tabs > 1,
            ),
            MenuEntry::separator(),
            MenuEntry::item(label("menu.item.refresh"), "Ctrl+R", Command::Refresh, true),
        ],
        TopMenu::Help => vec![
            MenuEntry::item(
                label("menu.item.commands"),
                "Ctrl+K",
                Command::CommandPalette,
                true,
            ),
            MenuEntry::item(
                label("menu.item.tokens"),
                "F12",
                Command::ShowShowcase,
                true,
            ),
        ],
    }
}

/// Собирает попап меню с галочками и погашенными пунктами.
pub(crate) fn build(
    menu: TopMenu,
    state: MenuState,
    weak: WeakEntity<TotalNavigator>,
    window: &mut Window,
    cx: &mut Context<TotalNavigator>,
) -> Entity<PopupMenu> {
    let min_width = theme::menu_width().to_pixels(window.rem_size());
    PopupMenu::build(window, cx, move |popup, _window, _cx| {
        let mut popup = popup.min_w(min_width);
        for entry in entries(menu, &state) {
            if entry.separator {
                popup = popup.separator();
                continue;
            }

            let text = entry.label;
            let shortcut = entry.shortcut;
            let mut item = PopupMenuItem::element(move |_window, cx| row(&text, shortcut, cx));
            if !entry.enabled {
                item = item.disabled(true);
            } else if let Some(command) = entry.command {
                let weak = weak.clone();
                item = item.on_click(move |_event, window, cx| {
                    let _ = weak.update(cx, |this, cx| this.run_menu_command(command, window, cx));
                });
            }
            if entry.check {
                item = item.checked(true);
            }
            popup = popup.item(item);
        }
        popup
    })
}

/// Полоса заголовков и попап открытого меню.
pub(crate) fn render(
    app: &TotalNavigator,
    window: &mut Window,
    cx: &mut Context<TotalNavigator>,
) -> AnyElement {
    let look = cx.theme();
    let background = look.background;
    let border = look.border;
    let open = app.menu_open();
    let popup = app.menu_popup();
    let blocked = window.has_active_dialog(cx);

    let mut bar = h_flex()
        .h(theme::bar_height())
        .px_1()
        .gap_0p5()
        .items_center()
        .bg(background)
        .border_b_1()
        .border_color(border);

    for menu in TopMenu::ALL {
        let is_open = open == Some(menu);
        let trigger = Button::new(("menu", menu.index()))
            .label(menu.title())
            .ghost()
            .small()
            .open(is_open)
            .disabled(blocked)
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |this, _event, window, cx| {
                    window.prevent_default();
                    cx.stop_propagation();
                    this.toggle_menu(menu, window, cx);
                }),
            )
            .on_click(cx.listener(move |this, event: &ClickEvent, window, cx| {
                if matches!(event, ClickEvent::Mouse(_)) {
                    return;
                }
                this.toggle_menu(menu, window, cx);
            }));

        let mut item = div()
            .id(("menu-item", menu.index()))
            .relative()
            .child(trigger)
            .on_hover(cx.listener(move |this, hovered: &bool, window, cx| {
                if *hovered {
                    this.menu_hovered(menu, window, cx);
                }
            }));

        if is_open && let Some(popup) = popup.clone() {
            item = item.child(deferred(
                anchored()
                    .anchor(Anchor::TopLeft)
                    .child(div().occlude().child(popup)),
            ));
        }

        bar = bar.child(item);
    }

    bar.into_any_element()
}

fn row(text: &str, shortcut: &'static str, cx: &App) -> AnyElement {
    let muted = cx.theme().muted_foreground;
    h_flex()
        .w_full()
        .items_center()
        .gap_2()
        .child(
            div()
                .flex_1()
                .min_w_0()
                .text_body()
                .child(SharedString::from(text.to_string())),
        )
        .child(
            div()
                .flex_shrink_0()
                .text_body()
                .text_color(muted)
                .child(SharedString::from(shortcut)),
        )
        .into_any_element()
}
