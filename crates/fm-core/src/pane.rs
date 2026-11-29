//! Состояние панели: путь, курсор, выделение, табы, история.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::rc::Rc;

use crate::entry::{FileEntry, Filter, SortKey, SortSpec};
pub use crate::source::{PaneSource, WatchTarget};

/// Что делать с текущим элементом по Enter.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Activation {
    /// Перейти к другому источнику (каталог, «..», результат поиска).
    Enter(PaneSource),
    /// Открыть файл.
    Open(PathBuf),
}

/// Одна вкладка панели: источник, строки списка, курсор и отметки.
///
/// `rows` — уже отфильтрованный и отсортированный срез `entries`; он живёт в
/// `Rc`, чтобы вьюха могла отдать его в виртуализированный список без копии.
pub struct PaneTab {
    source: PaneSource,
    boundary: PathBuf,
    entries: Vec<FileEntry>,
    rows: Rc<Vec<FileEntry>>,
    cursor: usize,
    anchor: Option<usize>,
    marked: Rc<BTreeSet<PathBuf>>,
    sort: SortSpec,
    filter: Filter,
    show_hidden: bool,
    history: Vec<PaneSource>,
    history_pos: usize,
}

impl PaneTab {
    /// Создаёт вкладку в каталоге `path`; `boundary` — корень, выше которого
    /// панель не поднимается.
    pub fn new(path: impl Into<PathBuf>, boundary: impl Into<PathBuf>) -> Self {
        let source = PaneSource::directory(path);
        let boundary = boundary.into();
        Self {
            history: vec![source.clone()],
            source,
            boundary,
            entries: Vec::new(),
            rows: Rc::new(Vec::new()),
            cursor: 0,
            anchor: None,
            marked: Rc::new(BTreeSet::new()),
            sort: SortSpec::default(),
            filter: Filter::default(),
            show_hidden: true,
            history_pos: 0,
        }
    }

    /// Источник строк: каталог, Branch View, результаты поиска или корзина.
    pub fn source(&self) -> &PaneSource {
        &self.source
    }

    /// Каталог на диске; у виртуальных источников его нет.
    pub fn path(&self) -> Option<&Path> {
        self.source.dir_path()
    }

    /// Подпись источника для шапки, когда путь не кликабельный.
    pub fn display_path(&self) -> String {
        self.source.display_path()
    }

    /// За чем следить watcher'ом. Для виртуальных списков — `None`.
    pub fn watch_target(&self) -> Option<WatchTarget> {
        self.source.watch_target()
    }

    pub fn boundary(&self) -> &Path {
        &self.boundary
    }

    /// Все прочитанные элементы, включая скрытые фильтром.
    pub fn entries(&self) -> &[FileEntry] {
        &self.entries
    }

    /// Видимые строки: фильтр, сортировка и синтетическая «..».
    pub fn rows(&self) -> &[FileEntry] {
        &self.rows
    }

    /// `Rc` на видимые строки — дешёвая копия для замыкания списка.
    pub fn rows_rc(&self) -> Rc<Vec<FileEntry>> {
        self.rows.clone()
    }

    pub fn len(&self) -> usize {
        self.rows.len()
    }

    pub fn is_empty(&self) -> bool {
        self.rows.is_empty()
    }

    pub fn cursor(&self) -> usize {
        self.cursor
    }

    pub fn current(&self) -> Option<&FileEntry> {
        self.rows.get(self.cursor)
    }

    pub fn marked(&self) -> &BTreeSet<PathBuf> {
        &self.marked
    }

    /// `Rc` на отметки — для статусной строки и замыканий.
    pub fn marked_rc(&self) -> Rc<BTreeSet<PathBuf>> {
        self.marked.clone()
    }

    pub fn is_marked(&self, path: &Path) -> bool {
        self.marked.contains(path)
    }

    pub fn sort(&self) -> SortSpec {
        self.sort
    }

    pub fn filter(&self) -> &Filter {
        &self.filter
    }

    pub fn is_filtered(&self) -> bool {
        !self.filter.is_empty()
    }

    pub fn is_showing_hidden(&self) -> bool {
        self.show_hidden
    }

    /// Показывает или прячет элементы с атрибутом «скрытый».
    pub fn set_show_hidden(&mut self, show_hidden: bool) {
        if self.show_hidden != show_hidden {
            self.show_hidden = show_hidden;
            self.rebuild();
        }
    }

    /// Имя источника для подписи вкладки.
    pub fn title(&self) -> String {
        self.source.title()
    }

    pub fn history_len(&self) -> usize {
        self.history.len()
    }

    pub fn history_pos(&self) -> usize {
        self.history_pos
    }

    pub fn can_go_back(&self) -> bool {
        self.history_pos > 0
    }

    pub fn can_go_forward(&self) -> bool {
        self.history_pos + 1 < self.history.len()
    }

    pub fn can_go_up(&self) -> bool {
        self.parent_target().is_some()
    }

