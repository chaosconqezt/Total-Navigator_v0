//! Классификация и окраска строк для просмотрщика.
//!
//! Модель не знает про GPUI: она отдаёт «тон» строки (уровень лога, вид
//! diff-строки) и разобранные ANSI-фрагменты. Один классификатор закрывает
//! уровни логов, `.diff` и ANSI, чтобы несколько регулярок не спорили за
//! одну строку. Цвета выбирает UI из ролей темы.

/// Уровень записи в логе.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LogLevel {
    Error,
    Warn,
    Info,
    Debug,
    Trace,
}

impl LogLevel {
    /// Ошибки и предупреждения — то, между чем прыгает F3.
    pub fn is_problem(self) -> bool {
        matches!(self, Self::Error | Self::Warn)
    }

    fn rank(self) -> u8 {
        match self {
            Self::Error => 4,
            Self::Warn => 3,
            Self::Info => 2,
            Self::Debug => 1,
            Self::Trace => 0,
        }
    }
}

/// Вид строки в unified diff.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DiffKind {
    /// Заголовки файлов, `diff --git`, `index`, служебные пометки.
    Meta,
    /// Начало блока изменений `@@`.
    Hunk,
    Add,
    Remove,
}

/// Тон строки для подсветки.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LineClass {
    Plain,
    Log(LogLevel),
    Diff(DiffKind),
}

/// Классифицирует строку. В diff-файле приоритет у diff-разметки, иначе
/// строка `+ERROR` осталась бы и добавлением, и ошибкой.
pub fn classify(text: &str, diff: bool) -> LineClass {
    if diff && let Some(kind) = diff_kind(text) {
        return LineClass::Diff(kind);
    }
    match log_level(text) {
        Some(level) => LineClass::Log(level),
        None => LineClass::Plain,
    }
}

/// Ищет уровень лога без регулярных выражений и без ложных срабатываний
/// на обычной прозе: `ERROR` и `WARN` в верхнем регистре, `[error]`,
/// `level=warn`, а также `Error:` в начале строки.
pub fn log_level(text: &str) -> Option<LogLevel> {
    let mut best: Option<LogLevel> = None;
    let mut index = 0;

    while index < text.len() {
        let byte = text.as_bytes()[index];
        if byte.is_ascii_alphanumeric() || byte == b'_' {
            let start = index;
            while index < text.len() {
                let byte = text.as_bytes()[index];
                if byte.is_ascii_alphanumeric() || byte == b'_' {
                    index += 1;
                } else {
                    break;
                }
            }
            let token = &text[start..index];
            if let Some(level) = token_level(text, start, index, token)
                && best.is_none_or(|current| level.rank() > current.rank())
            {
                best = Some(level);
            }
        } else {
            index += 1;
        }
    }

    best
}

fn token_level(text: &str, start: usize, end: usize, token: &str) -> Option<LogLevel> {
    let upper = token
        .bytes()
        .all(|byte| byte.is_ascii_uppercase() || byte.is_ascii_digit() || byte == b'_');
    if upper && let Some(level) = level_from_name(token) {
        return Some(level);
    }

    let previous = text[..start].chars().next_back();
    let next = text[end..].chars().next();
    let line_start = text[..start].trim().is_empty();

    if token.bytes().all(|byte| !byte.is_ascii_uppercase()) {
        if matches!((previous, next), (Some('['), Some(']'))) {
            return level_from_name(token);
        }
        if text[..start].ends_with("level=") || text[..start].ends_with("severity=") {
            return level_from_name(token);
        }
        if line_start && next == Some(':') {
            return level_from_name(token);
        }
    }

    if line_start
        && next == Some(':')
        && token
            .chars()
            .next()
            .is_some_and(|character| character.is_ascii_uppercase())
        && token
            .chars()
            .skip(1)
            .all(|character| character.is_ascii_lowercase())
    {
        return level_from_name(token);
    }

    None
}

fn level_from_name(token: &str) -> Option<LogLevel> {
    match token.to_ascii_uppercase().as_str() {
        "ERROR" | "ERR" | "FATAL" | "CRITICAL" | "CRIT" | "PANIC" | "SEVERE" => {
            Some(LogLevel::Error)
        }
        "WARN" | "WARNING" => Some(LogLevel::Warn),
        "INFO" | "NOTICE" => Some(LogLevel::Info),
        "DEBUG" | "DBG" => Some(LogLevel::Debug),
        "TRACE" => Some(LogLevel::Trace),
        _ => None,
    }
}

