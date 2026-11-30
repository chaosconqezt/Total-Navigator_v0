//! Данные верхнего меню: разделы, пункты, подменю и заглушки.
//!
//! Здесь живёт единственная таблица меню: что видно, в каком разделе и в каком
//! порядке. Подпись клавиши у рабочего пункта НЕ хранится здесь: её резолвит
//! [`crate::keys`] из эффективного конфига в момент открытия меню, и override
//! пользователя виден сразу. Литерал остаётся только у запланированных
//! пунктов без команды: они не исполняются, и подпись — часть их описания.
//! Вьюха `fm-ui::views::menu_bar` только рисует готовое дерево и разрешает
//! ключи подписей через i18n. Новая команда обязана либо появиться здесь,
//! либо попасть в [`NOT_IN_MENU`] с причиной — это проверяет тест
//! `fm-ui/tests/menu_rules.rs`.

use crate::command::Command;
use crate::entry::SortKey;

/// Заголовок верхнего меню.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TopMenu {
    File,
    Mark,
    Navigation,
    View,
    Tabs,
    Configuration,
    Tools,
    Roadmap,
}

impl TopMenu {
    /// Порядок заголовков в полосе меню.
    pub const ALL: [Self; 8] = [
        Self::File,
        Self::Mark,
        Self::Navigation,
        Self::View,
        Self::Tabs,
        Self::Configuration,
        Self::Tools,
        Self::Roadmap,
    ];

    pub const fn index(self) -> usize {
        match self {
            Self::File => 0,
            Self::Mark => 1,
            Self::Navigation => 2,
            Self::View => 3,
            Self::Tabs => 4,
            Self::Configuration => 5,
            Self::Tools => 6,
            Self::Roadmap => 7,
        }
    }

    /// Ключ подписи заголовка в `locales/ui.yml`.
    pub const fn title_key(self) -> &'static str {
        match self {
            Self::File => "menu.file",
            Self::Mark => "menu.mark",
            Self::Navigation => "menu.navigation",
            Self::View => "menu.view",
            Self::Tabs => "menu.tabs",
            Self::Configuration => "menu.configuration",
            Self::Tools => "menu.tools",
            Self::Roadmap => "menu.roadmap",
        }
    }
}

/// Снимок состояния панели на момент открытия меню.
///
/// Пункты строятся заново при каждом открытии, поэтому «погашено» и галочки
/// всегда описывают то, что видно в окне сейчас.
#[derive(Clone, Copy, Debug)]
pub struct MenuState {
    pub can_activate: bool,
    pub can_go_back: bool,
    pub can_go_forward: bool,
    pub can_go_up: bool,
    pub can_rename: bool,
    pub can_view: bool,
    pub can_edit: bool,
    pub can_delete: bool,
    pub can_transfer: bool,
    pub can_mark: bool,
    pub can_mark_all: bool,
    pub has_marks: bool,
    pub can_calculate: bool,
    pub can_calculate_all: bool,
    pub can_change_attributes: bool,
    pub can_quick_view: bool,
    pub tabs: usize,
    pub show_hidden: bool,
    pub branch_view: bool,
    pub thumbnails: bool,
    pub quick_view: bool,
    pub sort_key: SortKey,
    pub sort_ascending: bool,
    pub can_filter: bool,
}

impl Default for MenuState {
    fn default() -> Self {
        Self {
            can_activate: false,
            can_go_back: false,
            can_go_forward: false,
            can_go_up: false,
            can_rename: false,
            can_view: false,
            can_edit: false,
            can_delete: false,
            can_transfer: false,
            can_mark: false,
            can_mark_all: false,
            has_marks: false,
            can_calculate: false,
            can_calculate_all: false,
            can_change_attributes: false,
            can_quick_view: false,
            tabs: 1,
            show_hidden: false,
            branch_view: false,
            thumbnails: false,
            quick_view: false,
            sort_key: SortKey::Name,
            sort_ascending: true,
            can_filter: true,
        }
    }
}

/// Один пункт меню. Подпись — ключ i18n, а не готовая строка.
#[derive(Clone, Copy, Debug)]
pub struct MenuEntry {
    pub label: &'static str,
    pub command: Option<Command>,
    /// Литерал подписи клавиши. Имеет смысл только у запланированных
    /// пунктов (`command: None`): у рабочих пунктов подпись резолвит
    /// [`crate::keys::KeyShortcuts`] из эффективного конфига.
    pub planned_shortcut: &'static str,
    pub checked: bool,
    pub enabled: bool,
    /// Запланированная функция: пункт виден, погашен и помечен `✗`.
    pub planned: bool,
    /// Направление сортировки для пункта активного порядка.
    pub sort_arrow: Option<bool>,
}

