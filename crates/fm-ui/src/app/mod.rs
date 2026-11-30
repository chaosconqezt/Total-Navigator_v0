//! Главное окно: `TotalNavigator`, его состояние и роутинг команд.
//!
//! Код разнесён по подмодулям по зонам работы: [`keys`] собирает
//! кейбиндинги из конфига, [`scan`] читает каталоги и следит за изменениями,
//! [`navigation`] ведёт историю и вкладки, [`cursor`] владеет курсором,
//! отметками и эскизами, [`sizes`] обмеряет папки в фоне, [`jobs`] держит
//! очередь операций, [`operations`] запускает файловые операции и их
//! диалоги, [`properties`] — свойства и атрибуты, [`menus`] — меню, диски и
//! палитру, [`quick_view`] — превью в соседней панели, [`handlers`] —
//! обработчики действий и корневой рендер. Поля и владение живут здесь:
//! сущность одна, подмодули — только зоны чтения.

mod closing;
mod cursor;
mod handlers;
mod jobs;
mod keys;
mod menus;
mod navigation;
mod operations;
mod properties;
mod quick_view;
mod scan;
mod sizes;

use std::collections::{HashMap, HashSet, VecDeque};
use std::path::PathBuf;
use std::rc::Rc;
use std::time::{Duration, SystemTime};

use fm_core::command::Command;
use fm_core::entry::SortKey;
use fm_core::state::{AppState, PaneSide};
use fm_fs::{Boundary, FsError, Sandbox};
use gpui_kit::component::command::CommandState;
use gpui_kit::component::input::{InputEvent, InputState};
use gpui_kit::{
    AppContext as _, Context, Entity, FocusHandle, KeyBinding, Subscription,
    UniformListScrollHandle, Window, actions,
};

use crate::showcase::Showcase;
use crate::views;
use crate::views::editor::EditorHost;
use crate::views::preview::PreviewView;
use crate::views::viewer::ViewerHost;

/// Контекст клавиатуры всего окна.
pub(crate) const KEY_CONTEXT: &str = "TotalNavigator";

/// Контекст, пока открыт showcase: навигация панелей выключена.
pub(crate) const KEY_CONTEXT_OVERLAY: &str = "TotalNavigatorOverlay";

actions!(
    total_navigator,
    [
        CursorUp,
        CursorDown,
        CursorFirst,
        CursorLast,
        CursorLeft,
        CursorRight,
        PageUp,
        PageDown,
        ExtendUp,
        ExtendDown,
        ExtendPageUp,
        ExtendPageDown,
        Activate,
        Leave,
        Refresh,
        GoBack,
        GoForward,
        SwitchPane,
        DriveLeft,
        DriveRight,
        ToggleMark,
        CalculateSize,
        CalculateAllSizes,
        MarkAll,
        ClearMarks,
        SelectByMask,
        DeselectByMask,
        SelectSameExtension,
        NewTab,
        CloseTab,
        NextTab,
        PreviousTab,
        BranchView,
        ToggleThumbnails,
        SortByName,
        SortBySize,
        SortByModified,
        SortByKind,
        Copy,
        Move,
        Delete,
        Rename,
        MassRename,
        CreateDir,
        CreateFile,
        FocusFilter,
        View,
        ToggleHidden,
        Edit,
        Properties,
        InvertMarks,
        ToggleShowcase,
        CloseShowcase,
        ToggleCommandPalette,
        ToggleQuickView,
        Quit,
    ]
);

