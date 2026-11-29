//! Главный RootView: две панели, верхняя, статусная и нижняя строки, роутинг шорткатов.

use std::cell::Cell;
use std::collections::{HashMap, HashSet, VecDeque};
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::time::Duration;

use fm_core::command::Command;
use fm_core::entry::{SortKey, SortOrder, format_size, validate_name};
use fm_core::pane::{Activation, PaneSource};
use fm_core::state::{AppState, PaneSide};
use fm_core::{JobHandle, JobKind, JobLane, JobProgress, JobSnapshot, JobStatus};
use fm_fs::ops::{self, ConflictPolicy, OpContext, OpOutcome};
use fm_fs::{Boundary, FsError, Sandbox, ScanResult};
use gpui_kit::component::ActiveTheme as _;
use gpui_kit::component::button::{Button, ButtonVariant, ButtonVariants as _};
use gpui_kit::component::command::{Command as CommandPalette, CommandItem, CommandState};
use gpui_kit::component::dialog::DialogFooter;
use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::component::menu::{PopupMenu, PopupMenuItem};
use gpui_kit::component::{Sizable as _, WindowExt as _, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    AnyWindowHandle, AppContext as _, Bounds, Context, DismissEvent, Entity, FocusHandle,
    Focusable as _, InteractiveElement as _, IntoElement, KeyBinding, ParentElement as _, Render,
    ScrollStrategy, Styled as _, Subscription, UniformListScrollHandle, WeakEntity, Window,
    WindowBounds, WindowOptions, actions, div, size,
};

use crate::showcase::Showcase;
use crate::theme;
use crate::theme::TextToken as _;
use crate::views;
use crate::views::dialogs;
use crate::views::drive_menu::DriveChoice;
use crate::views::editor::{EDITOR_CONTEXT, EditorWindow};
use crate::views::menu_bar::{MenuState, TopMenu};
use crate::views::pane_view::error_message;
use crate::views::viewer::{VIEWER_CONTEXT, ViewerWindow};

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
        NewTab,
        CloseTab,
        NextTab,
        PreviousTab,
        SortByName,
        SortBySize,
        SortByModified,
        SortByKind,
        Copy,
        Move,
        Delete,
        Rename,
        CreateDir,
        CreateFile,
        FocusFilter,
        View,
        ToggleHidden,
        Edit,
        SaveEditor,
        GoToLine,
        CloseEditorWindow,
        CloseViewerWindow,
        ZoomIn,
        ZoomOut,
        ZoomReset,
        InvertMarks,
        ToggleShowcase,
        CloseShowcase,
        ToggleCommandPalette,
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
    active_job: Option<JobHandle>,
    background_jobs: Vec<JobHandle>,
    pending_jobs: VecDeque<PendingJob>,
    notice: Option<Notice>,
    pending_select: [Option<String>; 2],
    disk_free: [Option<u64>; 2],
    disk_generation: [u64; 2],
    dir_sizes: Rc<HashMap<PathBuf, u64>>,
    dir_size_pending: Rc<HashSet<PathBuf>>,
    filter: Entity<InputState>,
    filter_visible: bool,
    _filter_subscription: Subscription,
    viewers: Vec<OpenViewer>,
    editors: Vec<OpenEditor>,
    command_palette: Entity<CommandState>,
    drive_menu: Option<PaneSide>,
    drive_popup: Option<Entity<PopupMenu>>,
    _drive_subscription: Option<Subscription>,
    open_menu: Option<TopMenu>,
    menu_popup: Option<Entity<PopupMenu>>,
    _menu_subscription: Option<Subscription>,
    watcher: Option<fm_fs::watcher::DirectoryWatcher>,
    watcher_failed: Option<PathBuf>,
    _theme_subscription: Option<Subscription>,
}

/// Независимое окно просмотрщика, открытое из панели.
struct OpenViewer {
    path: PathBuf,
    window: AnyWindowHandle,
    view: Entity<ViewerWindow>,
}

/// Независимое окно редактора, открытое из панели.
struct OpenEditor {
    path: PathBuf,
    window: AnyWindowHandle,
    view: Entity<EditorWindow>,
}

/// Длительная операция, ожидающая своей очереди.
struct PendingJob {
    kind: JobKind,
    label: String,
    operation: JobOperation,
}

type JobOperation = Box<
    dyn for<'a> FnOnce(&Boundary, &mut OpContext<'a>) -> Result<OpOutcome, FsError>
        + Send
        + 'static,
>;

/// Результат последней операции для статусной строки.
struct Notice {
    text: String,
    error: bool,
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

        let mut bindings = configured_bindings(&options.keys, KEY_CONTEXT);
        bindings.extend(configured_overlay_bindings(&options.keys));
        // Действия, которых нет в общем списке команд конфига.
        bindings.extend([
            KeyBinding::new("ctrl-k", ToggleCommandPalette, Some(KEY_CONTEXT)),
            KeyBinding::new("ctrl-k", ToggleCommandPalette, Some(KEY_CONTEXT_OVERLAY)),
            KeyBinding::new("ctrl-s", SaveEditor, Some(EDITOR_CONTEXT)),
            KeyBinding::new("ctrl-g", GoToLine, Some(EDITOR_CONTEXT)),
            KeyBinding::new("ctrl-w", CloseEditorWindow, Some(EDITOR_CONTEXT)),
            KeyBinding::new("escape", CloseViewerWindow, Some(VIEWER_CONTEXT)),
            KeyBinding::new("ctrl-w", CloseViewerWindow, Some(VIEWER_CONTEXT)),
            KeyBinding::new("ctrl-=", ZoomIn, Some(EDITOR_CONTEXT)),
            KeyBinding::new("ctrl-shift-=", ZoomIn, Some(EDITOR_CONTEXT)),
            KeyBinding::new("ctrl-+", ZoomIn, Some(EDITOR_CONTEXT)),
            KeyBinding::new("ctrl--", ZoomOut, Some(EDITOR_CONTEXT)),
            KeyBinding::new("ctrl-0", ZoomReset, Some(EDITOR_CONTEXT)),
            KeyBinding::new("ctrl-w", CloseShowcase, Some(KEY_CONTEXT_OVERLAY)),
            KeyBinding::new("space", CalculateSize, Some(KEY_CONTEXT)),
            KeyBinding::new("alt-shift-enter", CalculateAllSizes, Some(KEY_CONTEXT)),
        ]);
        cx.bind_keys(bindings);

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
            filter,
            filter_visible: false,
            _filter_subscription: filter_subscription,
            viewers: Vec::new(),
            editors: Vec::new(),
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

    pub(crate) fn downgrade(&self, cx: &Context<Self>) -> WeakEntity<Self> {
        cx.entity().downgrade()
    }

    // --- Загрузка каталогов ----------------------------------------------

    fn next_generation(&mut self, side: PaneSide) -> u64 {
        let generation = self.generation[side.index()].wrapping_add(1);
        self.generation[side.index()] = generation;
        generation
    }

    fn refresh_disk_free(&mut self, side: PaneSide, cx: &mut Context<Self>) {
        let index = side.index();
        let Some(path) = self.state.pane(side).tab().path().map(Path::to_path_buf) else {
            self.disk_free[index] = None;
            cx.notify();
            return;
        };
        let generation = self.disk_generation[index].wrapping_add(1);
        self.disk_generation[index] = generation;

        let task = cx.background_spawn(async move { fm_fs::available_space(&path) });
        cx.spawn(async move |this, cx| {
            let free = task.await;
            this.update(cx, |this, cx| {
                if this.disk_generation[index] == generation {
                    this.disk_free[index] = free;
                    cx.notify();
                }
            })
            .ok();
        })
        .detach();
    }

    fn switch_active(&mut self, cx: &mut Context<Self>) {
        self.state.toggle_active();
        let side = self.state.active();
        self.refresh_watcher(cx);
        self.refresh_disk_free(side, cx);
        cx.notify();
    }

    /// Панель, для которой открыт попап дисков.
    pub(crate) fn drive_menu_side(&self) -> Option<PaneSide> {
        self.drive_menu
    }

    /// Готовый попап дисков для отрисовки в шапке панели.
    pub(crate) fn drive_popup(&self) -> Option<Entity<PopupMenu>> {
        self.drive_popup.clone()
    }

    /// Открывает или закрывает попап дисков для `side`.
    pub(crate) fn toggle_drive_menu(
        &mut self,
        side: PaneSide,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if window.has_active_dialog(cx) {
            return;
        }
        if self.drive_menu == Some(side) {
            self.close_drive_menu(window, cx);
            return;
        }
        self.drive_menu = Some(side);
        self.drive_popup = None;
        self._drive_subscription = None;
        self.build_drive_popup(side, window, cx);
        cx.notify();
    }