#[derive(Clone, Debug)]
pub enum MenuNode {
    Entry(MenuEntry),
    Separator,
    Submenu {
        label: &'static str,
        items: Vec<MenuNode>,
    },
}

impl MenuNode {
    fn item(label: &'static str, command: Command, enabled: bool) -> Self {
        Self::Entry(MenuEntry {
            label,
            command: Some(command),
            planned_shortcut: "",
            checked: false,
            enabled,
            planned: false,
            sort_arrow: None,
        })
    }

    fn checked(label: &'static str, command: Command, enabled: bool, checked: bool) -> Self {
        Self::Entry(MenuEntry {
            label,
            command: Some(command),
            planned_shortcut: "",
            checked,
            enabled,
            planned: false,
            sort_arrow: None,
        })
    }

    fn planned(label: &'static str, shortcut: &'static str) -> Self {
        Self::Entry(MenuEntry {
            label,
            command: None,
            planned_shortcut: shortcut,
            checked: false,
            enabled: false,
            planned: true,
            sort_arrow: None,
        })
    }

    fn submenu(label: &'static str, items: Vec<MenuNode>) -> Self {
        Self::Submenu { label, items }
    }
}

/// Команды, которым меню не нужно, с причиной.
///
/// Тест полноты требует, чтобы каждая команда из [`Command::ALL`] была либо в
/// дереве меню, либо здесь: забытая команда не должна проходить молча.
pub const NOT_IN_MENU: &[(Command, &str)] = &[
    (Command::CursorUp, "движение курсора: только клавиши"),
    (Command::CursorDown, "движение курсора: только клавиши"),
    (Command::CursorFirst, "движение курсора: только клавиши"),
    (Command::CursorLast, "движение курсора: только клавиши"),
    (Command::CursorLeft, "движение курсора: только клавиши"),
    (Command::CursorRight, "движение курсора: только клавиши"),
    (Command::PageUp, "прокрутка: только клавиши"),
    (Command::PageDown, "прокрутка: только клавиши"),
    (Command::ExtendUp, "расширение выделения: только клавиши"),
    (Command::ExtendDown, "расширение выделения: только клавиши"),
    (
        Command::ExtendPageUp,
        "расширение выделения: только клавиши",
    ),
    (
        Command::ExtendPageDown,
        "расширение выделения: только клавиши",
    ),
    (Command::ClearFilter, "сброс фильтра: Esc в строке фильтра"),
    (Command::CloseShowcase, "выход из showcase: Esc"),
];

fn separator() -> MenuNode {
    MenuNode::Separator
}

/// На Unix правка атрибутов ещё не подключена: пункт остаётся видимым
/// заглушкой с `✗`, а не молча неработающим действием.
fn change_attributes_entry(state: &MenuState) -> MenuNode {
    if cfg!(target_os = "windows") {
        MenuNode::item(
            "menu.item.change_attributes",
            Command::ChangeAttributes,
            state.can_change_attributes,
        )
    } else {
        MenuNode::planned("menu.item.change_attributes", "")
    }
}

fn sort_entry(key: SortKey, label: &'static str, state: &MenuState) -> MenuNode {
    let checked = state.sort_key == key;
    let command = match key {
        SortKey::Name => Command::SortByName,
        SortKey::Size => Command::SortBySize,
        SortKey::Modified => Command::SortByModified,
        SortKey::Kind => Command::SortByKind,
    };
    let mut node = MenuNode::checked(label, command, true, checked);
    if let MenuNode::Entry(entry) = &mut node {
        entry.sort_arrow = checked.then_some(state.sort_ascending);
    }
    node
}

