//! Единый источник подписей клавиш: конфиг → подпись для меню, палитры и F1.
//!
//! Формат ключей в конфиге не меняется (`ctrl-shift-f1`, `pageup`, `ctrl-+`,
//! `*`). Здесь ключ превращается в человекочитаемую подпись по одному
//! правилу: **показывается первая привязка списка** — она же primary.
//! Если привязок нет, подпись пустая; выдуманных подписей не бывает.
//!
//! Стиль подписи зеркалит реестр `docs/INDEX.md`: `ctrl-+` показывается как
//! `Ctrl+Num +`, `*` — как `Num *`, `pageup` — как `PageUp`. Это правило
//! отображения, а не часть биндинга: сами строки конфига не переименованы.

use std::collections::HashMap;

use crate::command::Command;
use crate::config::KeyBindingSpec;

/// Модификаторы в порядке, в котором они записаны в ключе.
const MODIFIERS: &[(&str, &str)] = &[
    ("ctrl-", "Ctrl"),
    ("shift-", "Shift"),
    ("alt-", "Alt"),
    ("cmd-", "Cmd"),
    ("win-", "Win"),
];

/// Подпись одной клавиши конфига: `ctrl-shift-f1` → `Ctrl+Shift+F1`.
///
/// Неизвестная клавиша не выдумывается: она возвращается как есть, чтобы
/// подпись врала меньше, чем потерянная клавиша.
pub fn format_binding(key: &str) -> String {
    let mut rest = key;
    let mut parts: Vec<&str> = Vec::new();
    while let Some((prefix, label)) = leading_modifier(rest) {
        parts.push(label);
        rest = &rest[prefix.len()..];
    }
    parts.push(key_label(rest));
    parts.join("+")
}

/// Первая привязка из списка, отформатированная для показа.
///
/// Единственное правило выбора для меню, палитры и будущего F1: у команды
/// несколько клавиш — показывается первая (primary). Пустой список даёт
/// пустую подпись.
pub fn menu_shortcut(keys: &[String]) -> String {
    keys.first()
        .map(|key| format_binding(key))
        .unwrap_or_default()
}

/// Готовые подписи по командам: строится один раз из эффективного конфига.
#[derive(Clone)]
pub struct KeyShortcuts {
    map: HashMap<Command, String>,
}

impl KeyShortcuts {
    /// Собирает подписи из спецификаций конфига (дефолт + overrides).
    pub fn from_specs(specs: &[KeyBindingSpec]) -> Self {
        let map = specs
            .iter()
            .filter_map(|spec| {
                let command = Command::from_id(&spec.command)?;
                Some((command, menu_shortcut(&spec.keys)))
            })
            .collect();
        Self { map }
    }

    /// Подпись команды или пустая строка, если привязки нет.
    pub fn shortcut(&self, command: Command) -> String {
        self.map.get(&command).cloned().unwrap_or_default()
    }
}

/// Какой модификатор стоит в начале ключа.
fn leading_modifier(key: &str) -> Option<(&'static str, &'static str)> {
    MODIFIERS
        .iter()
        .find(|(prefix, _)| key.starts_with(prefix))
        .map(|(prefix, label)| (*prefix, *label))
}

/// Подпись клавиши без модификаторов.
fn key_label(key: &str) -> &str {
    match key {
        // В стиле Total Commander и реестра `docs/INDEX.md`: знаки
        // показываются как клавиши цифровой панели.
        "+" => "Num +",
        "-" => "Num -",
        "*" => "Num *",
        "/" => "Num /",
        "escape" => "Esc",
        "pageup" => "PageUp",
        "pagedown" => "PageDown",
        "up" => "Up",
        "down" => "Down",
        "left" => "Left",
        "right" => "Right",
        "space" => "Space",
        "enter" => "Enter",
        "tab" => "Tab",
        "backspace" => "Backspace",
        "insert" => "Insert",
        "delete" => "Delete",
        "home" => "Home",
        "end" => "End",
        _ => {
            if let Some((_, label)) = F_KEYS.iter().find(|(name, _)| *name == key) {
                return label;
            }
            if key.len() == 1 {
                // Буква или цифра: однобуквенные ключи показываем заглавными.
                return short_upper(key);
            }
            key
        }
    }
}

/// Функциональные клавиши: в конфиге строчными, в подписи заглавными.
const F_KEYS: &[(&str, &str)] = &[
    ("f1", "F1"),
    ("f2", "F2"),
    ("f3", "F3"),
    ("f4", "F4"),
    ("f5", "F5"),
    ("f6", "F6"),
    ("f7", "F7"),
    ("f8", "F8"),
    ("f9", "F9"),
    ("f10", "F10"),
    ("f11", "F11"),
    ("f12", "F12"),
    ("f13", "F13"),
    ("f14", "F14"),
    ("f15", "F15"),
    ("f16", "F16"),
    ("f17", "F17"),
    ("f18", "F18"),
    ("f19", "F19"),
    ("f20", "F20"),
    ("f21", "F21"),
    ("f22", "F22"),
    ("f23", "F23"),
    ("f24", "F24"),
];