fn diff_kind(text: &str) -> Option<DiffKind> {
    let text = text.trim_end();
    const META_PREFIXES: [&str; 9] = [
        "diff --git",
        "index ",
        "new file mode",
        "deleted file mode",
        "old mode",
        "new mode",
        "similarity index",
        "rename from",
        "rename to",
    ];
    if META_PREFIXES.iter().any(|prefix| text.starts_with(prefix))
        || text.starts_with("--- ")
        || text.starts_with("+++ ")
        || text.starts_with("\\ No newline")
    {
        return Some(DiffKind::Meta);
    }
    if text.starts_with("@@") {
        return Some(DiffKind::Hunk);
    }
    if text.starts_with('+') {
        return Some(DiffKind::Add);
    }
    if text.starts_with('-') {
        return Some(DiffKind::Remove);
    }
    None
}

/// Базовые цвета ANSI. Точные оттенки берутся из ролей темы в UI.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AnsiColor {
    Black,
    Red,
    Green,
    Yellow,
    Blue,
    Magenta,
    Cyan,
    White,
    BrightBlack,
    BrightRed,
    BrightGreen,
    BrightYellow,
    BrightBlue,
    BrightMagenta,
    BrightCyan,
    BrightWhite,
}

/// Стиль одного фрагмента ANSI-строки.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct AnsiStyle {
    pub color: Option<AnsiColor>,
    pub bold: bool,
    pub underline: bool,
}

/// Фрагмент строки с одинаковым ANSI-стилем.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AnsiSpan {
    pub text: String,
    pub style: AnsiStyle,
}

/// Есть ли в строке управляющие последовательности ANSI.
pub fn has_ansi(text: &str) -> bool {
    text.as_bytes().contains(&0x1b)
}

/// Убирает ANSI-последовательности, сохраняя только текст.
pub fn strip_ansi(text: &str) -> String {
    if !has_ansi(text) {
        return text.to_string();
    }
    let mut stripped = String::with_capacity(text.len());
    let mut characters = text.chars().peekable();
    while let Some(character) = characters.next() {
        if character == '\x1b' {
            skip_escape(&mut characters);
        } else {
            stripped.push(character);
        }
    }
    stripped
}

/// Разбирает строку на фрагменты с цветом и начертанием.
///
/// Поддерживаются SGR-коды 0/1/4/22 и 16 базовых цветов (30–37, 90–97,
/// 39). Расширенные цвета (256 цветов и truecolor) сводятся к ближайшему
/// базовому: точный оттенок — данные файла, но рисуется он ролями темы.
/// Остальные последовательности вырезаются, чтобы управляющие байты
/// не попадали в кадр. Пустые фрагменты не создаются, соседние фрагменты
/// с одинаковым стилем склеиваются.
pub fn parse_ansi(text: &str) -> Vec<AnsiSpan> {
    let mut spans = Vec::new();
    let mut buffer = String::new();
    let mut style = AnsiStyle::default();
    let mut characters = text.chars().peekable();

    while let Some(character) = characters.next() {
        if character != '\x1b' {
            buffer.push(character);
            continue;
        }

        let mut params = None;
        if characters.peek() == Some(&'[') {
            characters.next();
            let mut sequence = String::new();
            let mut final_byte = None;
            for character in characters.by_ref() {
                if ('\x40'..='\x7e').contains(&character) {
                    final_byte = Some(character);
                    break;
                }
                sequence.push(character);
            }
            if final_byte == Some('m') {
                params = Some(sequence);
            }
        } else {
            skip_escape(&mut characters);
        }

        push_span(&mut spans, &mut buffer, style);
        if let Some(params) = params {
            apply_sgr(&mut style, &params);
        }
    }

    push_span(&mut spans, &mut buffer, style);
    spans
}

fn push_span(spans: &mut Vec<AnsiSpan>, buffer: &mut String, style: AnsiStyle) {
    if buffer.is_empty() {
        return;
    }
    let text = std::mem::take(buffer);
    if let Some(last) = spans.last_mut()
        && last.style == style
    {
        last.text.push_str(&text);
        return;
    }
    spans.push(AnsiSpan { text, style });
}

