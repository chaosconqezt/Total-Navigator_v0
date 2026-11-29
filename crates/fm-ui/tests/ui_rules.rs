//! Жёсткие ограничения UI: единый системный шрифт и единый компактный размер.
//!
//! Тест не запускает GUI, а проверяет исходники `crates/fm-ui/src`. Любая
//! попытка задать шрифт, размер текста, произвольный size-override контрола или
//! физический размер (`px(...)` / `rems(...)`) вне `theme.rs` роняет этот тест.
//! Единственный разрешённый size-override — `.small()` из семейного крейта.

use std::fs;
use std::path::{Path, PathBuf};

/// Паттерны, запрещённые во всех исходниках `fm-ui`.
const FORBIDDEN: &[(&str, &str)] = &[
    ("font_family", "шрифт задаёт только системная тема"),
    ("font_size", "размер шрифта задаёт только системная тема"),
    ("text_size", "размер текста задаёт только theme::TextToken"),
    (
        "line_height",
        "межстрочный интервал задаёт только системная тема",
    ),
    (
        ".text_xs(",
        "иерархия текста — весом, цветом и границами, без размеров",
    ),
    (".text_sm(", "иерархия текста без размеров"),
    (".text_base(", "иерархия текста без размеров"),
    (".text_lg(", "иерархия текста без размеров"),
    (".text_xl(", "иерархия текста без размеров"),
    (".text_2xl(", "иерархия текста без размеров"),
    (".text_3xl(", "иерархия текста без размеров"),
    (".text_4xl(", "иерархия текста без размеров"),
    (".text_5xl(", "иерархия текста без размеров"),
    (".font(", "стиль текста задаёт тема, а не вьюха"),
    (
        ".xsmall(",
        "все контролы — один компактный размер: xsmall запрещён",
    ),
    (
        ".medium(",
        "все контролы — один компактный размер: medium запрещён",
    ),
    (
        ".large(",
        "все контролы — один компактный размер: large запрещён",
    ),
    (
        ".compact(",
        "все контролы — один компактный размер: произвольный size-override запрещён",
    ),
    ("px(", "физические размеры разрешены только в theme.rs"),
    ("rems(", "физические размеры разрешены только в theme.rs"),
];

/// Эти паттерны разрешены только в одном месте — `theme.rs`.
const THEME_ONLY: &[&str] = &["px(", "rems(", "text_size", "font_size"];

/// Методы, которым нельзя передавать числовой литерал.
const DIMENSION_METHODS: &[&str] = &[
    ".w(", ".h(", ".size(", ".min_w(", ".max_w(", ".min_h(", ".max_h(",
];