/// Однобуквенный ключ как заглавная буква; для не-буквы — как есть.
fn short_upper(key: &str) -> &str {
    match key {
        "a" => "A",
        "b" => "B",
        "c" => "C",
        "d" => "D",
        "e" => "E",
        "f" => "F",
        "g" => "G",
        "h" => "H",
        "i" => "I",
        "j" => "J",
        "k" => "K",
        "l" => "L",
        "m" => "M",
        "n" => "N",
        "o" => "O",
        "p" => "P",
        "q" => "Q",
        "r" => "R",
        "s" => "S",
        "t" => "T",
        "u" => "U",
        "v" => "V",
        "w" => "W",
        "x" => "X",
        "y" => "Y",
        "z" => "Z",
        other => other,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn formats_the_main_window_defaults() {
        assert_eq!(format_binding("ctrl-shift-f1"), "Ctrl+Shift+F1");
        assert_eq!(format_binding("alt-enter"), "Alt+Enter");
        assert_eq!(format_binding("pageup"), "PageUp");
        assert_eq!(format_binding("pagedown"), "PageDown");
        assert_eq!(format_binding("alt-left"), "Alt+Left");
        assert_eq!(format_binding("ctrl-shift-tab"), "Ctrl+Shift+Tab");
        assert_eq!(format_binding("ctrl-i"), "Ctrl+I");
        assert_eq!(format_binding("f12"), "F12");
        assert_eq!(format_binding("space"), "Space");
        assert_eq!(format_binding("insert"), "Insert");
        assert_eq!(format_binding("backspace"), "Backspace");
        assert_eq!(format_binding("enter"), "Enter");
        assert_eq!(format_binding("escape"), "Esc");
        assert_eq!(format_binding("tab"), "Tab");
    }

    #[test]
    fn numeric_panel_signs_keep_the_tc_style() {
        // `ctrl--` — это минус, но показывается как клавиша цифровой панели,
        // как в реестре `docs/INDEX.md`.
        assert_eq!(format_binding("ctrl--"), "Ctrl+Num -");
        assert_eq!(format_binding("ctrl-+"), "Ctrl+Num +");
        assert_eq!(format_binding("*"), "Num *");
        assert_eq!(format_binding("alt-+"), "Alt+Num +");
    }

    #[test]
    fn unknown_keys_pass_through_instead_of_being_invented() {
        assert_eq!(format_binding("ctrl-numpad-add"), "Ctrl+numpad-add");
        assert_eq!(format_binding("ctrl-="), "Ctrl+=");
    }

    #[test]
    fn menu_shortcut_takes_the_first_binding_only() {
        let keys = vec!["ctrl-a".to_string(), "ctrl-+".to_string()];
        assert_eq!(menu_shortcut(&keys), "Ctrl+A");
        assert_eq!(menu_shortcut(&[]), "");
    }

    #[test]
    fn resolver_follows_overrides_and_hides_unbound_commands() {
        let overridden = [KeyBindingSpec {
            command: Command::MarkAll.id().to_string(),
            keys: vec!["ctrl-b".to_string()],
        }];
        let shortcuts = KeyShortcuts::from_specs(&overridden);
        assert_eq!(shortcuts.shortcut(Command::MarkAll), "Ctrl+B");
        assert_eq!(shortcuts.shortcut(Command::SelectByMask), "");
    }

    #[test]
    fn default_menu_shortcuts_match_the_canonical_labels() {
        let shortcuts = KeyShortcuts::from_specs(&crate::config::default_bindings());
        assert_eq!(shortcuts.shortcut(Command::MarkAll), "Ctrl+A");
        assert_eq!(shortcuts.shortcut(Command::ClearMarks), "Ctrl+Shift+A");
        assert_eq!(shortcuts.shortcut(Command::InvertMarks), "Ctrl+I");
        assert_eq!(shortcuts.shortcut(Command::Rename), "F2");
        assert_eq!(shortcuts.shortcut(Command::Activate), "Enter");
        assert_eq!(shortcuts.shortcut(Command::Leave), "Backspace");
        assert_eq!(shortcuts.shortcut(Command::Quit), "Ctrl+Shift+Q");
        assert_eq!(shortcuts.shortcut(Command::SortByName), "Ctrl+1");
        assert_eq!(shortcuts.shortcut(Command::SortByKind), "Ctrl+2");
        assert_eq!(shortcuts.shortcut(Command::SortByModified), "Ctrl+3");
        assert_eq!(shortcuts.shortcut(Command::SortBySize), "Ctrl+4");
        assert_eq!(shortcuts.shortcut(Command::CommandPalette), "Ctrl+K");
        assert_eq!(shortcuts.shortcut(Command::CalculateSize), "Space");
        assert_eq!(
            shortcuts.shortcut(Command::CalculateAllSizes),
            "Alt+Shift+Enter"
        );
        assert_eq!(shortcuts.shortcut(Command::QuickView), "Ctrl+Q");
        // Без привязки подписи нет — и это тоже часть правила.
        assert_eq!(shortcuts.shortcut(Command::ChangeAttributes), "");
        assert_eq!(shortcuts.shortcut(Command::SelectByMask), "");
        assert_eq!(shortcuts.shortcut(Command::DeselectByMask), "");
    }
}