/// Пропускает escape-последовательность после `ESC`.
///
/// CSI завершается финальным байтом `0x40..=0x7e`. Строковые управления
/// (OSC `]`, DCS `P`, SOS `X`, PM `^`, APC `_`) заканчиваются `BEL` или
/// `ST` (`ESC \`), а не финальным байтом: без этого остаток заголовка
/// терминала попадал бы в текст строки и в результаты поиска.
fn skip_escape(characters: &mut std::iter::Peekable<std::str::Chars<'_>>) {
    match characters.peek() {
        Some('[') => {
            characters.next();
            for character in characters.by_ref() {
                if ('\x40'..='\x7e').contains(&character) {
                    break;
                }
            }
        }
        Some(']' | 'P' | 'X' | '^' | '_') => {
            characters.next();
            skip_string(characters);
        }
        Some(_) => {
            characters.next();
        }
        None => {}
    }
}

/// Пропускает полезную нагрузку строкового управления до `BEL` или `ST`.
fn skip_string(characters: &mut std::iter::Peekable<std::str::Chars<'_>>) {
    while let Some(character) = characters.next() {
        if character == '\x07' {
            break;
        }
        if character == '\x1b' {
            if characters.peek() == Some(&'\\') {
                characters.next();
            }
            break;
        }
    }
}

fn apply_sgr(style: &mut AnsiStyle, params: &str) {
    let values: Vec<u16> = params
        .split(';')
        .map(|value| value.parse().unwrap_or(0))
        .collect();
    let values = if values.is_empty() { vec![0] } else { values };

    let mut index = 0;
    while index < values.len() {
        match values[index] {
            0 => *style = AnsiStyle::default(),
            1 => style.bold = true,
            4 => style.underline = true,
            22 => style.bold = false,
            24 => style.underline = false,
            30 => style.color = Some(AnsiColor::Black),
            31 => style.color = Some(AnsiColor::Red),
            32 => style.color = Some(AnsiColor::Green),
            33 => style.color = Some(AnsiColor::Yellow),
            34 => style.color = Some(AnsiColor::Blue),
            35 => style.color = Some(AnsiColor::Magenta),
            36 => style.color = Some(AnsiColor::Cyan),
            37 => style.color = Some(AnsiColor::White),
            39 => style.color = None,
            90 => style.color = Some(AnsiColor::BrightBlack),
            91 => style.color = Some(AnsiColor::BrightRed),
            92 => style.color = Some(AnsiColor::BrightGreen),
            93 => style.color = Some(AnsiColor::BrightYellow),
            94 => style.color = Some(AnsiColor::BrightBlue),
            95 => style.color = Some(AnsiColor::BrightMagenta),
            96 => style.color = Some(AnsiColor::BrightCyan),
            97 => style.color = Some(AnsiColor::BrightWhite),
            // 38/48 — расширенный цвет. Точный оттенок вне ролей темы,
            // поэтому он сводится к ближайшему базовому, а не проглатывается:
            // иначе цвет исчезает и строка выглядит сброшенной.
            38 => {
                if let Some(color) = extended_color(&values, &mut index) {
                    style.color = Some(color);
                }
            }
            48 => skip_extended(&values, &mut index),
            _ => {}
        }
        index += 1;
    }
}

/// Разбирает хвост `38;5;n` / `38;2;r;g;b` и двигает курсор за параметры.
fn extended_color(values: &[u16], index: &mut usize) -> Option<AnsiColor> {
    let base = *index;
    match values.get(base + 1) {
        Some(5) => {
            let color = values.get(base + 2).map(|value| ansi_from_index(*value));
            *index += 2;
            color
        }
        Some(2) => {
            let color = (|| {
                let red = u8::try_from(*values.get(base + 2)?).ok()?;
                let green = u8::try_from(*values.get(base + 3)?).ok()?;
                let blue = u8::try_from(*values.get(base + 4)?).ok()?;
                Some(nearest_ansi(red, green, blue))
            })();
            *index += 4;
            color
        }
        _ => None,
    }
}

/// Проглатывает параметры `48;5;n` / `48;2;r;g;b`: фон фрагмента не
/// поддерживается, но текст после последовательности остаётся.
fn skip_extended(values: &[u16], index: &mut usize) {
    match values.get(*index + 1) {
        Some(5) => *index += 2,
        Some(2) => *index += 4,
        _ => {}
    }
}