/// Корневая вьюха приложения.
pub struct TotalNavigator {
    state: AppState,
    boundary: Option<Boundary>,
    options: StartOptions,
    startup_error: Option<FsError>,
    showcase: Entity<Showcase>,
    showcase_open: bool,
    focus_handle: FocusHandle,
    scroll: [UniformListScrollHandle; 2],
    loading: [bool; 2],
    error: [Option<FsError>; 2],
    generation: [u64; 2],
    active_job: Option<fm_core::JobHandle>,
    background_jobs: Vec<fm_core::JobHandle>,
    pending_jobs: VecDeque<PendingJob>,
    notice: Option<Notice>,
    pending_select: [Option<String>; 2],
    disk_free: [Option<u64>; 2],
    disk_generation: [u64; 2],
    dir_sizes: Rc<HashMap<PathBuf, u64>>,
    dir_size_pending: Rc<HashSet<PathBuf>>,
    dir_size_queue: VecDeque<PathBuf>,
    /// Активные расчёты размера по пути с их токенами отмены (полоса C, I12).
    dir_size_tokens: std::collections::HashMap<PathBuf, fm_core::CancelToken>,
    /// Пути под удалением: для них не запускаются новые расчёты, пока операция активна.
    size_blocked: Vec<PathBuf>,
    /// Карта «имя → время изменения» файлов панели для сравнения панелей.
    /// Строится при чтении каталога, а не на каждый кадр.
    compare_maps: [Rc<HashMap<String, Option<SystemTime>>>; 2],
    thumbnail_columns: usize,
    thumbnail_images: [Rc<HashSet<PathBuf>>; 2],
    thumbnail_probed: [Rc<HashSet<PathBuf>>; 2],
    thumbnail_generation: [u64; 2],
    filter: Entity<InputState>,
    filter_visible: bool,
    _filter_subscription: Subscription,
    viewers: ViewerHost,
    editors: EditorHost,
    /// Quick View (`Ctrl+Q`): превью в неактивной панели.
    quick_view: Option<QuickView>,
    command_palette: Entity<CommandState>,
    drive_menu: Option<PaneSide>,
    drive_popup: Option<Entity<gpui_kit::component::menu::PopupMenu>>,
    _drive_subscription: Option<Subscription>,
    open_menu: Option<fm_core::menu::TopMenu>,
    menu_popup: Option<Entity<gpui_kit::component::menu::PopupMenu>>,
    _menu_subscription: Option<Subscription>,
    watcher: Option<fm_fs::watcher::DirectoryWatcher>,
    watcher_failed: Option<PathBuf>,
    _theme_subscription: Option<Subscription>,
}

/// Длительная операция, ожидающая своей очереди.
struct PendingJob {
    job: fm_core::JobHandle,
    operation: JobOperation,
}

type JobOperation = Box<
    dyn for<'a> FnOnce(
            &Boundary,
            &mut fm_fs::ops::OpContext<'a>,
        ) -> Result<fm_fs::ops::OpOutcome, FsError>
        + Send
        + 'static,
>;

/// Результат последней операции для статусной строки.
struct Notice {
    text: String,
    error: bool,
}

/// Превью в панели, противоположной активной (Total Commander `Ctrl+Q`).
struct QuickView {
    /// Панель, в которой рисуется превью; всегда неактивная.
    side: PaneSide,
    /// Файл под курсором активной панели; `None`, если выбран каталог.
    path: Option<PathBuf>,
    preview: Entity<PreviewView>,
}

/// Параметры запуска окна.
#[derive(Clone, Debug)]
pub struct StartOptions {
    /// Корень песочницы; игнорируется, когда песочница выключена.
    pub sandbox_root: PathBuf,
    /// Pre-alpha по умолчанию: доступ ограничен песочницей.
    pub sandbox_enabled: bool,
    /// Каталог, который открывается в обеих панелях.
    pub start_path: Option<PathBuf>,
    /// Показывать скрытые файлы при старте.
    pub show_hidden: bool,
    /// Тома, перечисленные до открытия окна (`Alt+F1`/`Alt+F2`).
    pub drives: Vec<fm_fs::Drive>,
    /// Привязки команд к клавишам из конфига.
    pub keys: Vec<fm_core::config::KeyBindingSpec>,
}
impl Default for StartOptions {
    fn default() -> Self {
        Self {
            sandbox_root: fm_fs::default_root(),
            sandbox_enabled: true,
            start_path: None,
            show_hidden: true,
            drives: Vec::new(),
            keys: fm_core::config::default_bindings(),
        }
    }
}