/// Пункты раздела меню для текущего состояния панели.
pub fn entries(menu: TopMenu, state: &MenuState) -> Vec<MenuNode> {
    match menu {
        TopMenu::File => vec![
            change_attributes_entry(state),
            MenuNode::item(
                "menu.item.show_properties",
                Command::Properties,
                state.can_rename,
            ),
            separator(),
            MenuNode::item("menu.item.rename", Command::Rename, state.can_rename),
            MenuNode::item(
                "menu.item.rename_under_cursor",
                Command::Rename,
                state.can_rename,
            ),
            MenuNode::item(
                "menu.item.mass_rename",
                Command::MassRename,
                state.can_rename,
            ),
            MenuNode::planned("menu.item.context_menu", "Shift+F10"),
            separator(),
            MenuNode::planned("menu.item.compare_by_content", ""),
            MenuNode::planned("menu.item.compare_by_internal", ""),
            MenuNode::submenu(
                "menu.submenu.edit_view",
                vec![
                    MenuNode::item("menu.item.view", Command::View, state.can_view),
                    MenuNode::item("menu.item.edit", Command::Edit, state.can_edit),
                ],
            ),
            separator(),
            MenuNode::planned("menu.item.pack", "Alt+F5"),
            MenuNode::planned("menu.item.unpack", "Alt+F9"),
            MenuNode::planned("menu.item.test_archives", "Alt+Shift+F9"),
            MenuNode::planned("menu.item.create_shortcut", "Ctrl+Shift+F5"),
            separator(),
            MenuNode::planned("menu.item.split_file", ""),
            MenuNode::planned("menu.item.combine_files", ""),
            MenuNode::planned("menu.item.encode_files", ""),
            MenuNode::planned("menu.item.decode_files", ""),
            MenuNode::planned("menu.item.checksum_create", ""),
            MenuNode::planned("menu.item.checksum_verify", ""),
            separator(),
            MenuNode::item("menu.item.quit", Command::Quit, true),
        ],
        TopMenu::Mark => vec![
            MenuNode::item("menu.item.mark_all", Command::MarkAll, state.can_mark_all),
            MenuNode::submenu(
                "menu.item.select_all_scope",
                vec![
                    MenuNode::planned("menu.item.select_all_files", ""),
                    MenuNode::planned("menu.item.select_all_folders", ""),
                ],
            ),
            MenuNode::item(
                "menu.item.clear_marks",
                Command::ClearMarks,
                state.has_marks,
            ),
            MenuNode::submenu(
                "menu.item.unselect_all_scope",
                vec![
                    MenuNode::planned("menu.item.unselect_all_files", ""),
                    MenuNode::planned("menu.item.unselect_all_folders", ""),
                ],
            ),
            separator(),
            MenuNode::item(
                "menu.item.select_by_mask",
                Command::SelectByMask,
                state.can_mark_all,
            ),
            MenuNode::item(
                "menu.item.select_by_extension",
                Command::SelectSameExtension,
                state.can_view,
            ),
            MenuNode::planned("menu.item.select_name_extension", ""),
            MenuNode::item(
                "menu.item.deselect_by_mask",
                Command::DeselectByMask,
                state.has_marks,
            ),
            MenuNode::planned("menu.item.unselect_by_extension", "Alt+Num -"),
            MenuNode::planned("menu.item.unselect_name_extension", ""),
            separator(),
            MenuNode::planned("menu.item.select_same_path", ""),
            MenuNode::planned("menu.item.unselect_same_path", ""),
            separator(),
            MenuNode::item(
                "menu.item.invert_marks",
                Command::InvertMarks,
                state.can_mark_all,
            ),
            MenuNode::submenu(
                "menu.item.invert_selection_scope",
                vec![
                    MenuNode::planned("menu.item.invert_files", ""),
                    MenuNode::planned("menu.item.invert_folders", ""),
                ],
            ),
            separator(),
            MenuNode::planned("menu.item.save_selection", ""),
            MenuNode::planned("menu.item.restore_selection", "Num /"),
            MenuNode::planned("menu.item.save_selection_unicode", ""),
            MenuNode::planned("menu.item.save_selection_ansi", ""),
            MenuNode::planned("menu.item.load_selection_file", ""),
            MenuNode::planned("menu.item.load_selection_clipboard", ""),
            separator(),
            MenuNode::planned("menu.item.compare_directories", "Shift+F2"),
            MenuNode::planned("menu.item.compare_subdirectories", ""),
            MenuNode::planned("menu.item.compare_hide_identical", ""),
        ],
        TopMenu::View => vec![
            MenuNode::planned("menu.item.advanced_settings", ""),
            separator(),
            MenuNode::planned("menu.item.brief", "Ctrl+F1"),
            MenuNode::planned("menu.item.detailed", "Ctrl+F2"),
            separator(),
            MenuNode::checked(
                "menu.item.thumbnails",
                Command::Thumbnails,
                true,
                state.thumbnails,
            ),
            separator(),
            MenuNode::item(
                "menu.item.count_all_sizes",
                Command::CalculateAllSizes,
                state.can_calculate_all,
            ),
            MenuNode::planned("menu.item.update_thumbnails", ""),
            separator(),
            MenuNode::checked(
                "menu.item.quick_view",
                Command::QuickView,
                state.can_quick_view,
                state.quick_view,
            ),
            separator(),
            sort_entry(SortKey::Name, "menu.item.sort_name", state),
            sort_entry(SortKey::Kind, "menu.item.sort_kind", state),
            sort_entry(SortKey::Modified, "menu.item.sort_modified", state),
            sort_entry(SortKey::Size, "menu.item.sort_size", state),
            MenuNode::planned("menu.item.sort_unsorted", ""),
            MenuNode::planned("menu.item.sort_reverse", ""),
            separator(),
            MenuNode::planned("menu.item.filter_all", "Ctrl+F10"),
            MenuNode::planned("menu.item.filter_programs", "Ctrl+F11"),
            MenuNode::planned("menu.item.filter_images", "Ctrl+F12"),
            MenuNode::planned("menu.item.filter_selected", ""),
            MenuNode::planned("menu.item.filter_no_subdirs", "Ctrl+B"),
            MenuNode::planned("menu.item.filter_no_subdirs_selected", "Ctrl+Shift+B"),
            MenuNode::planned("menu.item.filter_exclusion_list", ""),
            separator(),
            MenuNode::planned("menu.item.panels_stacked", ""),
            MenuNode::planned("menu.item.panel_sizes_equal", ""),
            MenuNode::planned("menu.item.hide_inactive_panel", ""),
        ],
        TopMenu::Navigation => vec![
            MenuNode::item("menu.item.back", Command::Back, state.can_go_back),
            MenuNode::item("menu.item.forward", Command::Forward, state.can_go_forward),
            separator(),
            MenuNode::item(
                "menu.item.open_under_cursor",
                Command::Activate,
                state.can_activate,
            ),
            MenuNode::item("menu.item.up", Command::Leave, state.can_go_up),
            MenuNode::planned("menu.item.root", "Ctrl+\\"),
            separator(),
            MenuNode::planned("menu.item.next_drive", ""),
            MenuNode::planned("menu.item.previous_drive", ""),
            separator(),
            MenuNode::planned("menu.item.edit_path", ""),
            separator(),
            MenuNode::planned("menu.item.sync_dirs", "Ctrl+←"),
            MenuNode::planned("menu.item.open_left", "Ctrl+→"),
            MenuNode::planned("menu.item.open_right", ""),
            MenuNode::planned("menu.item.source_target", ""),
            MenuNode::planned("menu.item.swap_active", "Ctrl+U"),
            MenuNode::planned("menu.item.swap_all", "Ctrl+Shift+U"),
            separator(),
            MenuNode::item("menu.item.refresh", Command::Refresh, true),
            MenuNode::planned("menu.item.enable_watch", ""),
        ],
        TopMenu::Roadmap => vec![
            MenuNode::checked(
                "menu.item.branch_view",
                Command::BranchView,
                true,
                state.branch_view,
            ),
            MenuNode::checked(
                "menu.item.toggle_hidden",
                Command::ToggleHidden,
                true,
                state.show_hidden,
            ),
            MenuNode::item("menu.item.filter", Command::FocusFilter, state.can_filter),
            separator(),
            MenuNode::item("menu.item.commands", Command::CommandPalette, true),
            MenuNode::item("menu.item.tokens", Command::ShowShowcase, true),
            separator(),
            MenuNode::item("menu.item.drive_left", Command::DriveLeft, true),
            MenuNode::item("menu.item.drive_right", Command::DriveRight, true),
            MenuNode::item("menu.item.switch_pane", Command::SwitchPane, true),
            separator(),
            MenuNode::item("menu.item.toggle_mark", Command::ToggleMark, state.can_mark),
            MenuNode::item(
                "menu.item.calculate_size",
                Command::CalculateSize,
                state.can_calculate,
            ),
            separator(),
            MenuNode::item("menu.item.copy", Command::Copy, state.can_transfer),
            MenuNode::item("menu.item.move", Command::Move, state.can_transfer),
            MenuNode::item("menu.item.delete", Command::Delete, state.can_delete),
            MenuNode::item("menu.item.new_folder", Command::CreateDir, true),
            MenuNode::item("menu.item.new_file", Command::CreateFile, true),
            separator(),
            MenuNode::planned("menu.item.directory_tree", ""),
            MenuNode::planned("menu.item.directory_tree_panel", ""),
            MenuNode::planned("menu.item.history", "Alt+Down"),
            MenuNode::planned("menu.item.history_no_scan", "Alt+Shift+Down"),
            MenuNode::planned("menu.item.favorites", "Ctrl+D"),
            MenuNode::planned("menu.item.file_basket", ""),
            MenuNode::planned("menu.item.recent_files", ""),
            MenuNode::planned("menu.item.extension_column", ""),
            MenuNode::planned("menu.item.tab_context_menu", ""),
            MenuNode::planned("menu.item.restore_tabs", ""),
            MenuNode::planned("menu.item.search_duplicates", ""),
            MenuNode::planned("menu.item.user_menu", ""),
            MenuNode::planned("menu.item.file_templates", ""),
            MenuNode::planned("menu.item.system_places", ""),
            MenuNode::planned("menu.item.git_plugin", ""),
            separator(),
            MenuNode::planned("menu.item.keyboard_shortcuts", ""),
            MenuNode::planned("menu.item.about", ""),
        ],
        TopMenu::Tabs => vec![
            MenuNode::item("menu.item.new_tab", Command::NewTab, true),
            MenuNode::planned("menu.item.new_tab_background", "Ctrl+Shift+T"),
            separator(),
            MenuNode::planned("menu.item.lock_tab", ""),
            MenuNode::planned("menu.item.partial_lock", ""),
            separator(),
            MenuNode::planned("menu.item.open_dir_new_tab", "Ctrl+Up"),
            MenuNode::planned("menu.item.open_dir_other", "Ctrl+Shift+Up"),
            separator(),
            MenuNode::item("menu.item.next_tab", Command::NextTab, state.tabs > 1),
            MenuNode::item(
                "menu.item.previous_tab",
                Command::PreviousTab,
                state.tabs > 1,
            ),
            separator(),
            MenuNode::item("menu.item.close_tab", Command::CloseTab, state.tabs > 1),
            MenuNode::planned("menu.item.close_all_tabs", "Ctrl+Shift+W"),
        ],
        TopMenu::Tools => vec![
            MenuNode::planned("menu.item.search_files", "Alt+F7"),
            MenuNode::planned("menu.item.synchronize_dirs", ""),
            separator(),
            MenuNode::planned("menu.item.cut_clipboard", "Ctrl+X"),
            MenuNode::planned("menu.item.copy_clipboard", "Ctrl+C"),
            MenuNode::planned("menu.item.paste_clipboard", "Ctrl+V"),
            separator(),
            MenuNode::planned("menu.item.copy_names", ""),
            MenuNode::planned("menu.item.copy_names_paths", ""),
            MenuNode::planned("menu.item.copy_names_unc", ""),
            MenuNode::planned("menu.item.copy_source_path", ""),
            MenuNode::planned("menu.item.copy_target_path", ""),
            separator(),
            MenuNode::planned("menu.item.command_line", ""),
            MenuNode::planned("menu.item.copy_path_command_line", "Ctrl+P"),
            MenuNode::planned("menu.item.clear_command_line", "Esc"),
            MenuNode::planned("menu.item.command_console", ""),
        ],
        TopMenu::Configuration => vec![MenuNode::planned("menu.item.options", "")],
    }
}

