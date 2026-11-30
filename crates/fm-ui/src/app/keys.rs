//! Сборка кейбиндингов из конфига: строки `ctrl-t` в действия GPUI.
//!
//! Формат ключей не меняется: конфиг хранит спецификации, здесь они
//! превращаются в `KeyBinding` для контекстов окна и showcase-оверлея.

use fm_core::command::Command;
use fm_core::config::KeyBindingSpec;
use gpui_kit::KeyBinding;

use super::{
    Activate, BranchView, CalculateAllSizes, CalculateSize, ClearMarks, CloseShowcase, CloseTab,
    Copy, CreateDir, CreateFile, CursorDown, CursorFirst, CursorLast, CursorLeft, CursorRight,
    CursorUp, Delete, DeselectByMask, DriveLeft, DriveRight, Edit, ExtendDown, ExtendPageDown,
    ExtendPageUp, ExtendUp, FocusFilter, GoBack, GoForward, InvertMarks, KEY_CONTEXT_OVERLAY,
    Leave, MarkAll, MassRename, Move, NewTab, NextTab, PageDown, PageUp, PreviousTab, Properties,
    Refresh, Rename, SelectByMask, SelectSameExtension, SortByKind, SortByModified, SortByName,
    SortBySize, SwitchPane, ToggleHidden, ToggleMark, ToggleQuickView, ToggleShowcase,
    ToggleThumbnails, View,
};

/// Привязки всех команд конфига для контекста `context`.
pub(super) fn configured_bindings(
    keys: &[KeyBindingSpec],
    context: &'static str,
) -> Vec<KeyBinding> {
    let mut bindings = Vec::new();
    for spec in keys {
        let Some(command) = Command::from_id(&spec.command) else {
            continue;
        };
        for key in &spec.keys {
            if let Some(binding) = key_binding(command, key, context) {
                bindings.push(binding);
            }
        }
    }
    bindings
}

/// В режиме просмотрщика/редактора работают только команды, которые его
/// закрывают или переключают: навигация панелей выключена.
pub(super) fn configured_overlay_bindings(keys: &[KeyBindingSpec]) -> Vec<KeyBinding> {
    let mut bindings = Vec::new();
    for spec in keys {
        let Some(command) = Command::from_id(&spec.command) else {
            continue;
        };
        if !matches!(command, Command::ShowShowcase | Command::CloseShowcase) {
            continue;
        }
        for key in &spec.keys {
            if let Some(binding) = key_binding(command, key, KEY_CONTEXT_OVERLAY) {
                bindings.push(binding);
            }
        }
    }
    bindings
}