    fn build_drive_popup(&mut self, side: PaneSide, window: &mut Window, cx: &mut Context<Self>) {
        let weak = cx.entity().downgrade();
        let choices = self.drive_choices();
        let popup = PopupMenu::build(window, cx, move |popup, _window, _cx| {
            let mut popup = popup;
            for choice in choices {
                let path = choice.path;
                let label = choice.label;
                let detail = choice.detail;
                let item = PopupMenuItem::element(move |_window, cx| {
                    views::drive_menu::row(&label, &detail, cx)
                });
                let item = if choice.enabled {
                    let weak = weak.clone();
                    item.on_click(move |_event, window, cx| {
                        let path = path.clone();
                        let _ = weak.update(cx, |this, cx| this.pick_drive(side, path, window, cx));
                    })
                } else {
                    item.disabled(true)
                };
                popup = popup.item(item);
            }
            popup
        });
        popup.focus_handle(cx).focus(window, cx);
        self._drive_subscription = Some(cx.subscribe_in(
            &popup,
            window,
            |this, _, _: &DismissEvent, window, cx| this.close_drive_menu(window, cx),
        ));
        self.drive_popup = Some(popup);
    }

    fn drive_choices(&self) -> Vec<DriveChoice> {
        if let Some(root) = self.boundary.as_ref().and_then(Boundary::root) {
            return vec![DriveChoice {
                path: root.to_path_buf(),
                label: rust_i18n::t!("pane.drives.sandbox").to_string(),
                detail: fm_fs::platform::display_path(root),
                enabled: true,
            }];
        }

        self.options
            .drives
            .iter()
            .map(|drive| {
                let mut parts = Vec::new();
                if drive.removable {
                    parts.push(rust_i18n::t!("pane.drives.removable").to_string());
                }
                if !drive.label.is_empty() {
                    parts.push(drive.label.clone());
                }
                parts.push(
                    rust_i18n::t!("pane.drives.free", size = format_size(drive.available))
                        .to_string(),
                );
                DriveChoice {
                    path: drive.mount.clone(),
                    label: fm_fs::platform::display_path(&drive.mount),
                    detail: parts.join(" · "),
                    enabled: true,
                }
            })
            .collect()
    }

    fn pick_drive(
        &mut self,
        side: PaneSide,
        path: PathBuf,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.drive_menu = None;
        self.drive_popup = None;
        self._drive_subscription = None;
        self.state.set_active(side);
        self.navigate(side, path, cx);
        self.focus_handle.focus(window, cx);
        cx.notify();
    }

    fn close_drive_menu(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let popup_focused = self
            .drive_popup
            .as_ref()
            .is_some_and(|popup| popup.read(cx).focus_handle(cx).contains_focused(window, cx));
        self.drive_menu = None;
        self.drive_popup = None;
        self._drive_subscription = None;
        if popup_focused {
            self.focus_handle.focus(window, cx);
        }
        cx.notify();
    }

    /// Заголовок открытого меню (для отрисовки полосы).
    pub(crate) fn menu_open(&self) -> Option<TopMenu> {
        self.open_menu
    }

    /// Готовый попап открытого меню.
    pub(crate) fn menu_popup(&self) -> Option<Entity<PopupMenu>> {
        self.menu_popup.clone()
    }

    /// Открывает или закрывает меню.
    pub(crate) fn toggle_menu(
        &mut self,
        menu: TopMenu,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if window.has_active_dialog(cx) {
            return;
        }
        if self.open_menu == Some(menu) {
            self.close_menu(window, cx);
            return;
        }
        self.open_menu = Some(menu);
        self.menu_popup = None;
        self._menu_subscription = None;
        self.build_menu_popup(menu, window, cx);
        cx.notify();
    }

    /// Переключение меню по наведению на соседний заголовок, как в Windows.
    pub(crate) fn menu_hovered(
        &mut self,
        menu: TopMenu,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.open_menu.is_some_and(|open| open != menu) {
            self.toggle_menu(menu, window, cx);
        }
    }

    fn build_menu_popup(&mut self, menu: TopMenu, window: &mut Window, cx: &mut Context<Self>) {
        let state = self.menu_state();
        let weak = cx.entity().downgrade();
        let popup = views::menu_bar::build(menu, state, weak, window, cx);
        popup.focus_handle(cx).focus(window, cx);
        self._menu_subscription = Some(cx.subscribe_in(
            &popup,
            window,
            |this, _, _: &DismissEvent, window, cx| this.close_menu(window, cx),
        ));
        self.menu_popup = Some(popup);
    }

    fn close_menu(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let popup_focused = self
            .menu_popup
            .as_ref()
            .is_some_and(|popup| popup.read(cx).focus_handle(cx).contains_focused(window, cx));
        self.open_menu = None;
        self.menu_popup = None;
        self._menu_subscription = None;
        if popup_focused {
            self.focus_handle.focus(window, cx);
        }
        cx.notify();
    }

    /// Состояние панели, по которому меню гасит недоступные пункты и ставит галочки.
    fn menu_state(&self) -> MenuState {
        let side = self.state.active();
        let tab = self.state.pane(side).tab();
        let current = tab.current();
        let has_current = current.is_some_and(|entry| !entry.is_parent());
        let is_file = current.is_some_and(|entry| !entry.is_parent() && !entry.is_dir());
        let sort = tab.sort();
        MenuState {
            can_activate: current.is_some(),
            can_go_back: tab.can_go_back(),
            can_go_forward: tab.can_go_forward(),
            can_go_up: tab.can_go_up(),
            can_rename: has_current,
            can_delete: has_current || !tab.marked().is_empty(),
            can_view: is_file,
            can_edit: is_file,
            can_transfer: (has_current || !tab.marked().is_empty())
                && self.state.target_dir().is_some(),
            can_mark: has_current,
            can_mark_all: tab.rows().iter().any(|entry| !entry.is_parent()),
            has_marks: !tab.marked().is_empty(),
            tabs: self.state.pane(side).tabs().len(),
            show_hidden: tab.is_showing_hidden(),
            sort_key: sort.key(),
            sort_ascending: sort.order() == SortOrder::Ascending,
            can_filter: true,
        }
    }

    /// Пункт меню: закрыть попап и выполнить ту же команду, что и клавиша.
    pub(crate) fn run_menu_command(
        &mut self,
        command: Command,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.close_menu(window, cx);
        self.run_command(command, window, cx);
    }

    /// Переключает watcher на текущий источник активной панели.
    fn refresh_watcher(&mut self, cx: &mut Context<Self>) {
        if self.startup_error.is_some() {
            return;
        }
        let side = self.state.active();
        let target = self.state.pane(side).tab().watch_target();

        if self.watcher.is_none() {
            if target.is_none() {
                return;
            }
            match fm_fs::watcher::DirectoryWatcher::new() {
                Ok(watcher) => self.watcher = Some(watcher),
                Err(error) => {
                    let path = target
                        .as_ref()
                        .map(|target| target.path.clone())
                        .unwrap_or_default();
                    self.note_watcher_error(path, &error, cx);
                    return;
                }
            }
        }

        let result = self
            .watcher
            .as_mut()
            .map(|watcher| watcher.watch(target.as_ref()));
        match result {
            Some(Ok(())) => self.watcher_failed = None,
            Some(Err(error)) => {
                let path = target
                    .as_ref()
                    .map(|target| target.path.clone())
                    .unwrap_or_default();
                self.watcher = None;
                self.note_watcher_error(path, &error, cx);
            }
            None => {}
        }
    }

    /// Один раз на путь сообщает, что автообновление недоступно.
    fn note_watcher_error(&mut self, path: PathBuf, error: &FsError, cx: &mut Context<Self>) {
        if self.watcher_failed.as_deref() == Some(path.as_path()) {
            return;
        }
        self.watcher_failed = Some(path);
        self.set_notice(
            rust_i18n::t!("error.watch", message = error.to_string()).to_string(),
            true,
            cx,
        );
    }

    fn watcher_take_dirty(&self) -> bool {
        self.watcher
            .as_ref()
            .is_some_and(|watcher| watcher.take_dirty())
    }

    /// Перечитывает текущий каталог панели в фоне.
    pub(crate) fn reload(&mut self, side: PaneSide, cx: &mut Context<Self>) {
        self.refresh_watcher(cx);
        self.refresh_disk_free(side, cx);
        let Some(boundary) = self.boundary.clone() else {
            return;
        };
        let Some(path) = self.state.pane(side).tab().path().map(Path::to_path_buf) else {
            self.loading[side.index()] = false;
            self.error[side.index()] = None;
            cx.notify();
            return;
        };
        let generation = self.next_generation(side);
        self.loading[side.index()] = true;
        self.error[side.index()] = None;
        cx.notify();

        let task = cx.background_spawn(async move {
            let directory = boundary.directory(&path)?;
            fm_fs::scan_dir(directory)
        });

        cx.spawn(async move |this, cx| {
            let result = task.await;
            this.update(cx, |this, cx| this.apply_scan(side, generation, result, cx))
                .ok();
        })
        .detach();
    }

