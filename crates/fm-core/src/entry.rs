//! Элемент списка файлов: метаданные, сортировка, фильтрация.

use std::cmp::Ordering;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

/// Позиция попадания поиска внутри файла (1-based, как в редакторе).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct EntryLocation {
    pub line: usize,
    pub column: usize,
}

impl EntryLocation {
    pub fn new(line: usize, column: usize) -> Self {
        Self { line, column }
    }
}

/// Имя синтетической строки «..», которая ведёт в родительский каталог.
pub const PARENT_NAME: &str = "..";

/// Тип элемента файловой системы.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum EntryKind {
    Directory,
    File,
    Symlink,
}

impl EntryKind {
    /// Ранг типа для сортировки по типу.
    const fn rank(self) -> u8 {
        match self {
            Self::Directory => 0,
            Self::File => 1,
            Self::Symlink => 2,
        }
    }
}

/// Одна строка списка файлов.
#[derive(Clone, Debug)]
pub struct FileEntry {
    name: String,
    path: PathBuf,
    kind: EntryKind,
    size: u64,
    modified: Option<SystemTime>,
    hidden: bool,
    readonly: bool,
    /// Симлинк или junction, ведущий на каталог: для навигации это каталог.
    dir_target: bool,
    /// Путь относительно корня источника: для Branch View и результатов поиска.
    relative: Option<PathBuf>,
    /// Строка и столбец попадания поиска.
    location: Option<EntryLocation>,
}

impl FileEntry {
    /// Создаёт элемент списка.
    pub fn new(
        name: impl Into<String>,
        path: impl Into<PathBuf>,
        kind: EntryKind,
        size: u64,
        modified: Option<SystemTime>,
    ) -> Self {
        Self {
            name: name.into(),
            path: path.into(),
            kind,
            size,
            modified,
            hidden: false,
            readonly: false,
            dir_target: false,
            relative: None,
            location: None,
        }
    }

    /// Синтетическая строка «..» для перехода в родительский каталог.
    pub fn parent(path: impl Into<PathBuf>) -> Self {
        Self::new(PARENT_NAME, path, EntryKind::Directory, 0, None)
    }

    pub fn with_hidden(mut self, hidden: bool) -> Self {
        self.hidden = hidden;
        self
    }

    pub fn with_readonly(mut self, readonly: bool) -> Self {
        self.readonly = readonly;
        self
    }

    /// Помечает ссылку или junction, ведущие на каталог.
    pub fn with_dir_target(mut self, dir_target: bool) -> Self {
        self.dir_target = dir_target;
        self
    }

    /// Задаёт путь относительно корня виртуального источника.
    pub fn with_relative(mut self, relative: impl Into<PathBuf>) -> Self {
        self.relative = Some(relative.into());
        self
    }

    /// Задаёт позицию попадания поиска.
    pub fn with_location(mut self, location: EntryLocation) -> Self {
        self.location = Some(location);
        self
    }

    pub fn name(&self) -> &str {
        &self.name
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    pub fn kind(&self) -> EntryKind {
        self.kind
    }

    pub fn size(&self) -> u64 {
        self.size
    }

    pub fn modified(&self) -> Option<SystemTime> {
        self.modified
    }

    /// Каталог для навигации: обычный каталог или ссылка/junction на него.
    pub fn is_dir(&self) -> bool {
        self.kind == EntryKind::Directory || self.dir_target
    }

    pub fn is_symlink(&self) -> bool {
        self.kind == EntryKind::Symlink
    }

    pub fn is_hidden(&self) -> bool {
        self.hidden
    }

    pub fn is_readonly(&self) -> bool {
        self.readonly
    }

    /// Путь относительно корня Branch View или поиска.
    pub fn relative(&self) -> Option<&Path> {
        self.relative.as_deref()
    }

    /// Строка и столбец попадания поиска.
    pub fn location(&self) -> Option<EntryLocation> {
        self.location
    }

    /// Строка «..», а не реальный элемент каталога.
    pub fn is_parent(&self) -> bool {
        self.name == PARENT_NAME && self.is_dir()
    }

    /// Расширение без точки, в нижнем регистре.
    pub fn extension(&self) -> Option<String> {
        if self.is_dir() {
            return None;
        }
        self.path
            .extension()
            .map(|ext| ext.to_string_lossy().to_lowercase())
    }
}

/// Размер в человекочитаемом виде: `812 B`, `4.2 KB`, `1.30 MB`.
///
/// Единицы намеренно нейтральны (`B`/`KB`/`MB`): перевод — задача UI.
pub fn format_size(bytes: u64) -> String {
    const UNITS: [&str; 5] = ["B", "KB", "MB", "GB", "TB"];
    if bytes < 1024 {
        return format!("{bytes} B");
    }

    let mut value = bytes as f64;
    let mut unit = 0;
    while value >= 1024.0 && unit + 1 < UNITS.len() {
        value /= 1024.0;
        unit += 1;
    }

    if value < 10.0 {
        format!("{value:.2} {}", UNITS[unit])
    } else if value < 100.0 {
        format!("{value:.1} {}", UNITS[unit])
    } else {
        format!("{value:.0} {}", UNITS[unit])
    }
}

/// Дата изменения в локальной зоне: `2026-11-28 14:32`.
pub fn format_modified(modified: Option<SystemTime>) -> String {
    format_timestamp(modified)
}

/// Любая дата в локальной зоне: `2026-11-28 14:32`.
pub fn format_timestamp(time: Option<SystemTime>) -> String {
    let Some(time) = time else {
        return String::new();
    };
    let local: chrono::DateTime<chrono::Local> = time.into();
    local.format("%Y-%m-%d %H:%M").to_string()
}

/// Поле сортировки.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SortKey {
    Name,
    Size,
    Modified,
    Kind,
}