fn key_binding(command: Command, key: &str, context: &'static str) -> Option<KeyBinding> {
    // `KeyBinding::new` хранит строку нажатия как `&'static str`. Привязки
    // строятся один раз при старте, поэтому утечка ограничена размером конфига.
    let key: &'static str = Box::leak(key.to_owned().into_boxed_str());
    Some(match command {
        Command::CursorUp => KeyBinding::new(key, CursorUp, Some(context)),
        Command::CursorDown => KeyBinding::new(key, CursorDown, Some(context)),
        Command::CursorFirst => KeyBinding::new(key, CursorFirst, Some(context)),
        Command::CursorLast => KeyBinding::new(key, CursorLast, Some(context)),
        Command::CursorLeft => KeyBinding::new(key, CursorLeft, Some(context)),
        Command::CursorRight => KeyBinding::new(key, CursorRight, Some(context)),
        Command::PageUp => KeyBinding::new(key, PageUp, Some(context)),
        Command::PageDown => KeyBinding::new(key, PageDown, Some(context)),
        Command::ExtendUp => KeyBinding::new(key, ExtendUp, Some(context)),
        Command::ExtendDown => KeyBinding::new(key, ExtendDown, Some(context)),
        Command::ExtendPageUp => KeyBinding::new(key, ExtendPageUp, Some(context)),
        Command::ExtendPageDown => KeyBinding::new(key, ExtendPageDown, Some(context)),
        Command::Activate => KeyBinding::new(key, Activate, Some(context)),
        Command::Leave => KeyBinding::new(key, Leave, Some(context)),
        Command::Refresh => KeyBinding::new(key, Refresh, Some(context)),
        Command::Back => KeyBinding::new(key, GoBack, Some(context)),
        Command::Forward => KeyBinding::new(key, GoForward, Some(context)),
        Command::SwitchPane => KeyBinding::new(key, SwitchPane, Some(context)),
        Command::DriveLeft => KeyBinding::new(key, DriveLeft, Some(context)),
        Command::DriveRight => KeyBinding::new(key, DriveRight, Some(context)),
        Command::ToggleMark => KeyBinding::new(key, ToggleMark, Some(context)),
        Command::MarkAll => KeyBinding::new(key, MarkAll, Some(context)),
        Command::ClearMarks => KeyBinding::new(key, ClearMarks, Some(context)),
        Command::InvertMarks => KeyBinding::new(key, InvertMarks, Some(context)),
        Command::SelectByMask => KeyBinding::new(key, SelectByMask, Some(context)),
        Command::DeselectByMask => KeyBinding::new(key, DeselectByMask, Some(context)),
        Command::SelectSameExtension => KeyBinding::new(key, SelectSameExtension, Some(context)),
        Command::NewTab => KeyBinding::new(key, NewTab, Some(context)),
        Command::CloseTab => KeyBinding::new(key, CloseTab, Some(context)),
        Command::NextTab => KeyBinding::new(key, NextTab, Some(context)),
        Command::PreviousTab => KeyBinding::new(key, PreviousTab, Some(context)),
        Command::BranchView => KeyBinding::new(key, BranchView, Some(context)),
        Command::Thumbnails => KeyBinding::new(key, ToggleThumbnails, Some(context)),
        Command::SortByName => KeyBinding::new(key, SortByName, Some(context)),
        Command::SortBySize => KeyBinding::new(key, SortBySize, Some(context)),
        Command::SortByModified => KeyBinding::new(key, SortByModified, Some(context)),
        Command::SortByKind => KeyBinding::new(key, SortByKind, Some(context)),
        Command::FocusFilter => KeyBinding::new(key, FocusFilter, Some(context)),
        Command::ToggleHidden => KeyBinding::new(key, ToggleHidden, Some(context)),
        Command::Copy => KeyBinding::new(key, Copy, Some(context)),
        Command::Move => KeyBinding::new(key, Move, Some(context)),
        Command::Delete => KeyBinding::new(key, Delete, Some(context)),
        Command::Rename => KeyBinding::new(key, Rename, Some(context)),
        Command::MassRename => KeyBinding::new(key, MassRename, Some(context)),
        Command::CreateDir => KeyBinding::new(key, CreateDir, Some(context)),
        Command::CreateFile => KeyBinding::new(key, CreateFile, Some(context)),
        Command::View => KeyBinding::new(key, View, Some(context)),
        Command::Edit => KeyBinding::new(key, Edit, Some(context)),
        Command::Properties => KeyBinding::new(key, Properties, Some(context)),
        Command::ChangeAttributes => return None,
        Command::QuickView => KeyBinding::new(key, ToggleQuickView, Some(context)),
        Command::CalculateSize => KeyBinding::new(key, CalculateSize, Some(context)),
        Command::CalculateAllSizes => KeyBinding::new(key, CalculateAllSizes, Some(context)),
        Command::ShowShowcase => KeyBinding::new(key, ToggleShowcase, Some(context)),
        Command::CloseShowcase => KeyBinding::new(key, CloseShowcase, Some(context)),
        Command::Quit => KeyBinding::new(key, super::Quit, Some(context)),
        Command::ClearFilter => return None,
        Command::CommandPalette => KeyBinding::new(key, super::ToggleCommandPalette, Some(context)),
    })
}