/// Базовые цвета в xterm-приближении: нужны только для сведения 256 цветов
/// и truecolor к тому, что умеет рисовать тема.
const BASE_COLORS: [AnsiColor; 16] = [
    AnsiColor::Black,
    AnsiColor::Red,
    AnsiColor::Green,
    AnsiColor::Yellow,
    AnsiColor::Blue,
    AnsiColor::Magenta,
    AnsiColor::Cyan,
    AnsiColor::White,
    AnsiColor::BrightBlack,
    AnsiColor::BrightRed,
    AnsiColor::BrightGreen,
    AnsiColor::BrightYellow,
    AnsiColor::BrightBlue,
    AnsiColor::BrightMagenta,
    AnsiColor::BrightCyan,
    AnsiColor::BrightWhite,
];

const BASE_RGB: [(u8, u8, u8); 16] = [
    (0, 0, 0),
    (205, 0, 0),
    (0, 205, 0),
    (205, 205, 0),
    (0, 0, 238),
    (205, 0, 205),
    (0, 205, 205),
    (229, 229, 229),
    (127, 127, 127),
    (255, 0, 0),
    (0, 255, 0),
    (255, 255, 0),
    (92, 92, 255),
    (255, 0, 255),
    (0, 255, 255),
    (255, 255, 255),
];

/// Цвет по индексу xterm-палитры: 16 базовых, куб 6×6×6 и серая шкала.
fn ansi_from_index(index: u16) -> AnsiColor {
    let index = index.min(255);
    if index < 16 {
        return BASE_COLORS[usize::from(index)];
    }
    if index < 232 {
        const LEVELS: [u8; 6] = [0, 95, 135, 175, 215, 255];
        let cube = index - 16;
        let red = LEVELS[usize::from(cube / 36) % 6];
        let green = LEVELS[usize::from(cube / 6) % 6];
        let blue = LEVELS[usize::from(cube % 6)];
        return nearest_ansi(red, green, blue);
    }
    let level = 8 + (index - 232) * 10;
    nearest_ansi(level as u8, level as u8, level as u8)
}

/// Ближайший базовый цвет по евклидову расстоянию в RGB.
fn nearest_ansi(red: u8, green: u8, blue: u8) -> AnsiColor {
    let mut best = AnsiColor::White;
    let mut best_distance = u32::MAX;
    for (position, (base_red, base_green, base_blue)) in BASE_RGB.iter().enumerate() {
        let dr = i32::from(red) - i32::from(*base_red);
        let dg = i32::from(green) - i32::from(*base_green);
        let db = i32::from(blue) - i32::from(*base_blue);
        let distance = (dr * dr + dg * dg + db * db) as u32;
        if distance < best_distance {
            best_distance = distance;
            best = BASE_COLORS[position];
        }
    }
    best
}

#[cfg(test)]
mod tests {
    use super::{
        AnsiColor, AnsiSpan, AnsiStyle, DiffKind, LineClass, LogLevel, classify, log_level,
        parse_ansi, strip_ansi,
    };

    #[test]
    fn detects_uppercase_log_levels_without_matching_words() {
        assert_eq!(
            log_level("2026-11-29T10:00:00Z ERROR boom"),
            Some(LogLevel::Error)
        );
        assert_eq!(log_level("[WARN] disk almost full"), Some(LogLevel::Warn));
        assert_eq!(log_level("INFO ready"), Some(LogLevel::Info));
        assert_eq!(log_level("the errors are listed below"), None);
        assert_eq!(log_level("no information here"), None);
    }

    #[test]
    fn detects_bracketed_and_attached_lowercase_levels() {
        assert_eq!(
            log_level("2026-01-01 [error] failed"),
            Some(LogLevel::Error)
        );
        assert_eq!(log_level("level=warn retrying"), Some(LogLevel::Warn));
        assert_eq!(log_level("Error: cannot open"), Some(LogLevel::Error));
    }

    #[test]
    fn highest_severity_wins() {
        assert_eq!(
            log_level("INFO request failed with ERROR"),
            Some(LogLevel::Error)
        );
    }