impl SortKey {
    pub const fn label(self) -> &'static str {
        match self {
            Self::Name => "name",
            Self::Size => "size",
            Self::Modified => "modified",
            Self::Kind => "kind",
        }
    }

    /// Следующее поле в цикле переключения сортировки.
    pub const fn next(self) -> Self {
        match self {
            Self::Name => Self::Size,
            Self::Size => Self::Modified,
            Self::Modified => Self::Kind,
            Self::Kind => Self::Name,
        }
    }
}

/// Направление сортировки.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SortOrder {
    Ascending,
    Descending,
}

impl SortOrder {
    pub const fn reversed(self) -> Self {
        match self {
            Self::Ascending => Self::Descending,
            Self::Descending => Self::Ascending,
        }
    }
}

/// Правило сортировки списка файлов.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SortSpec {
    key: SortKey,
    order: SortOrder,
    directories_first: bool,
}

impl Default for SortSpec {
    fn default() -> Self {
        Self {
            key: SortKey::Name,
            order: SortOrder::Ascending,
            directories_first: true,
        }
    }
}

impl SortSpec {
    pub fn new(key: SortKey, order: SortOrder) -> Self {
        Self {
            key,
            order,
            directories_first: true,
        }
    }

    pub fn key(self) -> SortKey {
        self.key
    }

    pub fn order(self) -> SortOrder {
        self.order
    }

    pub fn directories_first(self) -> bool {
        self.directories_first
    }

    pub fn with_directories_first(mut self, directories_first: bool) -> Self {
        self.directories_first = directories_first;
        self
    }

    /// Выбирает поле; повторный выбор того же поля меняет направление.
    pub fn toggle_key(&mut self, key: SortKey) {
        if self.key == key {
            self.order = self.order.reversed();
        } else {
            self.key = key;
            self.order = SortOrder::Ascending;
        }
    }

    /// Сравнивает два элемента с учётом каталогов сверху и «..» в начале.
    pub fn compare(self, a: &FileEntry, b: &FileEntry) -> Ordering {
        if a.is_parent() != b.is_parent() {
            return if a.is_parent() {
                Ordering::Less
            } else {
                Ordering::Greater
            };
        }

        if self.directories_first && a.is_dir() != b.is_dir() {
            return if a.is_dir() {
                Ordering::Less
            } else {
                Ordering::Greater
            };
        }

        let ordering = match self.key {
            SortKey::Name => natural_cmp(a.name(), b.name()),
            SortKey::Size => a.size().cmp(&b.size()),
            SortKey::Modified => a.modified().cmp(&b.modified()),
            SortKey::Kind => a.kind().rank().cmp(&b.kind().rank()),
        }
        .then_with(|| natural_cmp(a.name(), b.name()));

        match self.order {
            SortOrder::Ascending => ordering,
            SortOrder::Descending => ordering.reverse(),
        }
    }
}

/// Инкрементальный фильтр по имени: подстрока без учёта регистра.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Filter {
    query: String,
    lowered: String,
}

impl Filter {
    pub fn new(query: impl Into<String>) -> Self {
        let query = query.into();
        Self {
            lowered: query.to_lowercase(),
            query,
        }
    }

    pub fn query(&self) -> &str {
        &self.query
    }

    pub fn is_empty(&self) -> bool {
        self.query.is_empty()
    }

    pub fn set(&mut self, query: impl AsRef<str>) {
        let query = query.as_ref();
        self.query.clear();
        self.query.push_str(query);
        self.lowered.clear();
        self.lowered.push_str(&query.to_lowercase());
    }

    pub fn clear(&mut self) {
        self.query.clear();
        self.lowered.clear();
    }