impl TotalNavigator {
    pub fn new(window: &mut Window, cx: &mut Context<Self>, options: StartOptions) -> Self {
        let (boundary, pane_boundary, start_path, startup_error) = if options.sandbox_enabled {
            match Sandbox::open_or_create(&options.sandbox_root) {
                Ok(sandbox) => {
                    let root = sandbox.root().to_path_buf();
                    // `--start` может быть обычным путём Windows, а корень
                    // песочницы — verbatim (`\\?\...`). Сравнивать их напрямую
                    // нельзя: канонизация через песочницу заодно проверяет
                    // границу и существование каталога.
                    let start = options
                        .start_path
                        .clone()
                        .and_then(|path| sandbox.directory(path).ok())
                        .unwrap_or_else(|| root.clone());
                    (Some(Boundary::Sandbox(sandbox)), root, start, None)
                }
                Err(error) => (
                    None,
                    options.sandbox_root.clone(),
                    options.sandbox_root.clone(),
                    Some(error),
                ),
            }
        } else {
            let boundary = Boundary::Unrestricted;
            let start = options
                .start_path
                .clone()
                .and_then(|path| boundary.directory(path).ok())
                .or_else(|| {
                    std::env::current_dir()
                        .ok()
                        .and_then(|path| boundary.directory(path).ok())
                })
                .unwrap_or_else(|| PathBuf::from("."));
            let pane_boundary = fm_fs::filesystem_root(&start);
            (Some(boundary), pane_boundary, start, None)
        };

        let showcase = cx.new(|cx| Showcase::new(window, cx));
        let command_palette = cx.new(|cx| CommandState::new(window, cx));
        let focus_handle = cx.focus_handle().tab_stop(true);
        let filter = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder(rust_i18n::t!("pane.filter.placeholder").to_string())
        });
        let filter_subscription = cx.subscribe_in(
            &filter,
            window,
            |this, state, event, window, cx| match event {
                InputEvent::Change => {
                    let query = state.read(cx).value().to_string();
                    let side = this.state.active();
                    this.state.pane_mut(side).tab_mut().set_filter(query);
                    cx.notify();
                }
                InputEvent::PressEnter { .. } => {
                    this.filter_visible = false;
                    window.focus(&this.focus_handle, cx);
                    cx.notify();
                }
                _ => {}
            },
        );

        let mut bindings = keys::configured_bindings(&options.keys, KEY_CONTEXT);
        bindings.extend(keys::configured_overlay_bindings(&options.keys));
        // Основной контекст полностью покрывается конфигом. Вручную остаются
        // только входы showcase-оверлея: палитра и закрытие по `Ctrl+W`,
        // которых в конфиге нет.
        bindings.extend([
            KeyBinding::new("ctrl-k", ToggleCommandPalette, Some(KEY_CONTEXT_OVERLAY)),
            KeyBinding::new("ctrl-w", CloseShowcase, Some(KEY_CONTEXT_OVERLAY)),
        ]);
        cx.bind_keys(bindings);
        views::viewer::init(cx);
        views::editor::init(cx);

        cx.defer_in(window, |this, window, cx| {
            window.focus(&this.focus_handle, cx);
        });

        // Следуем за системным оформлением: семья теперь имеет светлую
        // половину, и окно не должно оставаться светлым при тёмной ОС.
        let theme_subscription = gpui_kit_theme::embedded_documents().ok().map(|documents| {
            gpui_kit_theme::watch(
                gpui_kit_theme::ThemePreference::System,
                documents,
                gpui_kit_theme::Overrides::default(),
                &*window,
                &mut *cx,
            )
        });

        let mut this = Self {
            state: AppState::new(&start_path, &pane_boundary),
            boundary,
            options,
            startup_error,
            showcase,
            showcase_open: false,
            focus_handle,
            scroll: [
                UniformListScrollHandle::new(),
                UniformListScrollHandle::new(),
            ],
            loading: [false; 2],
            error: [None, None],
            generation: [0; 2],
            active_job: None,
            background_jobs: Vec::new(),
            pending_jobs: VecDeque::new(),
            notice: None,
            pending_select: [None, None],
            disk_free: [None, None],
            disk_generation: [0, 0],
            dir_sizes: Rc::new(HashMap::new()),
            dir_size_pending: Rc::new(HashSet::new()),
            dir_size_queue: VecDeque::new(),
            dir_size_tokens: std::collections::HashMap::new(),
            size_blocked: Vec::new(),
            compare_maps: [Rc::new(HashMap::new()), Rc::new(HashMap::new())],
            thumbnail_columns: 4,
            thumbnail_images: [Rc::new(HashSet::new()), Rc::new(HashSet::new())],
            thumbnail_probed: [Rc::new(HashSet::new()), Rc::new(HashSet::new())],
            thumbnail_generation: [0, 0],
            filter,
            filter_visible: false,
            _filter_subscription: filter_subscription,
            viewers: ViewerHost::default(),
            editors: EditorHost::default(),
            quick_view: None,
            command_palette,
            drive_menu: None,
            drive_popup: None,
            _drive_subscription: None,
            open_menu: None,
            menu_popup: None,
            _menu_subscription: None,
            watcher: None,
            watcher_failed: None,
            _theme_subscription: theme_subscription,
        };

        for side in [PaneSide::Left, PaneSide::Right] {
            this.state
                .pane_mut(side)
                .tab_mut()
                .set_show_hidden(this.options.show_hidden);
        }

        if this.boundary.is_some() {
            this.reload(PaneSide::Left, cx);
            this.reload(PaneSide::Right, cx);
        }
        this.refresh_watcher(cx);

        // Watcher только взводит флаг; окно раз в 250 мс снимает его и
        // перечитывает активную панель. Пакетная запись сотни файлов даёт
        // одно обновление, а пауза не даёт двум сканам идти одновременно.
        let poll = cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor()
                    .timer(Duration::from_millis(250))
                    .await;
                let alive = this.update(cx, |this, cx| {
                    let side = this.state.active();
                    if this.loading[side.index()] || this.active_job.is_some() {
                        return;
                    }
                    if this.watcher_take_dirty() {
                        this.reload(side, cx);
                    }
                });
                if alive.is_err() {
                    break;
                }
            }
        });
        poll.detach();

        // Полоса A (I7): перехват закрытия главного окна при активной операции.
        // Окна F3/F4 независимы — хук ставится только на главное окно.
        let weak = cx.entity().downgrade();
        window.on_window_should_close(cx, move |window, cx| {
            weak.update(cx, |this, cx| this.allow_close(window, cx))
                .unwrap_or(true)
        });

        this
    }

    // --- Доступ для вьюх -------------------------------------------------

    pub(crate) fn state(&self) -> &AppState {
        &self.state
    }

    pub(crate) fn is_showcase_open(&self) -> bool {
        self.showcase_open
    }

    pub(crate) fn pane_scroll(&self, side: PaneSide) -> &UniformListScrollHandle {
        &self.scroll[side.index()]
    }

    pub(crate) fn is_loading(&self, side: PaneSide) -> bool {
        self.loading[side.index()]
    }

    pub(crate) fn pane_error(&self, side: PaneSide) -> Option<&FsError> {
        self.error[side.index()].as_ref()
    }

    /// Свободное место на диске для панели.
    pub(crate) fn disk_free(&self, side: PaneSide) -> Option<u64> {
        self.disk_free[side.index()]
    }

    /// `Some(true)` — песочница включена, `Some(false)` — свободный доступ,
    /// `None` — стартовая ошибка, граница ещё не создана.
    pub(crate) fn is_sandboxed(&self) -> Option<bool> {
        self.boundary.as_ref().map(Boundary::is_sandboxed)
    }

    pub(crate) fn folder_sizes(&self) -> Rc<HashMap<PathBuf, u64>> {
        self.dir_sizes.clone()
    }

    pub(crate) fn folder_sizes_pending(&self) -> Rc<HashSet<PathBuf>> {
        self.dir_size_pending.clone()
    }

    /// Снимок «имя → время изменения» файлов панели для маркеров сравнения.
    pub(crate) fn compare_map(&self, side: PaneSide) -> Rc<HashMap<String, Option<SystemTime>>> {
        self.compare_maps[side.index()].clone()
    }

    pub(crate) fn filter_input(&self) -> &Entity<InputState> {
        &self.filter
    }

    /// Открыт showcase: панели не получают навигацию.
    pub(crate) fn overlay_open(&self) -> bool {
        self.showcase_open
    }

    pub(crate) fn startup_error(&self) -> Option<&FsError> {
        self.startup_error.as_ref()
    }

    pub(crate) fn downgrade(&self, cx: &Context<Self>) -> gpui_kit::WeakEntity<Self> {
        cx.entity().downgrade()
    }

    /// Единая точка запуска команд из меню, тулбара и нижней панели.
    pub(crate) fn run_command(
        &mut self,
        command: Command,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match command {
            Command::Activate => self.activate(window, cx),
            Command::Leave => self.go_up(cx),
            Command::Refresh => {
                let side = self.state.active();
                self.reload(side, cx);
            }
            Command::SwitchPane => self.switch_active(cx),
            Command::DriveLeft => self.toggle_drive_menu(PaneSide::Left, window, cx),
            Command::DriveRight => self.toggle_drive_menu(PaneSide::Right, window, cx),
            Command::Back => self.go_back(cx),
            Command::Forward => self.go_forward(cx),
            Command::ToggleMark => self.toggle_mark(cx),
            Command::MarkAll => self.mark_all(cx),
            Command::ClearMarks => self.clear_marks(cx),
            Command::InvertMarks => self.invert_marks(cx),
            Command::SelectByMask => self.open_mask_dialog(true, window, cx),
            Command::DeselectByMask => self.open_mask_dialog(false, window, cx),
            Command::SelectSameExtension => self.select_same_extension(cx),
            Command::NewTab => self.new_tab(cx),
            Command::CloseTab => self.close_active_tab(cx),
            Command::NextTab => self.next_tab(cx),
            Command::PreviousTab => self.previous_tab(cx),
            Command::BranchView => self.toggle_branch_view(cx),
            Command::Thumbnails => self.toggle_thumbnails(cx),
            Command::SortByName => self.sort_by(SortKey::Name, cx),
            Command::SortBySize => self.sort_by(SortKey::Size, cx),
            Command::SortByModified => self.sort_by(SortKey::Modified, cx),
            Command::SortByKind => self.sort_by(SortKey::Kind, cx),
            Command::FocusFilter => self.focus_filter(window, cx),
            Command::CommandPalette => self.open_command_palette(window, cx),
            Command::Rename => self.open_rename(window, cx),
            Command::MassRename => self.open_mass_rename(window, cx),
            Command::Copy => self.open_transfer(false, window, cx),
            Command::Move => self.open_transfer(true, window, cx),
            Command::Delete => self.open_delete(window, cx),
            Command::CreateDir => self.open_create(true, window, cx),
            Command::CreateFile => self.open_create(false, window, cx),
            Command::View => self.open_viewer(window, cx),
            Command::Edit => self.open_editor(window, cx),
            Command::Properties => self.open_properties(window, cx),
            Command::ChangeAttributes => self.open_change_attributes(window, cx),
            Command::QuickView => self.toggle_quick_view(window, cx),
            Command::CalculateSize => self.calculate_size(cx),
            Command::CalculateAllSizes => self.calculate_all_sizes(cx),
            Command::ToggleHidden => self.toggle_hidden(cx),
            Command::ShowShowcase => self.toggle_showcase_view(cx),
            // `remove_window` обходит `on_window_should_close`, поэтому `Quit`
            // идёт через тот же guard закрытия (полоса A, I7).
            Command::Quit if self.allow_close(window, cx) => window.remove_window(),
            _ => {}
        }
    }

    pub(crate) fn toggle_showcase_view(&mut self, cx: &mut Context<Self>) {
        self.showcase_open = !self.showcase_open;
        cx.notify();
    }

    fn open_viewer(&mut self, _window: &mut Window, cx: &mut Context<Self>) {
        let side = self.state.active();
        let Some(entry) = self.state.pane(side).tab().current() else {
            return;
        };
        if entry.is_parent() || entry.is_dir() {
            return;
        }
        let Some(boundary) = self.boundary.clone() else {
            return;
        };

        let path = entry.path().to_path_buf();
        let title = entry.name().to_string();

        if let Err(message) = self.viewers.open(boundary, path, title, cx) {
            self.set_notice(message, true, cx);
        }
    }

    fn open_editor(&mut self, _window: &mut Window, cx: &mut Context<Self>) {
        let side = self.state.active();
        let Some(entry) = self.state.pane(side).tab().current() else {
            return;
        };
        if entry.is_parent() || entry.is_dir() {
            return;
        }
        let Some(boundary) = self.boundary.clone() else {
            return;
        };

        let path = entry.path().to_path_buf();
        let title = entry.name().to_string();

        if let Err(message) = self.editors.open(boundary, path, title, cx) {
            self.set_notice(message, true, cx);
        }
    }
}