    /// Заменяет содержимое источника и пересобирает видимые строки.
    pub fn set_entries(&mut self, mut entries: Vec<FileEntry>) {
        if let Some(parent) = self
            .parent_target()
            .and_then(|source| source.dir_path().map(Path::to_path_buf))
        {
            entries.push(FileEntry::parent(parent));
        }
        self.entries = entries;
        self.rebuild();
    }

    /// Переход в каталог с записью в историю. Возвращает новый путь.
    pub fn enter(&mut self, path: impl Into<PathBuf>) -> PathBuf {
        let path = path.into();
        self.enter_source(PaneSource::directory(path.clone()));
        path
    }

    /// Переход к произвольному источнику с записью в историю.
    pub fn enter_source(&mut self, source: PaneSource) -> PaneSource {
        self.history.truncate(self.history_pos + 1);
        if self.history.last() != Some(&source) {
            self.history.push(source.clone());
        }
        self.history_pos = self.history.len() - 1;
        self.reset_to(source)
    }

    /// Назад по истории. Возвращает источник, который нужно открыть.
    pub fn go_back(&mut self) -> Option<PaneSource> {
        if !self.can_go_back() {
            return None;
        }
        self.history_pos -= 1;
        let source = self.history[self.history_pos].clone();
        Some(self.reset_to(source))
    }

    /// Вперёд по истории.
    pub fn go_forward(&mut self) -> Option<PaneSource> {
        if !self.can_go_forward() {
            return None;
        }
        self.history_pos += 1;
        let source = self.history[self.history_pos].clone();
        Some(self.reset_to(source))
    }

    /// Подъём в родительский каталог. Возвращает источник, который нужно открыть.
    pub fn go_up(&mut self) -> Option<PaneSource> {
        let parent = self.parent_target()?;
        Some(self.enter_source(parent))
    }

    /// Что делать с текущей строкой по Enter.
    pub fn activate_current(&self) -> Option<Activation> {
        let entry = self.current()?;
        if entry.is_parent() {
            return self.parent_target().map(Activation::Enter);
        }
        if entry.is_dir() {
            Some(Activation::Enter(PaneSource::directory(
                entry.path().to_path_buf(),
            )))
        } else {
            Some(Activation::Open(entry.path().to_path_buf()))
        }
    }

    /// Перемещает курсор на `delta` строк (может быть отрицательным).
    pub fn move_cursor(&mut self, delta: isize, extend: bool) {
        if self.rows.is_empty() {
            return;
        }
        let next = self.cursor as isize + delta;
        let next = next.clamp(0, self.rows.len() as isize - 1) as usize;
        self.set_cursor(next, extend);
    }

    /// Ставит курсор на конкретную строку.
    pub fn set_cursor(&mut self, index: usize, extend: bool) {
        if self.rows.is_empty() {
            self.cursor = 0;
            return;
        }
        let index = index.min(self.rows.len() - 1);
        if extend {
            self.anchor.get_or_insert(self.cursor);
        } else {
            self.anchor = None;
        }
        self.cursor = index;
        if extend {
            self.mark_range_to_cursor();
        }
    }

    pub fn move_first(&mut self, extend: bool) {
        self.set_cursor(0, extend);
    }

    pub fn move_last(&mut self, extend: bool) {
        if !self.rows.is_empty() {
            self.set_cursor(self.rows.len() - 1, extend);
        }
    }

    /// Ставит отметку на текущей строке и сдвигает курсор вниз.
    pub fn toggle_mark(&mut self) {
        let cursor = self.cursor;
        if self.toggle_mark_at(cursor) {
            self.anchor = None;
            self.move_cursor(1, false);
        }
    }

    /// Переключает отметку на строке `index`. Возвращает `true`, если отметка
    /// изменилась.
    pub fn toggle_mark_at(&mut self, index: usize) -> bool {
        let Some(entry) = self.rows.get(index) else {
            return false;
        };
        if entry.is_parent() {
            return false;
        }
        let path = entry.path().to_path_buf();
        let marked = Rc::make_mut(&mut self.marked);
        if !marked.remove(&path) {
            marked.insert(path);
        }
        true
    }

    pub fn mark_all(&mut self) {
        let marked = Rc::make_mut(&mut self.marked);
        for entry in self.rows.iter().filter(|entry| !entry.is_parent()) {
            marked.insert(entry.path().to_path_buf());
        }
    }

    pub fn invert_marks(&mut self) {
        let marked = Rc::make_mut(&mut self.marked);
        for entry in self.rows.iter().filter(|entry| !entry.is_parent()) {
            let path = entry.path().to_path_buf();
            if !marked.remove(&path) {
                marked.insert(path);
            }
        }
    }

    pub fn clear_marks(&mut self) {
        self.marked = Rc::new(BTreeSet::new());
    }

    /// Суммарный размер элементов текущего каталога (каталоги дают 0).
    pub fn total_size(&self) -> u64 {
        self.entries
            .iter()
            .filter(|entry| !entry.is_parent())
            .map(FileEntry::size)
            .sum()
    }