    /// Пустой фильтр пропускает всё, «..» видна всегда.
    pub fn matches(&self, name: &str) -> bool {
        if self.lowered.is_empty() {
            return true;
        }
        // Обычные имена и запросы — ASCII: сравнение без аллокации в горячем
        // пути пересборки списка. Unicode остаётся на медленном пути.
        if name.is_ascii() && self.lowered.is_ascii() {
            let needle = self.lowered.as_bytes();
            return name
                .as_bytes()
                .windows(needle.len())
                .any(|window| window.eq_ignore_ascii_case(needle));
        }
        name.to_lowercase().contains(&self.lowered)
    }
}

/// Ошибка проверки имени нового файла или каталога.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NameError {
    Empty,
    TooLong,
    Reserved,
    InvalidCharacter,
}

/// Предел длины имени: 255 UTF-16 единиц для NTFS, 255 байт для ext4.
const MAX_NAME_LEN: usize = 255;

fn name_too_long(name: &str) -> bool {
    #[cfg(target_os = "windows")]
    {
        name.encode_utf16().count() > MAX_NAME_LEN
    }
    #[cfg(not(target_os = "windows"))]
    {
        name.len() > MAX_NAME_LEN
    }
}

/// Проверяет имя, которое вводит пользователь.
///
/// Запрещены разделители путей и символы, недопустимые в именах Windows:
/// это общее правило для всех платформ, чтобы песочница вела себя одинаково.
/// Функция проверяет **сырой** ввод: имя с пробелом или точкой на конце
/// отклоняется, а не обрезается. Если вызывающий код хочет простить такие
/// хвосты, он обрезает строку сам — до вызова и до создания файла.
pub fn validate_name(name: &str) -> Result<(), NameError> {
    let trimmed = name.trim();
    if trimmed.is_empty() {
        return Err(NameError::Empty);
    }
    if trimmed == "." || trimmed == ".." {
        return Err(NameError::Reserved);
    }
    if name_too_long(name) {
        return Err(NameError::TooLong);
    }
    if name.ends_with('.') || name.ends_with(char::is_whitespace) {
        return Err(NameError::InvalidCharacter);
    }
    let name = trimmed;
    if is_reserved_windows_name(name) {
        return Err(NameError::Reserved);
    }
    if name.chars().any(|ch| {
        ch.is_control() || matches!(ch, '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|')
    }) {
        return Err(NameError::InvalidCharacter);
    }
    Ok(())
}

/// Зарезервированные имена Windows действуют и с расширением: `CON.txt`.
fn is_reserved_windows_name(name: &str) -> bool {
    let base = name.split('.').next().unwrap_or(name);
    let base = base.trim_end().to_ascii_uppercase();
    if matches!(base.as_str(), "CON" | "PRN" | "AUX" | "NUL") {
        return true;
    }
    let bytes = base.as_bytes();
    bytes.len() == 4
        && (bytes.starts_with(b"COM") || bytes.starts_with(b"LPT"))
        && matches!(bytes[3], b'1'..=b'9')
}

/// Естественное сравнение: «file2» < «file10», регистр не важен.
///
/// Регистр складывается в один символ на символ (`char::to_lowercase().next()`),
/// а при полном совпадении складывания порядок задаёт исходная строка. Такое
/// сравнение — полный порядок и для `İ`/`ẞ`, поэтому `sort_by` не увидит
/// противоречивого компаратора.
pub fn natural_cmp(a: &str, b: &str) -> Ordering {
    let mut left = a.chars().peekable();
    let mut right = b.chars().peekable();

    loop {
        match (left.peek().copied(), right.peek().copied()) {
            (None, None) => return a.cmp(b),
            (None, Some(_)) => return Ordering::Less,
            (Some(_), None) => return Ordering::Greater,
            (Some(a_char), Some(b_char)) => {
                if a_char.is_ascii_digit() && b_char.is_ascii_digit() {
                    let a_digits = take_digits(&mut left);
                    let b_digits = take_digits(&mut right);
                    let ordering = compare_numbers(&a_digits, &b_digits);
                    if ordering != Ordering::Equal {
                        return ordering;
                    }
                } else {
                    left.next();
                    right.next();
                    let ordering = folded(a_char).cmp(&folded(b_char));
                    if ordering != Ordering::Equal {
                        return ordering;
                    }
                }
            }
        }
    }
}

/// Первый символ lowercase-разложения: один символ на входной символ.
fn folded(ch: char) -> char {
    ch.to_lowercase().next().unwrap_or(ch)
}