    fn apply_scan(
        &mut self,
        side: PaneSide,
        generation: u64,
        result: Result<ScanResult, FsError>,
        cx: &mut Context<Self>,
    ) {
        if self.generation[side.index()] != generation {
            return;
        }
        self.loading[side.index()] = false;
        match result {
            Ok(scan) => {
                self.state
                    .pane_mut(side)
                    .tab_mut()
                    .set_entries(scan.entries);
                self.error[side.index()] = None;

                if let Some(name) = self.pending_select[side.index()].take() {
                    let index = self
                        .state
                        .pane(side)
                        .tab()
                        .rows()
                        .iter()
                        .position(|entry| entry.name() == name);
                    if let Some(index) = index {
                        self.state.pane_mut(side).tab_mut().set_cursor(index, false);
                    }
                }
            }
            Err(error) => self.error[side.index()] = Some(error),
        }
        let cursor = self.state.pane(side).tab().cursor();
        self.scroll[side.index()].scroll_to_item(cursor, ScrollStrategy::Top);
        cx.notify();
    }

    /// Переход в каталог активной панели.
    pub(crate) fn navigate(&mut self, side: PaneSide, path: PathBuf, cx: &mut Context<Self>) {
        self.navigate_source(side, PaneSource::directory(path), cx);
    }

    /// Переход к произвольному источнику (каталог, Branch, поиск, корзина).
    pub(crate) fn navigate_source(
        &mut self,
        side: PaneSide,
        source: PaneSource,
        cx: &mut Context<Self>,
    ) {
        self.state.pane_mut(side).tab_mut().enter_source(source);
        self.reload(side, cx);
    }

    /// Клик по сегменту пути в заголовке панели.
    pub(crate) fn click_path(
        &mut self,
        side: PaneSide,
        path: PathBuf,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.state.set_active(side);
        window.focus(&self.focus_handle, cx);
        self.navigate(side, path, cx);
    }

    /// Считает размеры перечисленных каталогов в фоне.
    fn measure_sizes(&mut self, paths: Vec<PathBuf>, cx: &mut Context<Self>) {
        let mut started = Vec::new();
        {
            let pending = Rc::make_mut(&mut self.dir_size_pending);
            for path in paths {
                if pending.insert(path.clone()) {
                    started.push(path);
                }
            }
        }
        if started.is_empty() {
            return;
        }
        cx.notify();
        for path in started {
            self.spawn_dir_size(path, cx);
        }
    }