/// Конструкторы контролов: каждый обязан быть на семейном компактном размере.
const SIZED_CONTROLS: &[&str] = &[
    "Button::new(",
    "Checkbox::new(",
    "Input::new(",
    "Radio::new(",
    "Select::new(",
    "Tag::",
    "Textarea::new(",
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

#[test]
fn controls_use_the_family_compact_size() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    let mut files = Vec::new();
    collect_rust_files(&root, &mut files);
    let mut violations = Vec::new();

    for path in &files {
        let relative = path.strip_prefix(&root).unwrap_or(path);
        let source = fs::read_to_string(path)
            .unwrap_or_else(|error| panic!("не удалось прочитать {}: {error}", path.display()));
        let chars: Vec<char> = source.chars().collect();

        for constructor in SIZED_CONTROLS {
            for start in occurrences(&chars, constructor) {
                let methods = chain_methods(&chars, start);
                if !methods.iter().any(|method| method == "small") {
                    let line = chars[..start].iter().filter(|c| **c == '\n').count() + 1;
                    violations.push(format!(
                        "{}:{line}: `{constructor}` не пинит компактный размер (.small())",
                        relative.display()
                    ));
                }
            }
        }
    }

    assert!(
        violations.is_empty(),
        "Контролы не на семейном компактном размере:\n{}\n\n\
         Все контролы — один размер из общего крейта; произвольные size-override запрещены.",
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

/// Позиции `needle` в буфере символов.
fn occurrences(source: &[char], needle: &str) -> Vec<usize> {
    let needle: Vec<char> = needle.chars().collect();
    if needle.is_empty() || source.len() < needle.len() {
        return Vec::new();
    }
    (0..=source.len() - needle.len())
        .filter(|&start| source[start..start + needle.len()] == needle[..])
        .collect()
}

/// Имена методов builder-цепочки, начинающейся в `start`.
fn chain_methods(source: &[char], start: usize) -> Vec<String> {
    let mut index = start;
    while index < source.len() && source[index] != '(' {
        index += 1;
    }
    if index == source.len() {
        return Vec::new();
    }
    index = consume_group(source, index);

    let mut methods = Vec::new();
    loop {
        index = skip_trivia(source, index);
        if source.get(index) != Some(&'.') {
            break;
        }
        index = skip_trivia(source, index + 1);
        let begin = index;
        while index < source.len() && (source[index].is_alphanumeric() || source[index] == '_') {
            index += 1;
        }
        methods.push(source[begin..index].iter().collect());
        index = skip_trivia(source, index);
        if matches!(source.get(index), Some(&'(') | Some(&'[') | Some(&'{')) {
            index = consume_group(source, index);
        }
    }
    methods
}

/// Индекс сразу за группой, открывающейся в `open`; строки и комментарии
/// пропускаются.
fn consume_group(source: &[char], open: usize) -> usize {
    #[derive(Clone, Copy, PartialEq)]
    enum State {
        Code,
        Str,
        Char,
        LineComment,
        BlockComment,
    }

    let mut state = State::Code;
    let mut depth = 0usize;
    let mut index = open;
    while index < source.len() {
        let current = source[index];
        match state {
            State::Code => match current {
                '"' => state = State::Str,
                '\'' => {
                    let escaped = source.get(index + 1) == Some(&'\\');
                    let closes = source.get(index + 2) == Some(&'\'');
                    if escaped || closes {
                        state = State::Char;
                    }
                }
                '/' if source.get(index + 1) == Some(&'/') => {
                    state = State::LineComment;
                    index += 1;
                }
                '/' if source.get(index + 1) == Some(&'*') => {
                    state = State::BlockComment;
                    index += 1;
                }
                '(' | '[' | '{' => depth += 1,
                ')' | ']' | '}' => {
                    if depth == 0 {
                        return index + 1;
                    }
                    depth -= 1;
                    if depth == 0 {
                        return index + 1;
                    }
                }
                _ => {}
            },
            State::Str => match current {
                '\\' => index += 1,
                '"' => state = State::Code,
                _ => {}
            },
            State::Char => match current {
                '\\' => index += 1,
                '\'' => state = State::Code,
                _ => {}
            },
            State::LineComment => {
                if current == '\n' {
                    state = State::Code;
                }
            }
            State::BlockComment => {
                if current == '*' && source.get(index + 1) == Some(&'/') {
                    state = State::Code;
                    index += 1;
                }
            }
        }
        index += 1;
    }
    source.len()
}

/// Пропускает пробелы и комментарии.
fn skip_trivia(source: &[char], mut index: usize) -> usize {
    loop {
        while index < source.len() && source[index].is_whitespace() {
            index += 1;
        }
        if source.get(index) == Some(&'/') && source.get(index + 1) == Some(&'/') {
            index += 2;
            while index < source.len() && source[index] != '\n' {
                index += 1;
            }
            continue;
        }
        if source.get(index) == Some(&'/') && source.get(index + 1) == Some(&'*') {
            index += 2;
            while index + 1 < source.len() && !(source[index] == '*' && source[index + 1] == '/') {
                index += 1;
            }
            index = (index + 2).min(source.len());
            continue;
        }
        return index;
    }
}