fn take_digits(chars: &mut std::iter::Peekable<std::str::Chars<'_>>) -> Vec<u8> {
    let mut digits = Vec::new();
    while let Some(ch) = chars.peek().copied() {
        if ch.is_ascii_digit() {
            digits.push(ch as u8);
            chars.next();
        } else {
            break;
        }
    }
    digits
}

fn compare_numbers(a: &[u8], b: &[u8]) -> Ordering {
    let (a_trimmed, b_trimmed) = (trim_leading_zeros(a), trim_leading_zeros(b));
    a_trimmed
        .len()
        .cmp(&b_trimmed.len())
        .then_with(|| a_trimmed.cmp(b_trimmed))
        .then_with(|| a.len().cmp(&b.len()))
}

fn trim_leading_zeros(bytes: &[u8]) -> &[u8] {
    let mut start = 0;
    while start + 1 < bytes.len() && bytes[start] == b'0' {
        start += 1;
    }
    &bytes[start..]
}

#[cfg(test)]
mod tests {
    use super::*;

    fn dir(name: &str) -> FileEntry {
        FileEntry::new(
            name,
            format!("C:/sandbox/{name}"),
            EntryKind::Directory,
            0,
            None,
        )
    }

    fn file(name: &str, size: u64) -> FileEntry {
        FileEntry::new(
            name,
            format!("C:/sandbox/{name}"),
            EntryKind::File,
            size,
            None,
        )
    }

    #[test]
    fn natural_order_compares_numbers_by_value() {
        let mut names = vec!["file10", "File2", "file1"];
        names.sort_by(|a, b| natural_cmp(a, b));
        assert_eq!(names, vec!["file1", "File2", "file10"]);
    }

    #[test]
    fn natural_order_ignores_unicode_case() {
        let mut names = vec!["файл10", "Файл2", "файл1"];
        names.sort_by(|a, b| natural_cmp(a, b));
        assert_eq!(names, vec!["файл1", "Файл2", "файл10"]);
    }

    #[test]
    fn directories_stay_first_in_both_orders() {
        for order in [SortOrder::Ascending, SortOrder::Descending] {
            let spec = SortSpec::new(SortKey::Name, order);
            let mut entries = [file("a.txt", 1), dir("zeta"), dir("alpha")];
            entries.sort_by(|a, b| spec.compare(a, b));
            assert!(entries[0].is_dir() && entries[1].is_dir());
            assert!(!entries[2].is_dir());
        }
    }

    #[test]
    fn parent_entry_is_always_first_in_both_orders() {
        for order in [SortOrder::Ascending, SortOrder::Descending] {
            let spec = SortSpec::new(SortKey::Name, order);
            let mut entries = [
                dir("aaa"),
                file("zzz.txt", 1),
                FileEntry::parent("C:/sandbox"),
            ];
            entries.sort_by(|a, b| spec.compare(a, b));
            assert!(entries[0].is_parent());
        }
    }

    #[test]
    fn validate_name_rejects_names_longer_than_the_filesystem_allows() {
        let too_long = "a".repeat(256);
        assert_eq!(validate_name(&too_long), Err(NameError::TooLong));
        let longest = "a".repeat(255);
        assert_eq!(validate_name(&longest), Ok(()));
    }

    #[test]
    fn natural_order_is_a_total_order_for_case_folding_characters() {
        let mut names = vec!["İstanbul", "istanbul", "K", "k", "\u{212A}", "ß", "ẞ", "ss"];
        names.sort_by(|a, b| natural_cmp(a, b));
        let mut again = names.clone();
        again.sort_by(|a, b| natural_cmp(a, b));
        assert_eq!(names, again);

        let mut reversed = names.clone();
        reversed.sort_by(|a, b| natural_cmp(b, a));
        let mut expected = names.clone();
        expected.reverse();
        assert_eq!(reversed, expected);
    }

    #[test]
    fn validate_name_rejects_empty_reserved_and_illegal_names() {
        for name in ["", "   ", "\t"] {
            assert_eq!(validate_name(name), Err(NameError::Empty), "{name:?}");
        }

        for name in [
            ".", "..", "CON", "con", "CON.txt", "NUL", "PRN", "COM1", "lpt9",
        ] {
            assert_eq!(validate_name(name), Err(NameError::Reserved), "{name:?}");
        }

        for name in [
            "a/b",
            "a\\b",
            "a:b",
            "a*b",
            "a?b",
            "a\"b",
            "a<b",
            "a>b",
            "a|b",
            "trailing.",
            "trailing ",
            "line\nbreak",
        ] {
            assert_eq!(
                validate_name(name),
                Err(NameError::InvalidCharacter),
                "{name:?}"
            );
        }

        for name in ["report.txt", "CONSOLE", "COM10", "Годовой отчёт.xlsx"] {
            assert_eq!(validate_name(name), Ok(()), "{name:?}");
        }
    }
}
