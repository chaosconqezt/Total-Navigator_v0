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

/// Отмечена ли реальная строка. Синтетическая `..` не отмечается никогда:
/// её путь может совпасть с отмеченным каталогом, через который прошла
/// навигация.
pub fn row_is_marked(marked: &BTreeSet<PathBuf>, entry: &FileEntry) -> bool {
    !entry.is_parent() && marked.contains(entry.path())
}

/// Предел сессионной памяти источников на вкладку; вытеснение — по давности.
pub const VIEW_MEMORY_LIMIT: usize = 128;

/// Сессионная память источника: куда вернуть курсор и прокрутку.
///
/// Это НЕ отметки: отметки живут в `PaneTab::marked` и переживают навигацию
/// отдельно. `scroll` — верхняя видимая строка (`uniform_list`), когда её
/// удалось сохранить; `None` значит восстановить прокрутку по курсору через
/// `scroll_to_item`. `cursor_index` — прежний номер строки для случая, когда
/// файла по `cursor` больше нет: позиция сохраняется по индексу, ничего не
/// выделяется.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ViewMemory {
    pub cursor: Option<PathBuf>,
    pub scroll: Option<usize>,
    pub cursor_index: usize,
}

/// Как вкладка показывает содержимое каталога.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum PaneView {
    /// Подробный список с колонками.
    #[default]
    List,
    /// Сетка эскизов, как `Ctrl+Shift+F1` в Total Commander.
    Thumbnails,
}

impl PaneView {
    pub fn is_thumbnails(self) -> bool {
        matches!(self, Self::Thumbnails)
    }

    pub fn toggled(self) -> Self {
        match self {
            Self::List => Self::Thumbnails,
            Self::Thumbnails => Self::List,
        }
    }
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
    /// Path where the current Shift range started; survives sorting by path.
    anchor: Option<PathBuf>,
    /// Marks captured when the range started: extending replaces the range
    /// instead of accumulating rows.
    marks_before_range: Option<BTreeSet<PathBuf>>,
    /// Whether the range includes the row under the cursor (Shift+click) or
    /// stops before it (Shift+arrow, as in Total Commander).
    range_includes_cursor: bool,
    marked: Rc<BTreeSet<PathBuf>>,
    sort: SortSpec,
    filter: Filter,
    show_hidden: bool,
    view: PaneView,
    history: Vec<PaneSource>,
    history_pos: usize,
    /// Сессионная память `PaneSource → ViewMemory`, последние
    /// [`VIEW_MEMORY_LIMIT`]; вытеснение — по давности.
    view_memory: Vec<(PaneSource, ViewMemory)>,
    /// Путь курсора, который восстановит `rebuild` после загрузки списка.
    pending_cursor: Option<PathBuf>,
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
            marks_before_range: None,
            range_includes_cursor: false,
            marked: Rc::new(BTreeSet::new()),
            sort: SortSpec::default(),
            filter: Filter::default(),
            show_hidden: true,
            view: PaneView::List,
            history_pos: 0,
            view_memory: Vec::new(),
            pending_cursor: None,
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

    /// Текущий режим отображения вкладки.
    pub fn view(&self) -> PaneView {
        self.view
    }

    pub fn set_view(&mut self, view: PaneView) {
        self.view = view;
    }