    fn spawn_dir_size(&mut self, path: PathBuf, cx: &mut Context<Self>) {
        let task_path = path.clone();
        let job = JobHandle::new(
            JobKind::Measure,
            JobLane::Background,
            rust_i18n::t!("pane.size_calculating").to_string(),
        );
        job.set_status(JobStatus::Running);
        let job_id = job.id();
        self.background_jobs.push(job.clone());
        let task = cx.background_spawn(async move { fm_fs::directory_size(&task_path) });

        cx.spawn(async move |this, cx| {
            let result = task.await;
            this.update(cx, |this, cx| {
                job.set_status(match &result {
                    Ok(_) => JobStatus::Done,
                    Err(_) => JobStatus::Failed,
                });
                this.background_jobs.retain(|job| job.id() != job_id);
                Rc::make_mut(&mut this.dir_size_pending).remove(&path);
                if let Ok(size) = result {
                    Rc::make_mut(&mut this.dir_sizes).insert(path.clone(), size);
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    fn go_up(&mut self, cx: &mut Context<Self>) {
        let side = self.state.active();
        if self.state.pane_mut(side).tab_mut().go_up().is_some() {
            self.reload(side, cx);
        }
    }

    fn go_back(&mut self, cx: &mut Context<Self>) {
        let side = self.state.active();
        if self.state.pane_mut(side).tab_mut().go_back().is_some() {
            self.reload(side, cx);
        }
    }

    fn go_forward(&mut self, cx: &mut Context<Self>) {
        let side = self.state.active();
        if self.state.pane_mut(side).tab_mut().go_forward().is_some() {
            self.reload(side, cx);
        }
    }

    fn activate(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let side = self.state.active();
        let activation = self.state.pane(side).tab().activate_current();
        match activation {
            Some(Activation::Enter(source)) => self.navigate_source(side, source, cx),
            Some(Activation::Open(path)) => {
                if let Err(error) = fm_fs::platform::open_path(&path) {
                    window.push_notification(error_message(&error), cx);
                }
            }
            None => {}
        }
    }

    // --- Курсор и выделение ----------------------------------------------

    fn cursor_changed(&mut self, side: PaneSide, cx: &mut Context<Self>) {
        let cursor = self.state.pane(side).tab().cursor();
        self.scroll[side.index()].scroll_to_item(cursor, ScrollStrategy::Top);
        cx.notify();
    }

    fn move_cursor(&mut self, delta: isize, extend: bool, cx: &mut Context<Self>) {
        let side = self.state.active();
        self.state
            .pane_mut(side)
            .tab_mut()
            .move_cursor(delta, extend);
        self.cursor_changed(side, cx);
    }

    fn page_size(&self, window: &Window) -> isize {
        let row = theme_row_height();
        let rem = f32::from(window.rem_size());
        let viewport = f32::from(window.viewport_size().height);
        if row <= 0.0 || rem <= 0.0 || viewport <= 0.0 {
            return 10;
        }
        // Верхняя панель, заголовок панели и статусная строка не входят в список.
        let rows = (viewport / (row * rem) - 3.0).floor() as isize;
        rows.max(1)
    }

    /// Клик по строке: курсор, Shift-диапазон, Ctrl-отметка.
    pub(crate) fn click_row(
        &mut self,
        side: PaneSide,
        index: usize,
        extend: bool,
        toggle: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.state.set_active(side);
        {
            let tab = self.state.pane_mut(side).tab_mut();
            if toggle {
                if !tab.toggle_mark_at(index) {
                    return;
                }
            } else {
                tab.set_cursor(index, extend);
            }
        }
        window.focus(&self.focus_handle, cx);
        self.cursor_changed(side, cx);
    }

    pub(crate) fn double_click_row(
        &mut self,
        side: PaneSide,
        index: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.state.set_active(side);
        self.state.pane_mut(side).tab_mut().set_cursor(index, false);
        self.activate(window, cx);
    }

    pub(crate) fn toggle_showcase_view(&mut self, cx: &mut Context<Self>) {
        self.showcase_open = !self.showcase_open;
        cx.notify();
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
            Command::NewTab => self.new_tab(cx),
            Command::CloseTab => self.close_active_tab(cx),
            Command::NextTab => self.next_tab(cx),
            Command::PreviousTab => self.previous_tab(cx),
            Command::SortByName => self.sort_by(SortKey::Name, cx),
            Command::SortBySize => self.sort_by(SortKey::Size, cx),
            Command::SortByModified => self.sort_by(SortKey::Modified, cx),
            Command::SortByKind => self.sort_by(SortKey::Kind, cx),
            Command::FocusFilter => self.focus_filter(window, cx),
            Command::CommandPalette => self.open_command_palette(window, cx),
            Command::Rename => self.open_rename(window, cx),
            Command::Copy => self.open_transfer(false, window, cx),
            Command::Move => self.open_transfer(true, window, cx),
            Command::Delete => self.open_delete(window, cx),
            Command::CreateDir => self.open_create(true, window, cx),
            Command::CreateFile => self.open_create(false, window, cx),
            Command::View => self.open_viewer(window, cx),
            Command::Edit => self.open_editor(window, cx),
            Command::ToggleHidden => self.toggle_hidden(cx),
            Command::ShowShowcase => self.toggle_showcase_view(cx),
            Command::Quit => window.remove_window(),
            _ => {}
        }
    }

    fn open_command_palette(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let commands = [
            (Command::View, rust_i18n::t!("palette.view").to_string()),
            (Command::Edit, rust_i18n::t!("palette.edit").to_string()),
            (Command::Copy, rust_i18n::t!("palette.copy").to_string()),
            (Command::Move, rust_i18n::t!("palette.move").to_string()),
            (Command::Rename, rust_i18n::t!("palette.rename").to_string()),
            (
                Command::CreateDir,
                rust_i18n::t!("palette.create_dir").to_string(),
            ),
            (
                Command::CreateFile,
                rust_i18n::t!("palette.create_file").to_string(),
            ),
            (Command::Delete, rust_i18n::t!("palette.delete").to_string()),
            (
                Command::Refresh,
                rust_i18n::t!("palette.refresh").to_string(),
            ),
            (
                Command::ToggleHidden,
                rust_i18n::t!("palette.toggle_hidden").to_string(),
            ),
            (
                Command::SwitchPane,
                rust_i18n::t!("palette.switch_pane").to_string(),
            ),
            (
                Command::ShowShowcase,
                rust_i18n::t!("palette.showcase").to_string(),
            ),
            (Command::Quit, rust_i18n::t!("palette.quit").to_string()),
        ];
        let state = self.command_palette.clone();
        let weak = self.downgrade(cx);
        let initial_focus = Cell::new(true);
        self.command_palette
            .update(cx, |state, cx| state.set_query("", window, cx));

        window.open_dialog(cx, move |dialog, window, cx| {
            if initial_focus.replace(false) {
                let focus_handle = state.read(cx).focus_handle(cx);
                focus_handle.focus(window, cx);
            }

            let labels: Vec<String> = commands.iter().map(|(_, label)| label.clone()).collect();
            let entries: Vec<Command> = commands.iter().map(|(command, _)| *command).collect();
            let weak = weak.clone();
            let placeholder = rust_i18n::t!("palette.placeholder").to_string();

            dialog
                .title(dialogs::title(rust_i18n::t!("palette.title").to_string()))
                .close_button(false)
                .child(
                    CommandPalette::new(&state)
                        .bordered(false)
                        .placeholder(placeholder)
                        .items(
                            labels
                                .into_iter()
                                .map(|label| CommandItem::new().label(label)),
                        )
                        .empty(|_, _, cx| {
                            div()
                                .text_body()
                                .text_color(cx.theme().muted_foreground)
                                .child(rust_i18n::t!("palette.empty").to_string())
                        })
                        .on_confirm(move |index, window, cx| {
                            let Some(command) = entries.get(index.row).copied() else {
                                return;
                            };
                            window.close_dialog(cx);
                            weak.update(cx, |this, cx| {
                                this.run_command(command, window, cx);
                            })
                            .ok();
                        }),
                )
        });
    }

    pub(crate) fn activate_tab(&mut self, side: PaneSide, index: usize, cx: &mut Context<Self>) {
        self.state.pane_mut(side).activate_tab(index);
        self.reload(side, cx);
    }

    pub(crate) fn retry_sandbox(&mut self, cx: &mut Context<Self>) {
        if !self.options.sandbox_enabled {
            return;
        }
        match Sandbox::open_or_create(&self.options.sandbox_root) {
            Ok(sandbox) => {
                let root = sandbox.root().to_path_buf();
                self.boundary = Some(Boundary::Sandbox(sandbox));
                self.startup_error = None;
                let sides = [PaneSide::Left, PaneSide::Right];
                for side in sides {
                    self.state.pane_mut(side).tab_mut().enter(root.clone());
                }
                self.reload(PaneSide::Left, cx);
                self.reload(PaneSide::Right, cx);
            }
            Err(error) => {
                self.startup_error = Some(error);
                cx.notify();
            }
        }
    }

    // --- Операции и диалоги ----------------------------------------------

    pub(crate) fn busy_snapshot(&self) -> Option<JobSnapshot> {
        if let Some(job) = &self.active_job {
            return Some(job.snapshot());
        }
        if self.notice.is_some() {
            return None;
        }
        self.background_jobs.first().map(JobHandle::snapshot)
    }

    pub(crate) fn busy_cancellable(&self) -> bool {
        self.active_job.as_ref().is_some_and(|job| {
            !matches!(
                job.kind(),
                JobKind::CheckConflicts | JobKind::Rename | JobKind::Create
            )
        })
    }

    pub(crate) fn notice(&self) -> Option<(&str, bool)> {
        self.notice
            .as_ref()
            .map(|notice| (notice.text.as_str(), notice.error))
    }

    pub(crate) fn cancel_operation(&mut self) {
        if let Some(job) = &self.active_job {
            job.cancel();
        }
    }

    fn set_notice(&mut self, text: String, error: bool, cx: &mut Context<Self>) {
        self.notice = Some(Notice { text, error });
        cx.notify();
    }

    fn start_operation<F>(
        &mut self,
        kind: JobKind,
        label: String,
        operation: F,
        cx: &mut Context<Self>,
    ) where
        F: for<'a> FnOnce(&Boundary, &mut OpContext<'a>) -> Result<OpOutcome, FsError>
            + Send
            + 'static,
    {
        let operation: PendingJob = PendingJob {
            kind,
            label,
            operation: Box::new(operation),
        };
        if self.active_job.is_some() {
            self.pending_jobs.push_back(operation);
            cx.notify();
            return;
        }
        self.run_operation(operation, cx);
    }

    fn run_operation(&mut self, pending: PendingJob, cx: &mut Context<Self>) {
        let Some(boundary) = self.boundary.clone() else {
            return;
        };
        let job = JobHandle::new(pending.kind, JobLane::Interactive, pending.label);
        job.set_status(JobStatus::Running);
        self.active_job = Some(job.clone());
        self.notice = None;
        cx.notify();

        let cancel = job.cancel_token();
        let progress_job = job.clone();
        let poll_job = job.clone();
        let operation = pending.operation;
        let task = cx.background_spawn(async move {
            let mut report = move |progress: JobProgress| progress_job.report(progress);
            let mut context = OpContext::new(&cancel, &mut report);
            operation(&boundary, &mut context)
        });

        cx.spawn(async move |this, cx| {
            let result = task.await;
            this.update(cx, |this, cx| this.finish_operation(result, cx))
                .ok();
        })
        .detach();

        // Прогресс пишется в общий `JobHandle` из фонового потока; кадр
        // обновляем опросом, пока эта задача остаётся активной.
        cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor()
                    .timer(Duration::from_millis(100))
                    .await;
                let active = this.update(cx, |this, cx| {
                    let same = this
                        .active_job
                        .as_ref()
                        .is_some_and(|job| job.id() == poll_job.id());
                    if same {
                        cx.notify();
                    }
                    same
                });
                if !matches!(active, Ok(true)) {
                    break;
                }
            }
        })
        .detach();
    }

    fn start_next_job(&mut self, cx: &mut Context<Self>) {
        if self.active_job.is_some() {
            return;
        }
        if let Some(pending) = self.pending_jobs.pop_front() {
            self.run_operation(pending, cx);
        }
    }

    fn finish_operation(&mut self, result: Result<OpOutcome, FsError>, cx: &mut Context<Self>) {
        let job = self.active_job.take();
        if let Some(job) = &job {
            job.set_status(match &result {
                Ok(_) => JobStatus::Done,
                Err(FsError::Canceled) => JobStatus::Cancelled,
                Err(_) => JobStatus::Failed,
            });
        }
        match result {
            Ok(outcome) => {
                let action = job
                    .as_ref()
                    .map(|job| job.snapshot().label)
                    .unwrap_or_default();
                let text = if outcome.skipped > 0 {
                    rust_i18n::t!(
                        "notice.done_skipped",
                        action = action,
                        count = outcome.items(),
                        skipped = outcome.skipped
                    )
                    .to_string()
                } else {
                    rust_i18n::t!("notice.done", action = action, count = outcome.items())
                        .to_string()
                };
                self.notice = Some(Notice { text, error: false });
                // Свои же записи не должны вызвать ещё одно перечитывание:
                // результат операции уже перечитывает обе панели ниже.
                if let Some(watcher) = self.watcher.as_ref() {
                    watcher.take_dirty();
                }
                self.reload(PaneSide::Left, cx);
                self.reload(PaneSide::Right, cx);
            }
            Err(error) => {
                self.notice = Some(Notice {
                    text: error_message(&error),
                    error: true,
                });
            }
        }
        cx.notify();
        self.start_next_job(cx);
    }

    fn validated_name(&mut self, name: &str, cx: &mut Context<Self>) -> Option<String> {
        let name = name.trim();
        match validate_name(name) {
            Ok(()) => Some(name.to_string()),
            Err(error) => {
                let key = match error {
                    fm_core::entry::NameError::Empty => "error.name_empty",
                    fm_core::entry::NameError::Reserved => "error.name_reserved",
                    fm_core::entry::NameError::InvalidCharacter => "error.name_invalid",
                };
                self.set_notice(rust_i18n::t!(key).to_string(), true, cx);
                None
            }
        }
    }

    fn rename_entry(
        &mut self,
        path: PathBuf,
        name: String,
        directory: bool,
        cx: &mut Context<Self>,
    ) {
        let Some(name) = self.validated_name(&name, cx) else {
            return;
        };
        let Some(parent) = path.parent() else {
            return;
        };
        let target = parent.join(&name);
        if target == path {
            return;
        }

        let side = self.state.active();
        self.pending_select[side.index()] = Some(name);
        let label = rust_i18n::t!("command.rename").to_string();
        self.start_operation(
            JobKind::Rename,
            label,
            move |sandbox, _| {
                ops::rename(sandbox, &path, &target).map(|_| {
                    if directory {
                        OpOutcome {
                            dirs: 1,
                            ..OpOutcome::default()
                        }
                    } else {
                        OpOutcome {
                            files: 1,
                            ..OpOutcome::default()
                        }
                    }
                })
            },
            cx,
        );
    }

    fn create_entry(&mut self, name: String, directory: bool, cx: &mut Context<Self>) {
        let Some(name) = self.validated_name(&name, cx) else {
            return;
        };
        let side = self.state.active();
        let Some(parent) = self.state.pane(side).tab().path().map(Path::to_path_buf) else {
            return;
        };
        let target = parent.join(&name);
        self.pending_select[side.index()] = Some(name);

        let label = if directory {
            rust_i18n::t!("command.create_dir").to_string()
        } else {
            rust_i18n::t!("command.create_file").to_string()
        };
        self.start_operation(
            JobKind::Create,
            label,
            move |sandbox, _| {
                if directory {
                    ops::create_dir(sandbox, &target).map(|_| OpOutcome {
                        dirs: 1,
                        ..OpOutcome::default()
                    })
                } else {
                    ops::create_file(sandbox, &target).map(|_| OpOutcome {
                        files: 1,
                        ..OpOutcome::default()
                    })
                }
            },
            cx,
        );
    }

    fn delete_entries(&mut self, paths: Vec<PathBuf>, cx: &mut Context<Self>) {
        let label = rust_i18n::t!("command.delete").to_string();
        self.start_operation(
            JobKind::Delete,
            label,
            move |sandbox, context| ops::delete_with(sandbox, &paths, context),
            cx,
        );
    }

    fn start_transfer(
        &mut self,
        sources: Vec<PathBuf>,
        target: PathBuf,
        move_mode: bool,
        policy: ConflictPolicy,
        cx: &mut Context<Self>,
    ) {
        let label = if move_mode {
            rust_i18n::t!("command.move").to_string()
        } else {
            rust_i18n::t!("command.copy").to_string()
        };
        let kind = if move_mode {
            JobKind::Move
        } else {
            JobKind::Copy
        };
        self.start_operation(
            kind,
            label,
            move |sandbox, context| {
                if move_mode {
                    ops::move_entries_with(sandbox, &sources, &target, policy, context)
                } else {
                    ops::copy_with(sandbox, &sources, &target, policy, context)
                }
            },
            cx,
        );
    }

    /// Проверяет конфликты в фоне и открывает диалог, если они есть.
    fn request_transfer(
        &mut self,
        sources: Vec<PathBuf>,
        target: PathBuf,
        move_mode: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.active_job.is_some() {
            return;
        }
        let Some(boundary) = self.boundary.clone() else {
            return;
        };
        let job = JobHandle::new(
            JobKind::CheckConflicts,
            JobLane::Interactive,
            rust_i18n::t!("notice.checking_conflicts").to_string(),
        );
        job.set_status(JobStatus::Running);
        self.active_job = Some(job.clone());
        self.notice = None;
        cx.notify();

        let check_sources = sources.clone();
        let check_target = target.clone();
        let task = cx.background_spawn(async move {
            ops::find_conflicts(&boundary, &check_sources, &check_target)
        });

        cx.spawn_in(window, async move |this, cx| {
            let result = task.await;
            this.update_in(cx, |this, window, cx| {
                this.active_job = None;
                job.set_status(if result.is_ok() {
                    JobStatus::Done
                } else {
                    JobStatus::Failed
                });
                match result {
                    Err(error) => this.set_notice(error_message(&error), true, cx),
                    Ok(conflicts) if conflicts.is_empty() => {
                        this.start_transfer(sources, target, move_mode, ConflictPolicy::Rename, cx);
                    }
                    Ok(conflicts) => {
                        this.open_conflict_dialog(
                            conflicts, sources, target, move_mode, window, cx,
                        );
                        cx.notify();
                    }
                }
            })
            .ok();
        })
        .detach();
    }

    fn open_conflict_dialog(
        &mut self,
        conflicts: Vec<PathBuf>,
        sources: Vec<PathBuf>,
        target: PathBuf,
        move_mode: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let count = conflicts.len();
        let names: Vec<String> = conflicts
            .iter()
            .filter_map(|path| {
                path.file_name()
                    .map(|name| name.to_string_lossy().into_owned())
            })
            .collect();
        let title = if count == 1 && !names.is_empty() {
            rust_i18n::t!("dialog.conflict.one", name = names[0].clone()).to_string()
        } else {
            rust_i18n::t!("dialog.conflict.many", count = count).to_string()
        };
        let description = rust_i18n::t!("dialog.conflict.hint").to_string();
        let more = rust_i18n::t!(
            "dialog.conflict.more",
            count = names.len().saturating_sub(5)
        )
        .to_string();
        let cancel_text = rust_i18n::t!("common.cancel").to_string();
        let skip_text = rust_i18n::t!("dialog.conflict.skip").to_string();
        let rename_text = rust_i18n::t!("dialog.conflict.rename").to_string();
        let overwrite_text = rust_i18n::t!("dialog.conflict.overwrite").to_string();
        let weak = self.downgrade(cx);
        let target_label = rust_i18n::t!(
            "dialog.conflict.target",
            path = fm_fs::platform::display_path(&target)
        )
        .to_string();

        window.open_dialog(cx, move |dialog, _, cx| {
            let muted = cx.theme().muted_foreground;
            let button_width = theme::button_width();
            let skip_weak = weak.clone();
            let skip_sources = sources.clone();
            let skip_target = target.clone();
            let rename_weak = weak.clone();
            let rename_sources = sources.clone();
            let rename_target = target.clone();
            let overwrite_weak = weak.clone();
            let overwrite_sources = sources.clone();
            let overwrite_target = target.clone();

            let mut body = v_flex()
                .gap_2()
                .text_body()
                .child(div().text_color(muted).child(target_label.clone()));
            if names.len() > 1 {
                body = body.child(v_flex().gap_1().children(names.iter().take(5).map(|name| {
                    div()
                        .w_full()
                        .truncate()
                        .text_color(muted)
                        .child(name.clone())
                })));
                if names.len() > 5 {
                    body = body.child(div().text_color(muted).child(more.clone()));
                }
            }
            let body = body.child(div().child(description.clone()));

            dialog
                .title(dialogs::title(title.clone()))
                .child(body)
                .footer(
                    DialogFooter::new()
                        .gap_2()
                        .child(
                            Button::new("conflict-cancel")
                                .small()
                                .outline()
                                .w(button_width)
                                .label(cancel_text.clone())
                                .on_click(|_, window, cx| window.close_dialog(cx)),
                        )
                        .child(
                            Button::new("conflict-skip")
                                .small()
                                .w(button_width)
                                .label(skip_text.clone())
                                .on_click(move |_, window, cx| {
                                    skip_weak
                                        .update(cx, |this, cx| {
                                            this.start_transfer(
                                                skip_sources.clone(),
                                                skip_target.clone(),
                                                move_mode,
                                                ConflictPolicy::Skip,
                                                cx,
                                            );
                                        })
                                        .ok();
                                    window.close_dialog(cx);
                                }),
                        )
                        .child(
                            Button::new("conflict-rename")
                                .small()
                                .primary()
                                .w(button_width)
                                .label(rename_text.clone())
                                .on_click(move |_, window, cx| {
                                    rename_weak
                                        .update(cx, |this, cx| {
                                            this.start_transfer(
                                                rename_sources.clone(),
                                                rename_target.clone(),
                                                move_mode,
                                                ConflictPolicy::Rename,
                                                cx,
                                            );
                                        })
                                        .ok();
                                    window.close_dialog(cx);
                                }),
                        )
                        .child(
                            Button::new("conflict-overwrite")
                                .small()
                                .danger()
                                .w(button_width)
                                .label(overwrite_text.clone())
                                .on_click(move |_, window, cx| {
                                    overwrite_weak
                                        .update(cx, |this, cx| {
                                            this.start_transfer(
                                                overwrite_sources.clone(),
                                                overwrite_target.clone(),
                                                move_mode,
                                                ConflictPolicy::Overwrite,
                                                cx,
                                            );
                                        })
                                        .ok();
                                    window.close_dialog(cx);
                                }),
                        ),
                )
        });
    }

    fn open_rename(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let side = self.state.active();
        let Some(entry) = self.state.pane(side).tab().current() else {
            return;
        };
        if entry.is_parent() {
            return;
        }
        let path = entry.path().to_path_buf();
        let value = entry.name().to_string();
        let directory = entry.is_dir();

        let input = cx.new(|cx| InputState::new(window, cx).default_value(value));
        let weak = self.downgrade(cx);
        let initial = Cell::new(true);
        let title = rust_i18n::t!("dialog.rename.title").to_string();
        let confirm = rust_i18n::t!("common.rename").to_string();

        window.open_dialog(cx, move |dialog, window, cx| {
            if initial.replace(false) {
                input.focus_handle(cx).focus(window, cx);
            }
            let typed = input.clone();
            let weak = weak.clone();
            let path = path.clone();
            dialog
                .title(dialogs::title(title.clone()))
                .child(Input::new(&input).small().cleanable(true))
                .footer(dialogs::footer(confirm.clone(), move |_, cx| {
                    let name = typed.read(cx).value().to_string();
                    weak.update(cx, |this, cx| {
                        this.rename_entry(path.clone(), name, directory, cx);
                    })
                    .ok();
                }))
        });
    }

    fn open_create(&mut self, directory: bool, window: &mut Window, cx: &mut Context<Self>) {
        let (title, placeholder, confirm) = if directory {
            (
                rust_i18n::t!("dialog.create_dir.title").to_string(),
                rust_i18n::t!("dialog.create_dir.placeholder").to_string(),
                rust_i18n::t!("common.create").to_string(),
            )
        } else {
            (
                rust_i18n::t!("dialog.create_file.title").to_string(),
                rust_i18n::t!("dialog.create_file.placeholder").to_string(),
                rust_i18n::t!("common.create").to_string(),
            )
        };

        let input = cx.new(|cx| InputState::new(window, cx).placeholder(placeholder));
        let weak = self.downgrade(cx);
        let initial = Cell::new(true);

        window.open_dialog(cx, move |dialog, window, cx| {
            if initial.replace(false) {
                input.focus_handle(cx).focus(window, cx);
            }
            let typed = input.clone();
            let weak = weak.clone();
            dialog
                .title(dialogs::title(title.clone()))
                .child(Input::new(&input).small().cleanable(true))
                .footer(dialogs::footer(confirm.clone(), move |_, cx| {
                    let name = typed.read(cx).value().to_string();
                    weak.update(cx, |this, cx| this.create_entry(name, directory, cx))
                        .ok();
                }))
        });
    }

    fn open_delete(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let side = self.state.active();
        let targets = self.state.pane(side).tab().targets();
        if targets.is_empty() {
            return;
        }

        let title = if targets.len() == 1 {
            let name = targets[0]
                .file_name()
                .map(|name| name.to_string_lossy().into_owned())
                .unwrap_or_default();
            rust_i18n::t!("dialog.delete.one", name = name).to_string()
        } else {
            rust_i18n::t!("dialog.delete.many", count = targets.len()).to_string()
        };
        let description = rust_i18n::t!("dialog.delete.description").to_string();
        let ok_text = rust_i18n::t!("common.delete").to_string();
        let cancel_text = rust_i18n::t!("common.cancel").to_string();
        let weak = self.downgrade(cx);

        window.open_alert_dialog(cx, move |alert, _, _| {
            let weak = weak.clone();
            let paths = targets.clone();
            alert
                .title(dialogs::title(title.clone()))
                .description(description.clone())
                .confirm()
                .ok_text(ok_text.clone())
                .ok_variant(ButtonVariant::Danger)
                .cancel_text(cancel_text.clone())
                .on_ok(move |_, _, cx| {
                    weak.update(cx, |this, cx| this.delete_entries(paths.clone(), cx))
                        .ok();
                    true
                })
        });
    }

    fn open_transfer(&mut self, move_mode: bool, window: &mut Window, cx: &mut Context<Self>) {
        let side = self.state.active();
        let sources = self.state.pane(side).tab().targets();
        if sources.is_empty() {
            return;
        }
        let Some(target) = self.state.target_dir() else {
            return;
        };
        let target_dir = fm_fs::platform::display_path(target);
        let (title, confirm) = if move_mode {
            (
                rust_i18n::t!("dialog.move.title").to_string(),
                rust_i18n::t!("common.move").to_string(),
            )
        } else {
            (
                rust_i18n::t!("dialog.copy.title").to_string(),
                rust_i18n::t!("common.copy").to_string(),
            )
        };
        let label = rust_i18n::t!("dialog.target.label").to_string();

        let input = cx.new(|cx| InputState::new(window, cx).default_value(target_dir));
        let weak = self.downgrade(cx);
        let initial = Cell::new(true);

        window.open_dialog(cx, move |dialog, window, cx| {
            if initial.replace(false) {
                input.focus_handle(cx).focus(window, cx);
            }
            let typed = input.clone();
            let weak = weak.clone();
            let sources = sources.clone();
            dialog
                .title(dialogs::title(title.clone()))
                .child(
                    v_flex()
                        .gap_2()
                        .child(
                            div()
                                .text_color(cx.theme().muted_foreground)
                                .child(label.clone()),
                        )
                        .child(Input::new(&input).small().cleanable(true)),
                )
                .footer(dialogs::footer(confirm.clone(), move |window, cx| {
                    let target = PathBuf::from(typed.read(cx).value().trim());
                    weak.update(cx, |this, cx| {
                        this.request_transfer(sources.clone(), target, move_mode, window, cx);
                    })
                    .ok();
                }))
        });
    }

    // --- Обработчики действий --------------------------------------------

    fn on_cursor_up(&mut self, _: &CursorUp, _: &mut Window, cx: &mut Context<Self>) {
        self.move_cursor(-1, false, cx);
    }

    fn on_cursor_down(&mut self, _: &CursorDown, _: &mut Window, cx: &mut Context<Self>) {
        self.move_cursor(1, false, cx);
    }

    fn on_cursor_first(&mut self, _: &CursorFirst, _: &mut Window, cx: &mut Context<Self>) {
        let side = self.state.active();
        self.state.active_pane_mut().tab_mut().move_first(false);
        self.cursor_changed(side, cx);
    }

    fn on_cursor_last(&mut self, _: &CursorLast, _: &mut Window, cx: &mut Context<Self>) {
        let side = self.state.active();
        self.state.active_pane_mut().tab_mut().move_last(false);
        self.cursor_changed(side, cx);
    }

    fn on_page_up(&mut self, _: &PageUp, window: &mut Window, cx: &mut Context<Self>) {
        let page = self.page_size(window);
        self.move_cursor(-page, false, cx);
    }

    fn on_page_down(&mut self, _: &PageDown, window: &mut Window, cx: &mut Context<Self>) {
        let page = self.page_size(window);
        self.move_cursor(page, false, cx);
    }

    fn on_extend_up(&mut self, _: &ExtendUp, _: &mut Window, cx: &mut Context<Self>) {
        self.move_cursor(-1, true, cx);
    }

    fn on_extend_down(&mut self, _: &ExtendDown, _: &mut Window, cx: &mut Context<Self>) {
        self.move_cursor(1, true, cx);
    }

    fn on_extend_page_up(&mut self, _: &ExtendPageUp, window: &mut Window, cx: &mut Context<Self>) {
        let page = self.page_size(window);
        self.move_cursor(-page, true, cx);
    }

    fn on_extend_page_down(
        &mut self,
        _: &ExtendPageDown,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let page = self.page_size(window);
        self.move_cursor(page, true, cx);
    }

    fn on_activate(&mut self, _: &Activate, window: &mut Window, cx: &mut Context<Self>) {
        self.activate(window, cx);
    }

    fn on_leave(&mut self, _: &Leave, _: &mut Window, cx: &mut Context<Self>) {
        self.go_up(cx);
    }

    fn on_refresh(&mut self, _: &Refresh, _: &mut Window, cx: &mut Context<Self>) {
        let side = self.state.active();
        self.reload(side, cx);
    }

    fn on_back(&mut self, _: &GoBack, _: &mut Window, cx: &mut Context<Self>) {
        self.go_back(cx);
    }

    fn on_forward(&mut self, _: &GoForward, _: &mut Window, cx: &mut Context<Self>) {
        self.go_forward(cx);
    }

    fn on_switch_pane(&mut self, _: &SwitchPane, _: &mut Window, cx: &mut Context<Self>) {
        self.switch_active(cx);
    }

    fn on_drive_left(&mut self, _: &DriveLeft, window: &mut Window, cx: &mut Context<Self>) {
        self.toggle_drive_menu(PaneSide::Left, window, cx);
    }

    fn on_drive_right(&mut self, _: &DriveRight, window: &mut Window, cx: &mut Context<Self>) {
        self.toggle_drive_menu(PaneSide::Right, window, cx);
    }

    fn toggle_mark(&mut self, cx: &mut Context<Self>) {
        let side = self.state.active();
        self.state.active_pane_mut().tab_mut().toggle_mark();
        self.cursor_changed(side, cx);
    }

    fn mark_all(&mut self, cx: &mut Context<Self>) {
        self.state.active_pane_mut().tab_mut().mark_all();
        cx.notify();
    }

    fn clear_marks(&mut self, cx: &mut Context<Self>) {
        self.state.active_pane_mut().tab_mut().clear_marks();
        cx.notify();
    }

    fn invert_marks(&mut self, cx: &mut Context<Self>) {
        self.state.active_pane_mut().tab_mut().invert_marks();
        cx.notify();
    }

    fn new_tab(&mut self, cx: &mut Context<Self>) {
        let side = self.state.active();
        let tab = self.state.pane(side).tab();
        let path = tab
            .path()
            .map(Path::to_path_buf)
            .or_else(|| tab.source().base_path().map(Path::to_path_buf))
            .unwrap_or_else(|| tab.boundary().to_path_buf());
        let boundary = tab.boundary().to_path_buf();
        self.state.pane_mut(side).open_tab(path, boundary);
        self.reload(side, cx);
    }

    fn close_active_tab(&mut self, cx: &mut Context<Self>) {
        let side = self.state.active();
        let active = self.state.pane(side).active_ix();
        self.close_tab_at(side, active, cx);
    }

    fn next_tab(&mut self, cx: &mut Context<Self>) {
        let side = self.state.active();
        self.state.pane_mut(side).next_tab();
        self.reload(side, cx);
    }

    fn previous_tab(&mut self, cx: &mut Context<Self>) {
        let side = self.state.active();
        self.state.pane_mut(side).previous_tab();
        self.reload(side, cx);
    }

    fn focus_filter(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let side = self.state.active();
        let query = self.state.pane(side).tab().filter().query().to_string();
        self.filter_visible = true;
        self.filter
            .update(cx, |state, cx| state.set_value(query, window, cx));
        let handle = self.filter.read(cx).focus_handle(cx);
        handle.focus(window, cx);
        cx.notify();
    }

    fn on_toggle_mark(&mut self, _: &ToggleMark, _: &mut Window, cx: &mut Context<Self>) {
        self.toggle_mark(cx);
    }

    fn on_calculate_size(&mut self, _: &CalculateSize, _: &mut Window, cx: &mut Context<Self>) {
        let side = self.state.active();
        let Some(entry) = self.state.pane(side).tab().current() else {
            return;
        };
        if entry.is_parent() || !entry.is_dir() {
            return;
        }
        self.measure_sizes(vec![entry.path().to_path_buf()], cx);
    }

    fn on_calculate_all_sizes(
        &mut self,
        _: &CalculateAllSizes,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let side = self.state.active();
        let paths: Vec<PathBuf> = self
            .state
            .pane(side)
            .tab()
            .rows()
            .iter()
            .filter(|entry| entry.is_dir() && !entry.is_parent())
            .map(|entry| entry.path().to_path_buf())
            .collect();
        self.measure_sizes(paths, cx);
    }

    fn on_mark_all(&mut self, _: &MarkAll, _: &mut Window, cx: &mut Context<Self>) {
        self.mark_all(cx);
    }

    fn on_clear_marks(&mut self, _: &ClearMarks, _: &mut Window, cx: &mut Context<Self>) {
        self.clear_marks(cx);
    }

    fn on_invert_marks(&mut self, _: &InvertMarks, _: &mut Window, cx: &mut Context<Self>) {
        self.invert_marks(cx);
    }

    fn on_quit(&mut self, _: &Quit, window: &mut Window, _: &mut Context<Self>) {
        window.remove_window();
    }

    fn on_new_tab(&mut self, _: &NewTab, _: &mut Window, cx: &mut Context<Self>) {
        self.new_tab(cx);
    }

    /// Закрывает вкладку по индексу; перечитывает панель, если сменился источник.
    pub(crate) fn close_tab_at(&mut self, side: PaneSide, index: usize, cx: &mut Context<Self>) {
        let pane = self.state.pane_mut(side);
        let source_before = pane.tab().source().clone();
        if !pane.close_tab(index) {
            return;
        }
        let source_after = pane.tab().source().clone();
        if source_after != source_before {
            self.reload(side, cx);
        } else {
            cx.notify();
        }
    }

    fn on_close_tab(&mut self, _: &CloseTab, _: &mut Window, cx: &mut Context<Self>) {
        self.close_active_tab(cx);
    }

    fn on_next_tab(&mut self, _: &NextTab, _: &mut Window, cx: &mut Context<Self>) {
        self.next_tab(cx);
    }

    fn on_previous_tab(&mut self, _: &PreviousTab, _: &mut Window, cx: &mut Context<Self>) {
        self.previous_tab(cx);
    }

    fn sort_by(&mut self, key: SortKey, cx: &mut Context<Self>) {
        let side = self.state.active();
        self.sort_column(side, key, cx);
    }

    /// Клик по заголовку колонки: панель становится активной и сортирует список.
    pub(crate) fn click_column(
        &mut self,
        side: PaneSide,
        key: SortKey,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.state.set_active(side);
        window.focus(&self.focus_handle, cx);
        self.sort_column(side, key, cx);
    }

    fn sort_column(&mut self, side: PaneSide, key: SortKey, cx: &mut Context<Self>) {
        self.state.pane_mut(side).tab_mut().toggle_sort(key);
        self.cursor_changed(side, cx);
    }

    fn on_sort_by_name(&mut self, _: &SortByName, _: &mut Window, cx: &mut Context<Self>) {
        self.sort_by(SortKey::Name, cx);
    }

    fn on_sort_by_size(&mut self, _: &SortBySize, _: &mut Window, cx: &mut Context<Self>) {
        self.sort_by(SortKey::Size, cx);
    }

    fn on_sort_by_modified(&mut self, _: &SortByModified, _: &mut Window, cx: &mut Context<Self>) {
        self.sort_by(SortKey::Modified, cx);
    }

    fn on_sort_by_kind(&mut self, _: &SortByKind, _: &mut Window, cx: &mut Context<Self>) {
        self.sort_by(SortKey::Kind, cx);
    }

    fn on_rename(&mut self, _: &Rename, window: &mut Window, cx: &mut Context<Self>) {
        self.open_rename(window, cx);
    }

    fn on_copy(&mut self, _: &Copy, window: &mut Window, cx: &mut Context<Self>) {
        self.open_transfer(false, window, cx);
    }

    fn on_move(&mut self, _: &Move, window: &mut Window, cx: &mut Context<Self>) {
        self.open_transfer(true, window, cx);
    }

    fn on_create_dir(&mut self, _: &CreateDir, window: &mut Window, cx: &mut Context<Self>) {
        self.open_create(true, window, cx);
    }

    fn on_create_file(&mut self, _: &CreateFile, window: &mut Window, cx: &mut Context<Self>) {
        self.open_create(false, window, cx);
    }

    fn on_delete(&mut self, _: &Delete, window: &mut Window, cx: &mut Context<Self>) {
        self.open_delete(window, cx);
    }

    fn on_toggle_showcase(&mut self, _: &ToggleShowcase, _: &mut Window, cx: &mut Context<Self>) {
        self.showcase_open = !self.showcase_open;
        cx.notify();
    }

    fn on_close_showcase(
        &mut self,
        _: &CloseShowcase,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.showcase_open {
            self.showcase_open = false;
        } else if self.filter_visible {
            self.filter_visible = false;
            let side = self.state.active();
            self.state.pane_mut(side).tab_mut().clear_filter();
            self.filter
                .update(cx, |state, cx| state.set_value("", window, cx));
            window.focus(&self.focus_handle, cx);
        }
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

        let open: HashSet<_> = cx
            .windows()
            .iter()
            .map(|handle| handle.window_id())
            .collect();
        self.viewers
            .retain(|viewer| open.contains(&viewer.window.window_id()));

        if let Some(existing) = self.viewers.iter().find(|viewer| viewer.path == path) {
            let view = existing.view.clone();
            let _ = existing.window.update(cx, |_, window, cx| {
                window.activate_window();
                view.update(cx, |view, cx| view.focus(window, cx));
            });
            return;
        }

        let view_boundary = boundary.clone();
        let view_path = path.clone();
        let result = gpui_kit::open_window(
            WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(Bounds::centered(
                    None,
                    size(theme::viewer_window_width(), theme::viewer_window_height()),
                    cx,
                ))),
                ..WindowOptions::default()
            },
            cx,
            move |window, cx| {
                window.set_window_title(&format!("{title} — Total Navigator"));
                cx.new(|cx| ViewerWindow::new(window, cx, view_boundary, view_path))
            },
        );