    /// Число и суммарный размер отмеченных элементов.
    pub fn marked_stats(&self) -> (usize, u64) {
        let mut count = 0;
        let mut size = 0;
        for entry in self.entries.iter() {
            if !entry.is_parent() && self.marked.contains(entry.path()) {
                count += 1;
                size += entry.size();
            }
        }
        (count, size)
    }

    /// Пути, к которым применяется файловая операция: отметки, иначе курсор.
    pub fn targets(&self) -> Vec<PathBuf> {
        if !self.marked.is_empty() {
            return self
                .entries
                .iter()
                .filter(|entry| !entry.is_parent() && self.marked.contains(entry.path()))
                .map(|entry| entry.path().to_path_buf())
                .collect();
        }
        match self.current() {
            Some(entry) if !entry.is_parent() => vec![entry.path().to_path_buf()],
            _ => Vec::new(),
        }
    }

    /// Переключает сортировку по полю.
    pub fn toggle_sort(&mut self, key: SortKey) {
        self.sort.toggle_key(key);
        self.rebuild();
    }

    /// Задаёт строку быстрого фильтра.
    pub fn set_filter(&mut self, query: impl AsRef<str>) {
        self.filter.set(query);
        self.rebuild();
    }

    pub fn clear_filter(&mut self) {
        self.filter.clear();
        self.rebuild();
    }

    fn parent_target(&self) -> Option<PaneSource> {
        let path = self.source.dir_path()?;
        if path == self.boundary {
            return None;
        }
        path.parent()
            .map(|parent| PaneSource::Directory(parent.to_path_buf()))
    }

    fn reset_to(&mut self, source: PaneSource) -> PaneSource {
        self.source = source.clone();
        self.entries.clear();
        self.rows = Rc::new(Vec::new());
        self.cursor = 0;
        self.anchor = None;
        self.marked = Rc::new(BTreeSet::new());
        self.filter.clear();
        source
    }

    fn mark_range_to_cursor(&mut self) {
        let Some(anchor) = self.anchor else {
            return;
        };
        let (start, end) = if anchor <= self.cursor {
            (anchor, self.cursor)
        } else {
            (self.cursor, anchor)
        };
        let marked = Rc::make_mut(&mut self.marked);
        for entry in &self.rows[start..=end] {
            if !entry.is_parent() {
                marked.insert(entry.path().to_path_buf());
            }
        }
    }

    fn rebuild(&mut self) {
        let previous = self.current().map(|entry| entry.path().to_path_buf());

        let mut rows: Vec<FileEntry> = self
            .entries
            .iter()
            .filter(|entry| {
                entry.is_parent()
                    || (self.show_hidden || !entry.is_hidden()) && self.filter.matches(entry.name())
            })
            .cloned()
            .collect();
        rows.sort_by(|a, b| self.sort.compare(a, b));

        if let Some(previous) = previous
            && let Some(index) = rows.iter().position(|entry| entry.path() == previous)
        {
            self.cursor = index;
        }

        self.rows = Rc::new(rows);
        self.anchor = None;
        if self.rows.is_empty() {
            self.cursor = 0;
        } else {
            self.cursor = self.cursor.min(self.rows.len() - 1);
        }
    }
}

/// Панель: набор вкладок и активная вкладка.
pub struct Pane {
    tabs: Vec<PaneTab>,
    active: usize,
}

impl Pane {
    /// Панель с одной вкладкой.
    pub fn new(path: impl Into<PathBuf>, boundary: impl Into<PathBuf>) -> Self {
        let tab = PaneTab::new(path, boundary);
        Self {
            tabs: vec![tab],
            active: 0,
        }
    }

    pub fn tabs(&self) -> &[PaneTab] {
        &self.tabs
    }

    pub fn active_ix(&self) -> usize {
        self.active
    }

    pub fn tab(&self) -> &PaneTab {
        &self.tabs[self.active]
    }

    pub fn tab_mut(&mut self) -> &mut PaneTab {
        &mut self.tabs[self.active]
    }

    /// Открывает новую вкладку.
    pub fn open_tab(&mut self, path: impl Into<PathBuf>, boundary: impl Into<PathBuf>) -> usize {
        self.tabs.push(PaneTab::new(path, boundary));
        self.active = self.tabs.len() - 1;
        self.active
    }

    /// Закрывает вкладку; последнюю закрыть нельзя.
    pub fn close_tab(&mut self, index: usize) -> bool {
        if self.tabs.len() <= 1 || index >= self.tabs.len() {
            return false;
        }
        self.tabs.remove(index);
        if self.active >= index && self.active > 0 {
            self.active -= 1;
        }
        self.active = self.active.min(self.tabs.len() - 1);
        true
    }

    pub fn activate_tab(&mut self, index: usize) {
        if index < self.tabs.len() {
            self.active = index;
        }
    }

    pub fn next_tab(&mut self) {
        self.active = (self.active + 1) % self.tabs.len();
    }

    pub fn previous_tab(&mut self) {
        self.active = (self.active + self.tabs.len() - 1) % self.tabs.len();
    }
}
