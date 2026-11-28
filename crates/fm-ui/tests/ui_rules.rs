//! Жёсткие ограничения UI: единый системный шрифт и единый системный размер.
//!
//! Тест не запускает GUI, а проверяет исходники `crates/fm-ui/src`. Любая
//! попытка задать шрифт, размер текста, size-override контрола или физический
//! размер (`px(...)` / `rems(...)`) вне `theme.rs` роняет этот тест.

use std::fs;
use std::path::{Path, PathBuf};

/// Паттерны, запрещённые во всех исходниках `fm-ui`.
const FORBIDDEN: &[(&str, &str)] = &[
    ("font_family", "шрифт задаёт только системная тема"),
    ("font_size", "размер шрифта задаёт только системная тема"),
    ("text_size", "размер текста задаёт только системная тема"),
    (
        "line_height",
        "межстрочный интервал задаёт только системная тема",
    ),
    (
        "text_xs(",
        "иерархия текста — весом, цветом и границами, без размеров",
    ),
    ("text_sm(", "иерархия текста без размеров"),
    ("text_lg(", "иерархия текста без размеров"),
    ("text_xl(", "иерархия текста без размеров"),
    ("text_2xl(", "иерархия текста без размеров"),
    ("text_3xl(", "иерархия текста без размеров"),
    (".font(", "стиль текста задаёт тема, а не вьюха"),
    (
        "Sizable",
        "размер контрола всегда системный: size-override запрещён",
    ),
    (
        ".xsmall(",
        "размер контрола всегда системный: xsmall запрещён",
    ),
    (
        ".small(",
        "размер контрола всегда системный: small запрещён",
    ),
    (
        ".medium(",
        "размер контрола всегда системный: medium запрещён",
    ),
    (
        ".large(",
        "размер контрола всегда системный: large запрещён",
    ),
    (".compact(", "компактный size-override контрола запрещён"),
    ("px(", "физические размеры разрешены только в theme.rs"),
    ("rems(", "физические размеры разрешены только в theme.rs"),
];

/// Эти паттерны разрешены только в одном месте — `theme.rs`.
const THEME_ONLY: &[&str] = &["px(", "rems("];

/// Методы, которым нельзя передавать числовой литерал.
const DIMENSION_METHODS: &[&str] = &[
    ".w(", ".h(", ".size(", ".min_w(", ".max_w(", ".min_h(", ".max_h(",
];

#[test]
fn ui_uses_only_system_font_and_size() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    let mut files = Vec::new();
    collect_rust_files(&root, &mut files);
    assert!(
        files.len() > 5,
        "не найдены исходники fm-ui: {}",
        root.display()
    );

    let mut violations = Vec::new();
    for path in &files {
        let relative = path.strip_prefix(&root).unwrap_or(path);
        let is_theme = relative == Path::new("theme.rs");
        let source = fs::read_to_string(path)
            .unwrap_or_else(|error| panic!("не удалось прочитать {}: {error}", path.display()));

        for (index, line) in source.lines().enumerate() {
            let line_no = index + 1;

            for &(needle, reason) in FORBIDDEN {
                if is_theme && THEME_ONLY.contains(&needle) {
                    continue;
                }
                if line.contains(needle) {
                    violations.push(format!(
                        "{}:{line_no}: `{needle}` — {reason}",
                        relative.display()
                    ));
                }
            }

            if let Some(method) = numeric_dimension(line) {
                violations.push(format!(
                    "{}:{line_no}: `{method}` с числовым литералом — размеры только из theme.rs",
                    relative.display()
                ));
            }
        }
    }

    assert!(
        violations.is_empty(),
        "Нарушения правила «только системный шрифт и системный размер»:\n{}\n\n\
         Шрифт и размеры задаёт только тема; физические размеры — только в theme.rs.",
        violations.join("\n")
    );
}

fn numeric_dimension(line: &str) -> Option<&'static str> {
    for method in DIMENSION_METHODS {
        let mut rest = line;
        while let Some(position) = rest.find(method) {
            let after = rest[position + method.len()..].trim_start();
            let first = after.chars().next();
            if matches!(first, Some(character) if character.is_ascii_digit() || character == '.') {
                return Some(*method);
            }
            rest = &rest[position + method.len()..];
        }
    }
    None
}

fn collect_rust_files(dir: &Path, files: &mut Vec<PathBuf>) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            collect_rust_files(&path, files);
        } else if path.extension().and_then(|extension| extension.to_str()) == Some("rs") {
            files.push(path);
        }
    }
}