        match result {
            Ok((window, view)) => self.viewers.push(OpenViewer { path, window, view }),
            Err(error) => {
                let message =
                    rust_i18n::t!("viewer.open_failed", message = error.to_string()).to_string();
                self.set_notice(message, true, cx);
            }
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

        let open: HashSet<_> = cx
            .windows()
            .iter()
            .map(|handle| handle.window_id())
            .collect();
        self.editors
            .retain(|editor| open.contains(&editor.window.window_id()));

        if let Some(existing) = self.editors.iter().find(|editor| editor.path == path) {
            let view = existing.view.clone();
            let _ = existing.window.update(cx, |_, window, cx| {
                window.activate_window();
                view.update(cx, |view, cx| view.focus(window, cx));
            });
            return;
        }

        let view_boundary = boundary.clone();
        let view_path = path.clone();
        let result = gpui_kit::open_window(
            WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(Bounds::centered(
                    None,
                    size(theme::editor_window_width(), theme::editor_window_height()),
                    cx,
                ))),
                ..WindowOptions::default()
            },
            cx,
            move |window, cx| {
                window.set_window_title(&format!("{title} — Total Navigator"));
                cx.new(|cx| EditorWindow::new(window, cx, view_boundary, view_path))
            },
        );

        match result {
            Ok((window, view)) => self.editors.push(OpenEditor { path, window, view }),
            Err(error) => {
                let message =
                    rust_i18n::t!("editor.open_failed", message = error.to_string()).to_string();
                self.set_notice(message, true, cx);
            }
        }
    }

    fn on_view(&mut self, _: &View, window: &mut Window, cx: &mut Context<Self>) {
        self.open_viewer(window, cx);
    }

    fn on_edit(&mut self, _: &Edit, window: &mut Window, cx: &mut Context<Self>) {
        self.open_editor(window, cx);
    }

    fn on_toggle_hidden(&mut self, _: &ToggleHidden, _: &mut Window, cx: &mut Context<Self>) {
        self.toggle_hidden(cx);
    }

    fn toggle_hidden(&mut self, cx: &mut Context<Self>) {
        let side = self.state.active();
        let show_hidden = !self.state.pane(side).tab().is_showing_hidden();
        self.state
            .pane_mut(side)
            .tab_mut()
            .set_show_hidden(show_hidden);
        self.cursor_changed(side, cx);
    }

    fn on_toggle_command_palette(
        &mut self,
        _: &ToggleCommandPalette,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.open_command_palette(window, cx);
    }

    fn on_focus_filter(&mut self, _: &FocusFilter, window: &mut Window, cx: &mut Context<Self>) {
        self.focus_filter(window, cx);
    }
}

