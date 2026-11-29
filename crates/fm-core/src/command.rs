//! Команды приложения (`Copy`, `Move`, `Delete`, `Rename`, `SwitchPane`, ...).
//!
//! Одна логическая команда описывается здесь один раз; горячие клавиши,
//! пункты меню и панель инструментов ссылаются на неё по [`Command::id`].

use crate::entry::SortKey;

/// Команда, которую может выполнить окно.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Command {
    CursorUp,
    CursorDown,
    CursorFirst,
    CursorLast,
    PageUp,
    PageDown,
    ExtendUp,
    ExtendDown,
    ExtendPageUp,
    ExtendPageDown,

    Activate,
    Leave,
    Refresh,
    Back,
    Forward,
    SwitchPane,
    DriveLeft,
    DriveRight,

    ToggleMark,
    MarkAll,
    ClearMarks,
    InvertMarks,

    NewTab,
    CloseTab,
    NextTab,
    PreviousTab,

    SortByName,
    SortBySize,
    SortByModified,
    SortByKind,

    FocusFilter,
    ClearFilter,
    ToggleHidden,

    Copy,
    Move,
    Delete,
    Rename,
    CreateDir,
    CreateFile,
    View,
    Edit,

    ShowShowcase,
    CommandPalette,
    CloseShowcase,
    Quit,
}

impl Command {
    /// Все команды; используется для поиска по идентификатору.
    pub const ALL: &[Self] = &[
        Self::CursorUp,
        Self::CursorDown,
        Self::CursorFirst,
        Self::CursorLast,
        Self::PageUp,
        Self::PageDown,
        Self::ExtendUp,
        Self::ExtendDown,
        Self::ExtendPageUp,
        Self::ExtendPageDown,
        Self::Activate,
        Self::Leave,
        Self::Refresh,
        Self::Back,
        Self::Forward,
        Self::SwitchPane,
        Self::DriveLeft,
        Self::DriveRight,
        Self::ToggleMark,
        Self::MarkAll,
        Self::ClearMarks,
        Self::InvertMarks,
        Self::NewTab,
        Self::CloseTab,
        Self::NextTab,
        Self::PreviousTab,
        Self::SortByName,
        Self::SortBySize,
        Self::SortByModified,
        Self::SortByKind,
        Self::FocusFilter,
        Self::ClearFilter,
        Self::ToggleHidden,
        Self::Copy,
        Self::Move,
        Self::Delete,
        Self::Rename,
        Self::CreateDir,
        Self::CreateFile,
        Self::View,
        Self::Edit,
        Self::ShowShowcase,
        Self::CommandPalette,
        Self::CloseShowcase,
        Self::Quit,
    ];

    /// Стабильный идентификатор для конфига и кейбиндингов.
    pub const fn id(self) -> &'static str {
        match self {
            Self::CursorUp => "cursor_up",
            Self::CursorDown => "cursor_down",
            Self::CursorFirst => "cursor_first",
            Self::CursorLast => "cursor_last",
            Self::PageUp => "page_up",
            Self::PageDown => "page_down",
            Self::ExtendUp => "extend_up",
            Self::ExtendDown => "extend_down",
            Self::ExtendPageUp => "extend_page_up",
            Self::ExtendPageDown => "extend_page_down",
            Self::Activate => "activate",
            Self::Leave => "leave",
            Self::Refresh => "refresh",
            Self::Back => "back",
            Self::Forward => "forward",
            Self::SwitchPane => "switch_pane",
            Self::DriveLeft => "drive_left",
            Self::DriveRight => "drive_right",
            Self::ToggleMark => "toggle_mark",
            Self::MarkAll => "mark_all",
            Self::ClearMarks => "clear_marks",
            Self::InvertMarks => "invert_marks",
            Self::NewTab => "new_tab",
            Self::CloseTab => "close_tab",
            Self::NextTab => "next_tab",
            Self::PreviousTab => "previous_tab",
            Self::SortByName => "sort_by_name",
            Self::SortBySize => "sort_by_size",
            Self::SortByModified => "sort_by_modified",
            Self::SortByKind => "sort_by_kind",
            Self::FocusFilter => "focus_filter",
            Self::ClearFilter => "clear_filter",
            Self::ToggleHidden => "toggle_hidden",
            Self::Copy => "copy",
            Self::Move => "move",
            Self::Delete => "delete",
            Self::Rename => "rename",
            Self::CreateDir => "create_dir",
            Self::CreateFile => "create_file",
            Self::View => "view",
            Self::Edit => "edit",
            Self::ShowShowcase => "show_showcase",
            Self::CommandPalette => "command_palette",
            Self::CloseShowcase => "close_showcase",
            Self::Quit => "quit",
        }
    }

    /// Команда по строковому идентификатору из конфига.
    pub fn from_id(id: &str) -> Option<Self> {
        Self::ALL.iter().copied().find(|command| command.id() == id)
    }

    /// Команда сортировки для кнопки/меню.
    pub const fn sort_key(self) -> Option<SortKey> {
        match self {
            Self::SortByName => Some(SortKey::Name),
            Self::SortBySize => Some(SortKey::Size),
            Self::SortByModified => Some(SortKey::Modified),
            Self::SortByKind => Some(SortKey::Kind),
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;

    #[test]
    fn command_ids_are_unique() {
        let commands = [
            Command::CursorUp,
            Command::CursorDown,
            Command::CursorFirst,
            Command::CursorLast,
            Command::PageUp,
            Command::PageDown,
            Command::ExtendUp,
            Command::ExtendDown,
            Command::ExtendPageUp,
            Command::ExtendPageDown,
            Command::Activate,
            Command::Leave,
            Command::Refresh,
            Command::Back,
            Command::Forward,
            Command::SwitchPane,
            Command::DriveLeft,
            Command::DriveRight,
            Command::ToggleMark,
            Command::MarkAll,
            Command::ClearMarks,
            Command::InvertMarks,
            Command::NewTab,
            Command::CloseTab,
            Command::NextTab,
            Command::PreviousTab,
            Command::SortByName,
            Command::SortBySize,
            Command::SortByModified,
            Command::SortByKind,
            Command::FocusFilter,
            Command::ClearFilter,
            Command::ToggleHidden,
            Command::Copy,
            Command::Move,
            Command::Delete,
            Command::Rename,
            Command::CreateDir,
            Command::CreateFile,
            Command::View,
            Command::Edit,
            Command::ShowShowcase,
            Command::CommandPalette,
            Command::CloseShowcase,
            Command::Quit,
        ];
        let unique: HashSet<&str> = commands.iter().map(|command| command.id()).collect();
        assert_eq!(unique.len(), commands.len());
    }
}
