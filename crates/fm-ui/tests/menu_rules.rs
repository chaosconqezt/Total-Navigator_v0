//! Правила меню: полнота реестра команд и живые ключи подписей.
//!
//! Тест не рендерит GUI, а проверяет данные `fm_core::menu`:
//! - каждая команда из `Command::ALL` либо есть в меню, либо в `NOT_IN_MENU`
//!   с причиной;
//! - каждый ключ подписи существует в `locales/ui.yml` хотя бы в одном языке.
//!
//! Полнота перевода не проверяется: до релиза pre-alpha отсутствующая строка —
//! долг, а вот несуществующий ключ показал бы в меню сырой `menu.item.*`.

use std::collections::HashSet;
use std::path::Path;

use fm_core::command::Command;
use fm_core::keys::{KeyShortcuts, format_binding, menu_shortcut};
use fm_core::menu::{self, MenuNode, MenuState, TopMenu};

#[test]
fn every_command_is_in_the_menu_or_explained() {
    let referenced: HashSet<Command> = fm_core::menu::referenced_commands().into_iter().collect();
    let exempt: HashSet<Command> = fm_core::menu::NOT_IN_MENU.iter().map(|(c, _)| *c).collect();

    assert_eq!(
        exempt.len(),
        fm_core::menu::NOT_IN_MENU.len(),
        "NOT_IN_MENU содержит повтор"
    );

    for (command, reason) in fm_core::menu::NOT_IN_MENU {
        assert!(
            !reason.trim().is_empty(),
            "у {} нет причины отсутствия в меню",
            command.id()
        );
    }

    for command in Command::ALL {
        assert!(
            referenced.contains(command) || exempt.contains(command),
            "команда {} не попала ни в меню, ни в NOT_IN_MENU",
            command.id()
        );
        assert!(
            !(referenced.contains(command) && exempt.contains(command)),
            "команда {} одновременно в меню и в NOT_IN_MENU",
            command.id()
        );
    }
}

#[test]
fn menu_labels_have_translation_keys() {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("locales/ui.yml");
    let yaml = std::fs::read_to_string(&path)
        .unwrap_or_else(|error| panic!("не удалось прочитать {}: {error}", path.display()));
    let keys = yaml_keys(&yaml);

    let mut missing: Vec<&str> = fm_core::menu::label_keys()
        .into_iter()
        .filter(|key| !keys.contains(*key))
        .collect();
    missing.sort_unstable();
    missing.dedup();

    assert!(
        missing.is_empty(),
        "в {} нет ключей подписей меню: {missing:?}",
        path.display()
    );

    // Строка вне дерева меню, но её тоже разрешает вьюха.
    assert!(
        keys.contains("menu.planned"),
        "пропал ключ подсказки запланированных пунктов menu.planned"
    );
}

#[test]
fn menu_commands_have_no_literal_shortcut() {
    // У рабочего пункта подпись живёт не в таблице меню, а в эффективной
    // карте клавиш. Литерал разрешён только запланированным пунктам без
    // команды — они не исполняются, подпись — часть их описания.
    for (menu, entry) in all_entries() {
        if entry.command.is_some() {
            assert!(
                entry.planned_shortcut.is_empty(),
                "у пункта {menu:?}/{} с командой остался литерал подписи {:?}",
                entry.label,
                entry.planned_shortcut
            );
        }
    }
}

#[test]
fn menu_shortcuts_come_from_the_effective_keymap_by_one_rule() {
    // Подпись пункта = первая (primary) привязка из эффективного конфига,
    // отформатированная единым форматтером. Пункт без привязки показывает
    // пустую подпись, а не выдуманную.
    let specs = fm_core::config::default_bindings();
    let shortcuts = KeyShortcuts::from_specs(&specs);

    for (_, entry) in all_entries() {
        let Some(command) = entry.command else {
            continue;
        };
        let effective: Vec<String> = specs
            .iter()
            .find(|spec| spec.command == command.id())
            .map(|spec| spec.keys.clone())
            .unwrap_or_default();

        let shown = shortcuts.shortcut(command);
        if effective.is_empty() {
            assert_eq!(
                shown,
                "",
                "у {} нет привязки, но меню показывает {:?}",
                command.id(),
                shown
            );
        } else {
            assert!(
                effective.iter().any(|key| format_binding(key) == shown),
                "подпись {:?} команды {} не входит в её эффективные привязки {:?}",
                shown,
                command.id(),
                effective
            );
            assert_eq!(
                shown,
                menu_shortcut(&effective),
                "подпись команды {} выбрана не по правилу «первая привязка»",
                command.id()
            );
        }
    }

    // Известные команды без привязки: их пункты остаются без подписи.
    for unbound in [
        Command::ChangeAttributes,
        Command::SelectByMask,
        Command::DeselectByMask,
    ] {
        assert_eq!(
            shortcuts.shortcut(unbound),
            "",
            "{} не должен иметь подписи",
            unbound.id()
        );
    }
}

/// Все пункты дерева меню с их разделами.
fn all_entries() -> Vec<(TopMenu, fm_core::menu::MenuEntry)> {
    fn walk(menu: TopMenu, nodes: &[MenuNode], out: &mut Vec<(TopMenu, fm_core::menu::MenuEntry)>) {
        for node in nodes {
            match node {
                MenuNode::Entry(entry) => out.push((menu, *entry)),
                MenuNode::Separator => {}
                MenuNode::Submenu { items, .. } => walk(menu, items, out),
            }
        }
    }

    let state = MenuState::default();
    let mut out = Vec::new();
    for menu in TopMenu::ALL {
        walk(menu, &menu::entries(menu, &state), &mut out);
    }
    out
}

/// Дерево ключей YAML по отступам: нужны только пути, а не значения.
fn yaml_keys(yaml: &str) -> HashSet<String> {
    let mut stack: Vec<(usize, String)> = Vec::new();
    let mut keys = HashSet::new();

    for line in yaml.lines() {
        let line = line.trim_end();
        let content = line.trim_start();
        if content.is_empty() || content.starts_with('#') || content.starts_with('-') {
            continue;
        }
        let indent = line.len() - content.len();
        let Some((name, value)) = content.split_once(':') else {
            continue;
        };
        let name = name.trim();
        if name.is_empty() {
            continue;
        }

        while stack.last().is_some_and(|(level, _)| *level >= indent) {
            stack.pop();
        }

        let path = stack
            .iter()
            .map(|(_, part)| part.as_str())
            .chain([name])
            .collect::<Vec<_>>()
            .join(".");
        keys.insert(path);

        if value.trim().is_empty() {
            stack.push((indent, name.to_string()));
        }
    }

    keys
}