impl Render for TotalNavigator {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let background = cx.theme().background;
        let foreground = cx.theme().foreground;
        let chrome = if self.showcase_open || self.overlay_open() || self.startup_error.is_some() {
            None
        } else {
            Some(
                v_flex()
                    .child(views::menu_bar::render(self, window, cx))
                    .child(views::toolbar::render(self, window, cx))
                    .into_any_element(),
            )
        };

        let body = if self.showcase_open {
            self.showcase.clone().into_any_element()
        } else if let Some(error) = self.startup_error() {
            views::error_screen::render(error, cx).into_any_element()
        } else {
            let filter_bar = if self.filter_visible {
                Some(views::filter_bar::render(self, cx))
            } else {
                None
            };
            v_flex()
                .flex_1()
                .min_h_0()
                .when_some(filter_bar, |this, bar| this.child(bar))
                .child(
                    h_flex()
                        .flex_1()
                        .min_h_0()
                        .items_stretch()
                        .child(views::pane_view::render_pane(self, PaneSide::Left, cx))
                        .child(views::pane_view::render_pane(self, PaneSide::Right, cx)),
                )
                .into_any_element()
        };

        v_flex()
            .size_full()
            .text_body()
            .key_context(if self.overlay_open() {
                KEY_CONTEXT_OVERLAY
            } else {
                KEY_CONTEXT
            })
            .track_focus(&self.focus_handle)
            .on_action(cx.listener(Self::on_cursor_up))
            .on_action(cx.listener(Self::on_cursor_down))
            .on_action(cx.listener(Self::on_cursor_first))
            .on_action(cx.listener(Self::on_cursor_last))
            .on_action(cx.listener(Self::on_page_up))
            .on_action(cx.listener(Self::on_page_down))
            .on_action(cx.listener(Self::on_extend_up))
            .on_action(cx.listener(Self::on_extend_down))
            .on_action(cx.listener(Self::on_extend_page_up))
            .on_action(cx.listener(Self::on_extend_page_down))
            .on_action(cx.listener(Self::on_activate))
            .on_action(cx.listener(Self::on_leave))
            .on_action(cx.listener(Self::on_refresh))
            .on_action(cx.listener(Self::on_back))
            .on_action(cx.listener(Self::on_forward))
            .on_action(cx.listener(Self::on_switch_pane))
            .on_action(cx.listener(Self::on_drive_left))
            .on_action(cx.listener(Self::on_drive_right))
            .on_action(cx.listener(Self::on_toggle_mark))
            .on_action(cx.listener(Self::on_calculate_size))
            .on_action(cx.listener(Self::on_calculate_all_sizes))
            .on_action(cx.listener(Self::on_mark_all))
            .on_action(cx.listener(Self::on_clear_marks))
            .on_action(cx.listener(Self::on_invert_marks))
            .on_action(cx.listener(Self::on_new_tab))
            .on_action(cx.listener(Self::on_close_tab))
            .on_action(cx.listener(Self::on_next_tab))
            .on_action(cx.listener(Self::on_previous_tab))
            .on_action(cx.listener(Self::on_sort_by_name))
            .on_action(cx.listener(Self::on_sort_by_size))
            .on_action(cx.listener(Self::on_sort_by_modified))
            .on_action(cx.listener(Self::on_sort_by_kind))
            .on_action(cx.listener(Self::on_rename))
            .on_action(cx.listener(Self::on_copy))
            .on_action(cx.listener(Self::on_move))
            .on_action(cx.listener(Self::on_create_dir))
            .on_action(cx.listener(Self::on_create_file))
            .on_action(cx.listener(Self::on_delete))
            .on_action(cx.listener(Self::on_focus_filter))
            .on_action(cx.listener(Self::on_view))
            .on_action(cx.listener(Self::on_edit))
            .on_action(cx.listener(Self::on_toggle_hidden))
            .on_action(cx.listener(Self::on_toggle_showcase))
            .on_action(cx.listener(Self::on_close_showcase))
            .on_action(cx.listener(Self::on_toggle_command_palette))
            .on_action(cx.listener(Self::on_quit))
            .bg(background)
            .text_color(foreground)
            .when_some(chrome, |this, chrome| this.child(chrome))
            .child(body)
            .child(views::status_bar::render(self, cx))
            .child(views::bottom_bar::render(self, cx))
    }
}