    /// Переключает список и сетку эскизов.
    pub fn toggle_view(&mut self) -> PaneView {
        self.view = self.view.toggled();
        self.view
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
    ///
    /// Первый Shift-переход запоминает путь под курсором и снимок отметок;
    /// каждый следующий пересобирает диапазон от этого пути. Диапазон
    /// включает якорь и не включает строку под курсором, поэтому возврат
    /// курсора к якорю снимает все строки, отмеченные растягиванием.
    pub fn set_cursor(&mut self, index: usize, extend: bool) {
        self.set_cursor_range(index, extend, false);
    }

    /// Shift-клик: диапазон включает элемент, по которому кликнули.
    pub fn extend_cursor_to(&mut self, index: usize) {
        self.set_cursor_range(index, true, true);
    }

    fn set_cursor_range(&mut self, index: usize, extend: bool, include_cursor: bool) {
        if self.rows.is_empty() {
            self.cursor = 0;
            self.clear_range();
            return;
        }
        let index = index.min(self.rows.len() - 1);
        if extend {
            if self.anchor.is_none() {
                self.anchor = Some(self.rows[self.cursor].path().to_path_buf());
                self.marks_before_range = Some(self.marked.as_ref().clone());
            }
            self.range_includes_cursor = include_cursor;
            self.cursor = index;
            self.mark_range_to_cursor();
        } else {
            self.clear_range();
            self.cursor = index;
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
        self.clear_range();
        true
    }

    pub fn mark_all(&mut self) {
        self.clear_range();
        let marked = Rc::make_mut(&mut self.marked);
        for entry in self.rows.iter().filter(|entry| !entry.is_parent()) {
            marked.insert(entry.path().to_path_buf());
        }
    }

    pub fn invert_marks(&mut self) {
        self.clear_range();
        let marked = Rc::make_mut(&mut self.marked);
        for entry in self.rows.iter().filter(|entry| !entry.is_parent()) {
            let path = entry.path().to_path_buf();
            if !marked.remove(&path) {
                marked.insert(path);
            }
        }
    }

    /// Отмечает видимые строки, подходящие под маску; возвращает число новых.
    pub fn mark_by_mask(&mut self, mask: &str) -> usize {
        self.clear_range();
        let mut count = 0;
        let marked = Rc::make_mut(&mut self.marked);
        for entry in self.rows.iter().filter(|entry| !entry.is_parent()) {
            if crate::mask::matches_any(entry.name(), mask)
                && marked.insert(entry.path().to_path_buf())
            {
                count += 1;
            }
        }
        count
    }

    /// Снимает отметки с видимых строк, подходящих под маску.
    pub fn unmark_by_mask(&mut self, mask: &str) -> usize {
        self.clear_range();
        let mut count = 0;
        let marked = Rc::make_mut(&mut self.marked);
        for entry in self.rows.iter().filter(|entry| !entry.is_parent()) {
            if crate::mask::matches_any(entry.name(), mask) && marked.remove(entry.path()) {
                count += 1;
            }
        }
        count
    }

    /// Отмечает видимые файлы и каталоги с тем же расширением, что у файла
    /// под курсором.
    pub fn mark_same_extension(&mut self) -> usize {
        let Some(current) = self.current() else {
            return 0;
        };
        if current.is_parent() || current.is_dir() {
            return 0;
        }
        let extension = current.extension();
        self.clear_range();
        let mut count = 0;
        let marked = Rc::make_mut(&mut self.marked);
        for entry in self.rows.iter().filter(|entry| !entry.is_parent()) {
            if entry.extension() == extension && marked.insert(entry.path().to_path_buf()) {
                count += 1;
            }
        }
        count
    }

    pub fn clear_marks(&mut self) {
        self.clear_range();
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
            if row_is_marked(&self.marked, entry) {
                count += 1;
                size += entry.size();
            }
        }
        (count, size)
    }

    /// Число видимых отметок: строки текущего списка, которые отмечены.
    ///
    /// Именно это значение должно гасить действия и показывать счётчик:
    /// отметки из другого каталога не делают F5/F6/F8 доступными.
    pub fn visible_mark_count(&self) -> usize {
        self.marked_stats().0
    }

    pub fn has_visible_marks(&self) -> bool {
        self.visible_mark_count() > 0
    }

    /// Пути, к которым применяется файловая операция: отметки, иначе курсор.
    ///
    /// Отметки живут на вкладке и переживают навигацию. Если в текущем
    /// каталоге ни одна отметка не видна (остались из другого каталога),
    /// операция работает по курсору, а не молча ничего не делает.
    pub fn targets(&self) -> Vec<PathBuf> {
        let targets: Vec<PathBuf> = self
            .entries
            .iter()
            .filter(|entry| row_is_marked(&self.marked, entry))
            .map(|entry| entry.path().to_path_buf())
            .collect();
        if !targets.is_empty() {
            return targets;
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

    /// Запомненная память источника.
    pub fn view_memory(&self, source: &PaneSource) -> Option<&ViewMemory> {
        self.view_memory
            .iter()
            .find(|(remembered, _)| remembered == source)
            .map(|(_, memory)| memory)
    }

    /// Сохраняет память текущего источника перед уходом из него.
    fn remember(&mut self) {
        let source = self.source.clone();
        let memory = ViewMemory {
            cursor: self.current().map(|entry| entry.path().to_path_buf()),
            // Позицию прокрутки `UniformListScrollHandle` не отдаёт обратно
            // надёжно; восстановление идёт по курсору через `scroll_to_item`.
            scroll: None,
            cursor_index: self.cursor,
        };
        // Повторный вход обновляет запись и поднимает её в «свежие».
        self.view_memory
            .retain(|(remembered, _)| *remembered != source);
        self.view_memory.push((source, memory));
        if self.view_memory.len() > VIEW_MEMORY_LIMIT {
            let overflow = self.view_memory.len() - VIEW_MEMORY_LIMIT;
            self.view_memory.drain(0..overflow);
        }
    }

    fn reset_to(&mut self, source: PaneSource) -> PaneSource {
        // Запомнить, где мы были, ДО перехода; восстановить — для нового.
        self.remember();
        let remembered = self.view_memory(&source).cloned();

        self.source = source.clone();
        self.entries.clear();
        self.rows = Rc::new(Vec::new());
        self.clear_range();
        // Отметки переживают навигацию: вернувшись в каталог, пользователь
        // находит прежний набор. Фильтр — транзиентный, он сбрасывается.
        self.filter.clear();
        // При первом входе памяти нет — обычное поведение. Если запись есть,
        // восстановить курсор по пути, а при отсутствии пути — по индексу,
        // ничего не выделяя.
        self.cursor = remembered
            .as_ref()
            .map(|memory| memory.cursor_index)
            .unwrap_or(0);
        self.pending_cursor = remembered.and_then(|memory| memory.cursor);
        source
    }

    fn mark_range_to_cursor(&mut self) {
        let Some(anchor) = self.anchor.clone() else {
            return;
        };
        let Some(before) = self.marks_before_range.clone() else {
            return;
        };
        let Some(anchor_index) = self.rows.iter().position(|entry| entry.path() == anchor) else {
            // The anchor disappeared under a filter: restore the snapshot
            // instead of leaving a range without a visible start.
            self.marked = Rc::new(before);
            self.clear_range();
            return;
        };
        // Строка под курсором — это цель движения, а не часть выделения:
        // Shift+стрелка отмечает пройденный путь и не захватывает лишний
        // элемент, на который курсор только что встал. Возврат к якорю даёт
        // пустой диапазон и снимает отметки, поставленные растягиванием.
        // Shift+клик, наоборот, включает элемент, по которому кликнули.
        let (start, end) = if self.range_includes_cursor {
            if anchor_index <= self.cursor {
                (anchor_index, self.cursor + 1)
            } else {
                (self.cursor, anchor_index + 1)
            }
        } else if anchor_index < self.cursor {
            (anchor_index, self.cursor)
        } else {
            (self.cursor + 1, anchor_index + 1)
        };
        let mut marked = before;
        for entry in &self.rows[start..end] {
            if !entry.is_parent() {
                marked.insert(entry.path().to_path_buf());
            }
        }
        self.marked = Rc::new(marked);
    }

    fn clear_range(&mut self) {
        self.anchor = None;
        self.marks_before_range = None;
        self.range_includes_cursor = false;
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

        // Сначала явно запрошенный восстановленный путь (Back/Forward/вход),
        // затем прежний путь при пересортировке/фильтре/watcher-reload.
        let restore = self.pending_cursor.take().or(previous);
        if let Some(restore) = restore
            && let Some(index) = rows.iter().position(|entry| entry.path() == restore)
        {
            self.cursor = index;
        }
        // Если пути нет — позиция сохраняется по индексу (ниже зажимается).

        self.rows = Rc::new(rows);
        if self.rows.is_empty() {
            self.cursor = 0;
            if self.anchor.is_some() {
                self.marked = Rc::new(self.marks_before_range.clone().unwrap_or_default());
                self.clear_range();
            }
            return;
        }

        self.cursor = self.cursor.min(self.rows.len() - 1);
        if self.anchor.is_some() {
            let anchor_exists = self
                .anchor
                .as_ref()
                .is_some_and(|anchor| self.rows.iter().any(|entry| entry.path() == anchor));
            if anchor_exists {
                self.mark_range_to_cursor();
            } else {
                self.marked = Rc::new(self.marks_before_range.clone().unwrap_or_default());
                self.clear_range();
            }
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
    ///
    /// Активная вкладка остаётся на своей позиции: следующая сдвигается на
    /// место закрытой, поэтому курсор не прыгает назад по ленте.
    pub fn close_tab(&mut self, index: usize) -> bool {
        if self.tabs.len() <= 1 || index >= self.tabs.len() {
            return false;
        }
        self.tabs.remove(index);
        if index < self.active {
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

#[cfg(test)]
mod view_memory_tests {
    use std::path::PathBuf;

    use super::*;
    use crate::entry::EntryKind;

    fn entry(name: &str, path: &str) -> FileEntry {
        FileEntry::new(name, PathBuf::from(path), EntryKind::File, 0, None)
    }

    fn pane_a() -> PaneTab {
        PaneTab::new(PathBuf::from("/a"), PathBuf::from("/a"))
    }

    #[test]
    fn back_and_forward_restore_cursor_by_path() {
        let mut tab = pane_a();
        // Вход в A, курсор на X.
        tab.set_entries(vec![
            entry("x.txt", "/a/x.txt"),
            entry("y.txt", "/a/y.txt"),
            entry("z.txt", "/a/z.txt"),
        ]);
        tab.set_cursor(0, false);
        assert_eq!(
            tab.current().map(|e| e.path()),
            Some(std::path::Path::new("/a/x.txt"))
        );

        // Уход в B; по первому входу памяти нет — обычное поведение.
        tab.enter(PathBuf::from("/b"));
        tab.set_entries(vec![entry("q.txt", "/b/q.txt")]);
        assert_eq!(tab.cursor(), 0);
        // Курсор в B на q.txt (первая строка — синтетическая `..`).
        tab.set_cursor(1, false);

        // Back в A: курсор снова на X по пути.
        tab.go_back();
        tab.set_entries(vec![
            entry("x.txt", "/a/x.txt"),
            entry("y.txt", "/a/y.txt"),
            entry("z.txt", "/a/z.txt"),
        ]);
        assert_eq!(
            tab.current().map(|e| e.path()),
            Some(std::path::Path::new("/a/x.txt"))
        );

        // Forward в B: снова B, и память B восстанавливает курсор.
        tab.go_forward();
        tab.set_entries(vec![entry("q.txt", "/b/q.txt")]);
        assert_eq!(
            tab.current().map(|e| e.path()),
            Some(std::path::Path::new("/b/q.txt"))
        );
    }

    #[test]
    fn missing_cursor_path_keeps_index_and_marks_nothing() {
        let mut tab = pane_a();
        tab.set_entries(vec![
            entry("x.txt", "/a/x.txt"),
            entry("y.txt", "/a/y.txt"),
            entry("z.txt", "/a/z.txt"),
        ]);
        // Курсор на X (индекс 0).
        tab.set_cursor(0, false);
        let x = PathBuf::from("/a/x.txt");

        tab.enter(PathBuf::from("/b"));
        tab.set_entries(vec![entry("q.txt", "/b/q.txt")]);

        // Вернулись в A, но X удалён: позиция по прежнему индексу, X не отмечен.
        tab.go_back();
        tab.set_entries(vec![entry("y.txt", "/a/y.txt"), entry("z.txt", "/a/z.txt")]);
        assert_eq!(tab.cursor(), 0);
        assert!(!tab.marked().contains(&x));
        assert!(tab.marked().is_empty());
    }
}