/// Все команды, на которые ссылается хоть один пункт меню.
pub fn referenced_commands() -> Vec<Command> {
    fn walk(nodes: &[MenuNode], out: &mut Vec<Command>) {
        for node in nodes {
            match node {
                MenuNode::Entry(entry) => {
                    if let Some(command) = entry.command {
                        out.push(command);
                    }
                }
                MenuNode::Separator => {}
                MenuNode::Submenu { items, .. } => walk(items, out),
            }
        }
    }

    let state = MenuState::default();
    let mut out = Vec::new();
    for menu in TopMenu::ALL {
        walk(&entries(menu, &state), &mut out);
    }
    out
}

/// Ключи подписей, использованные в меню (для проверки i18n).
pub fn label_keys() -> Vec<&'static str> {
    fn walk(nodes: &[MenuNode], out: &mut Vec<&'static str>) {
        for node in nodes {
            match node {
                MenuNode::Entry(entry) => out.push(entry.label),
                MenuNode::Separator => {}
                MenuNode::Submenu { label, items } => {
                    out.push(label);
                    walk(items, out);
                }
            }
        }
    }

    let state = MenuState::default();
    let mut out = Vec::new();
    for menu in TopMenu::ALL {
        out.push(menu.title_key());
        walk(&entries(menu, &state), &mut out);
    }
    out
}