fn configured_bindings(
    keys: &[fm_core::config::KeyBindingSpec],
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
fn configured_overlay_bindings(keys: &[fm_core::config::KeyBindingSpec]) -> Vec<KeyBinding> {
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
        Command::NewTab => KeyBinding::new(key, NewTab, Some(context)),
        Command::CloseTab => KeyBinding::new(key, CloseTab, Some(context)),
        Command::NextTab => KeyBinding::new(key, NextTab, Some(context)),
        Command::PreviousTab => KeyBinding::new(key, PreviousTab, Some(context)),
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
        Command::CreateDir => KeyBinding::new(key, CreateDir, Some(context)),
        Command::CreateFile => KeyBinding::new(key, CreateFile, Some(context)),
        Command::View => KeyBinding::new(key, View, Some(context)),
        Command::Edit => KeyBinding::new(key, Edit, Some(context)),
        Command::ShowShowcase => KeyBinding::new(key, ToggleShowcase, Some(context)),
        Command::CloseShowcase => KeyBinding::new(key, CloseShowcase, Some(context)),
        Command::Quit => KeyBinding::new(key, Quit, Some(context)),
        Command::ClearFilter => return None,
        Command::CommandPalette => KeyBinding::new(key, ToggleCommandPalette, Some(context)),
    })
}

fn theme_row_height() -> f32 {
    crate::theme::row_height().0
}