    #[test]
    fn diff_mode_keeps_headers_apart_from_added_lines() {
        assert_eq!(
            classify("+++ b/src/main.rs", true),
            LineClass::Diff(DiffKind::Meta)
        );
        assert_eq!(
            classify("--- a/src/main.rs", true),
            LineClass::Diff(DiffKind::Meta)
        );
        assert_eq!(
            classify("@@ -1,2 +1,3 @@", true),
            LineClass::Diff(DiffKind::Hunk)
        );
        assert_eq!(
            classify("+ERROR added", true),
            LineClass::Diff(DiffKind::Add)
        );
        assert_eq!(
            classify("-ERROR removed", true),
            LineClass::Diff(DiffKind::Remove)
        );
        assert_eq!(classify(" unchanged", true), LineClass::Plain);
        assert_eq!(
            classify(" ERROR unchanged", true),
            LineClass::Log(LogLevel::Error)
        );
        assert_eq!(
            classify("+ERROR added", false),
            LineClass::Log(LogLevel::Error)
        );
    }

    #[test]
    fn ansi_spans_split_by_style_and_reset() {
        let spans = parse_ansi("\x1b[31mERROR\x1b[0m ok");
        assert_eq!(
            spans,
            vec![
                AnsiSpan {
                    text: "ERROR".to_string(),
                    style: AnsiStyle {
                        color: Some(AnsiColor::Red),
                        ..AnsiStyle::default()
                    },
                },
                AnsiSpan {
                    text: " ok".to_string(),
                    style: AnsiStyle::default(),
                },
            ]
        );
    }

    #[test]
    fn ansi_bold_and_underline_are_parsed() {
        let spans = parse_ansi("\x1b[1;4;92mOK\x1b[22;24m done");
        assert_eq!(spans[0].text, "OK");
        assert!(spans[0].style.bold);
        assert!(spans[0].style.underline);
        assert_eq!(spans[0].style.color, Some(AnsiColor::BrightGreen));
        assert!(!spans[1].style.bold);
        assert!(!spans[1].style.underline);
    }

    #[test]
    fn extended_colors_map_to_the_nearest_base_color() {
        let spans = parse_ansi("\x1b[31ma\x1b[38;5;196mb");
        assert_eq!(spans[0].style.color, Some(AnsiColor::Red));
        assert_eq!(spans[1].text, "b");
        assert_eq!(spans[1].style.color, Some(AnsiColor::BrightRed));

        let spans = parse_ansi("\x1b[38;5;200mpink");
        assert_eq!(spans[0].style.color, Some(AnsiColor::BrightMagenta));

        let spans = parse_ansi("\x1b[38;2;0;255;0mlime");
        assert_eq!(spans[0].style.color, Some(AnsiColor::BrightGreen));

        let spans = parse_ansi("\x1b[38;2;190;190;190mgray");
        assert_eq!(spans[0].style.color, Some(AnsiColor::White));
    }

    #[test]
    fn background_extended_color_keeps_the_text() {
        let spans = parse_ansi("\x1b[48;2;1;2;3mbg\x1b[0m");
        assert_eq!(
            spans,
            vec![AnsiSpan {
                text: "bg".to_string(),
                style: AnsiStyle::default(),
            }]
        );
    }

    #[test]
    fn string_control_sequences_end_at_st() {
        assert_eq!(strip_ansi("a\x1b]0;title\x1b\\b"), "ab");
        assert_eq!(strip_ansi("a\x1bP1;2|payload\x1b\\b"), "ab");
        assert_eq!(
            parse_ansi("a\x1b]8;;https://x\x1b\\link\x1b]8;;\x1b\\"),
            vec![AnsiSpan {
                text: "alink".to_string(),
                style: AnsiStyle::default(),
            },]
        );
    }

    #[test]
    fn unknown_sequences_are_removed_and_text_is_kept() {
        assert_eq!(strip_ansi("a\x1b[2Jb\x1b[31mc"), "abc");
        assert_eq!(
            parse_ansi("a\x1b[2Jb"),
            vec![AnsiSpan {
                text: "ab".to_string(),
                style: AnsiStyle::default(),
            }]
        );
        assert_eq!(
            parse_ansi("a\x1b]0;title\x07b"),
            vec![AnsiSpan {
                text: "ab".to_string(),
                style: AnsiStyle::default(),
            }]
        );
    }
}
