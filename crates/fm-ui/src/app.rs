//! Главный RootView: две панели, верхняя, статусная и нижняя строки, роутинг шорткатов.

use std::cell::Cell;
use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use fm_core::command::Command;
use fm_core::entry::{SortKey, validate_name};
use fm_core::pane::Activation;
use fm_core::state::{AppState, PaneSide};
use fm_fs::ops::{self, ConflictPolicy, OpOutcome};
use fm_fs::{Boundary, FsError, Sandbox, ScanResult};
use gpui_kit::component::ActiveTheme as _;
use gpui_kit::component::button::{Button, ButtonVariant, ButtonVariants as _};
use gpui_kit::component::command::{Command as CommandPalette, CommandItem, CommandState};
use gpui_kit::component::dialog::DialogFooter;
use gpui_kit::component::input::{Input, InputEvent, InputState, TextareaState};
use gpui_kit::component::{WindowExt as _, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    AppContext as _, Context, Entity, FocusHandle, Focusable as _, InteractiveElement as _,
    IntoElement, KeyBinding, ParentElement as _, Render, ScrollStrategy, Styled as _, Subscription,
    UniformListScrollHandle, WeakEntity, Window, actions, div,
};

use crate::showcase::Showcase;
use crate::theme;
use crate::views;
use crate::views::dialogs;
use crate::views::editor::Editor;
use crate::views::pane_view::error_message;

/// Контекст клавиатуры всего окна.
pub(crate) const KEY_CONTEXT: &str = "TotalNavigator";

/// Контекст, пока открыт просмотрщик или редактор: навигация панелей выключена.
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
    busy: Option<BusyOp>,
    notice: Option<Notice>,
    pending_select: [Option<String>; 2],
    disk_free: [Option<u64>; 2],
    disk_generation: [u64; 2],
    dir_sizes: Rc<HashMap<PathBuf, u64>>,
    dir_size_pending: Rc<HashSet<PathBuf>>,
    filter: Entity<InputState>,
    filter_visible: bool,
    _filter_subscription: Subscription,
    viewer: Option<Viewer>,
    viewer_scroll: UniformListScrollHandle,
    viewer_generation: u64,
    editor: Option<Editor>,
    editor_generation: u64,
    _editor_subscription: Option<Subscription>,
    command_palette: Entity<CommandState>,
}

/// Открытый просмотрщик текста.
pub(crate) struct Viewer {
    pub(crate) title: String,
    pub(crate) lines: Rc<Vec<String>>,
    pub(crate) size: u64,
    pub(crate) truncated: bool,
    pub(crate) loading: bool,
    pub(crate) error: Option<FsError>,
}

/// Длительная операция, которую можно отменить.
struct BusyOp {
    label: String,
    cancel: Arc<AtomicBool>,
    cancellable: bool,
}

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
            KeyBinding::new("ctrl-s", SaveEditor, Some(KEY_CONTEXT)),
            KeyBinding::new("ctrl-s", SaveEditor, Some(KEY_CONTEXT_OVERLAY)),
            KeyBinding::new("space", CalculateSize, Some(KEY_CONTEXT)),
            KeyBinding::new("alt-shift-enter", CalculateAllSizes, Some(KEY_CONTEXT)),
        ]);
        cx.bind_keys(bindings);

        cx.defer_in(window, |this, window, cx| {
            window.focus(&this.focus_handle, cx);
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
            busy: None,
            notice: None,
            pending_select: [None, None],
            disk_free: [None, None],
            disk_generation: [0, 0],
            dir_sizes: Rc::new(HashMap::new()),
            dir_size_pending: Rc::new(HashSet::new()),
            filter,
            filter_visible: false,
            _filter_subscription: filter_subscription,
            viewer: None,
            viewer_scroll: UniformListScrollHandle::new(),
            viewer_generation: 0,
            editor: None,
            editor_generation: 0,
            _editor_subscription: None,
            command_palette,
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

    pub(crate) fn viewer(&self) -> Option<&Viewer> {
        self.viewer.as_ref()
    }

    pub(crate) fn viewer_scroll(&self) -> &UniformListScrollHandle {
        &self.viewer_scroll
    }

    pub(crate) fn editor(&self) -> Option<&Editor> {
        self.editor.as_ref()
    }

    /// Открыт просмотрщик или редактор: список панелей не получает навигацию.
    pub(crate) fn overlay_open(&self) -> bool {
        self.editor.is_some() || self.viewer.is_some()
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
        let path = self.state.pane(side).tab().path().to_path_buf();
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
        self.refresh_disk_free(side, cx);
        cx.notify();
    }

    /// Перечитывает текущий каталог панели в фоне.
    pub(crate) fn reload(&mut self, side: PaneSide, cx: &mut Context<Self>) {
        self.refresh_disk_free(side, cx);
        let Some(boundary) = self.boundary.clone() else {
            return;
        };
        let path = self.state.pane(side).tab().path().to_path_buf();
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
        self.state.pane_mut(side).tab_mut().enter(path);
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
        let task = cx.background_spawn(async move { fm_fs::directory_size(&task_path) });

        cx.spawn(async move |this, cx| {
            let result = task.await;
            this.update(cx, |this, cx| {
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
            Some(Activation::Navigate(path)) => self.navigate(side, path, cx),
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
                .title(rust_i18n::t!("palette.title").to_string())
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

    pub(crate) fn busy_label(&self) -> Option<&str> {
        self.busy.as_ref().map(|busy| busy.label.as_str())
    }

    pub(crate) fn busy_cancellable(&self) -> bool {
        self.busy.as_ref().is_some_and(|busy| busy.cancellable)
    }

    pub(crate) fn notice(&self) -> Option<(&str, bool)> {
        self.notice
            .as_ref()
            .map(|notice| (notice.text.as_str(), notice.error))
    }

    pub(crate) fn cancel_operation(&mut self) {
        if let Some(busy) = &self.busy {
            busy.cancel.store(true, Ordering::Relaxed);
        }
    }

    fn set_notice(&mut self, text: String, error: bool, cx: &mut Context<Self>) {
        self.notice = Some(Notice { text, error });
        cx.notify();
    }

    fn start_operation<F>(&mut self, label: String, operation: F, cx: &mut Context<Self>)
    where
        F: FnOnce(&Boundary, &AtomicBool) -> Result<OpOutcome, FsError> + Send + 'static,
    {
        if self.busy.is_some() {
            return;
        }
        let Some(boundary) = self.boundary.clone() else {
            return;
        };
        let cancel = Arc::new(AtomicBool::new(false));
        self.busy = Some(BusyOp {
            label,
            cancel: cancel.clone(),
            cancellable: true,
        });
        self.notice = None;
        cx.notify();

        let task = cx.background_spawn(async move { operation(&boundary, &cancel) });

        cx.spawn(async move |this, cx| {
            let result = task.await;
            this.update(cx, |this, cx| this.finish_operation(result, cx))
                .ok();
        })
        .detach();
    }

    fn finish_operation(&mut self, result: Result<OpOutcome, FsError>, cx: &mut Context<Self>) {
        let busy = self.busy.take();
        match result {
            Ok(outcome) => {
                let action = busy.map(|busy| busy.label).unwrap_or_default();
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
        let parent = self.state.pane(side).tab().path().to_path_buf();
        let target = parent.join(&name);
        self.pending_select[side.index()] = Some(name);

        let label = if directory {
            rust_i18n::t!("command.create_dir").to_string()
        } else {
            rust_i18n::t!("command.create_file").to_string()
        };
        self.start_operation(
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
        self.start_operation(label, move |sandbox, _| ops::delete(sandbox, &paths), cx);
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
        self.start_operation(
            label,
            move |sandbox, cancel| {
                if move_mode {
                    ops::move_entries(sandbox, &sources, &target, policy, cancel)
                } else {
                    ops::copy(sandbox, &sources, &target, policy, cancel)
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
        if self.busy.is_some() {
            return;
        }
        let Some(boundary) = self.boundary.clone() else {
            return;
        };
        self.busy = Some(BusyOp {
            label: rust_i18n::t!("notice.checking_conflicts").to_string(),
            cancel: Arc::new(AtomicBool::new(false)),
            cancellable: false,
        });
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
                this.busy = None;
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

            dialog.title(title.clone()).child(body).footer(
                DialogFooter::new()
                    .gap_2()
                    .child(
                        Button::new("conflict-cancel")
                            .outline()
                            .w(button_width)
                            .label(cancel_text.clone())
                            .on_click(|_, window, cx| window.close_dialog(cx)),
                    )
                    .child(
                        Button::new("conflict-skip")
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
                .title(title.clone())
                .child(Input::new(&input).cleanable(true))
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
                .title(title.clone())
                .child(Input::new(&input).cleanable(true))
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
                .title(title.clone())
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
        let target_dir = fm_fs::platform::display_path(self.state.target_dir());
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
                .title(title.clone())
                .child(
                    v_flex()
                        .gap_2()
                        .child(
                            div()
                                .text_color(cx.theme().muted_foreground)
                                .child(label.clone()),
                        )
                        .child(Input::new(&input).cleanable(true)),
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

    fn on_toggle_mark(&mut self, _: &ToggleMark, _: &mut Window, cx: &mut Context<Self>) {
        let side = self.state.active();
        self.state.active_pane_mut().tab_mut().toggle_mark();
        self.cursor_changed(side, cx);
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
        self.state.active_pane_mut().tab_mut().mark_all();
        cx.notify();
    }

    fn on_clear_marks(&mut self, _: &ClearMarks, _: &mut Window, cx: &mut Context<Self>) {
        self.state.active_pane_mut().tab_mut().clear_marks();
        cx.notify();
    }

    fn on_invert_marks(&mut self, _: &InvertMarks, _: &mut Window, cx: &mut Context<Self>) {
        self.state.active_pane_mut().tab_mut().invert_marks();
        cx.notify();
    }

    fn on_quit(&mut self, _: &Quit, window: &mut Window, _: &mut Context<Self>) {
        window.remove_window();
    }

    fn on_new_tab(&mut self, _: &NewTab, _: &mut Window, cx: &mut Context<Self>) {
        let side = self.state.active();
        let path = self.state.pane(side).tab().path().to_path_buf();
        let boundary = self.state.pane(side).tab().boundary().to_path_buf();
        self.state.pane_mut(side).open_tab(path, boundary);
        self.reload(side, cx);
    }

    /// Закрывает вкладку по индексу; перечитывает панель, если сменился путь.
    pub(crate) fn close_tab_at(&mut self, side: PaneSide, index: usize, cx: &mut Context<Self>) {
        let pane = self.state.pane_mut(side);
        let path_before = pane.tab().path().to_path_buf();
        if !pane.close_tab(index) {
            return;
        }
        let path_after = pane.tab().path().to_path_buf();
        if path_after != path_before {
            self.reload(side, cx);
        } else {
            cx.notify();
        }
    }

    fn on_close_tab(&mut self, _: &CloseTab, _: &mut Window, cx: &mut Context<Self>) {
        let side = self.state.active();
        let active = self.state.pane(side).active_ix();
        self.close_tab_at(side, active, cx);
    }

    fn on_next_tab(&mut self, _: &NextTab, _: &mut Window, cx: &mut Context<Self>) {
        let side = self.state.active();
        self.state.pane_mut(side).next_tab();
        self.reload(side, cx);
    }

    fn on_previous_tab(&mut self, _: &PreviousTab, _: &mut Window, cx: &mut Context<Self>) {
        let side = self.state.active();
        self.state.pane_mut(side).previous_tab();
        self.reload(side, cx);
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
        if self.editor.is_some() {
            self.close_editor(window, cx);
            return;
        }
        if self.viewer.is_some() {
            self.viewer = None;
        } else if self.showcase_open {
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

    fn open_viewer(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.editor.is_some() {
            return;
        }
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
        let size = entry.size();
        self.viewer_generation = self.viewer_generation.wrapping_add(1);
        let generation = self.viewer_generation;
        self.viewer = Some(Viewer {
            title,
            lines: Rc::new(Vec::new()),
            size,
            truncated: false,
            loading: true,
            error: None,
        });
        self.viewer_scroll.scroll_to_item(0, ScrollStrategy::Top);
        window.focus(&self.focus_handle, cx);
        cx.notify();

        let task = cx.background_spawn(async move {
            fm_fs::read_text_preview(&boundary, &path, fm_fs::PREVIEW_LIMIT)
        });

        cx.spawn(async move |this, cx| {
            let result = task.await;
            this.update(cx, |this, cx| {
                if this.viewer_generation != generation {
                    return;
                }
                if let Some(viewer) = this.viewer.as_mut() {
                    viewer.loading = false;
                    match result {
                        Ok(preview) => {
                            viewer.size = preview.size;
                            viewer.truncated = preview.truncated;
                            viewer.lines =
                                Rc::new(preview.text.lines().map(str::to_string).collect());
                        }
                        Err(error) => viewer.error = Some(error),
                    }
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    fn open_editor(&mut self, window: &mut Window, cx: &mut Context<Self>) {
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
        self.viewer = None;
        self.editor_generation = self.editor_generation.wrapping_add(1);
        let generation = self.editor_generation;

        let textarea = cx.new(|cx| {
            TextareaState::new(window, cx)
                .rows(24)
                .placeholder(rust_i18n::t!("editor.placeholder").to_string())
        });
        let subscription = cx.subscribe(&textarea, |this, _, event: &InputEvent, cx| {
            if let InputEvent::Change = event {
                if let Some(editor) = this.editor.as_mut() {
                    editor.dirty = true;
                }
                cx.notify();
            }
        });
        let handle = textarea.read(cx).focus_handle(cx);

        self.editor = Some(Editor {
            path: path.clone(),
            title,
            textarea,
            dirty: false,
            saving: false,
            loading: true,
            error: None,
        });
        self._editor_subscription = Some(subscription);
        handle.focus(window, cx);
        cx.notify();

        let task = cx.background_spawn(async move {
            fm_fs::read_text_preview(&boundary, &path, fm_fs::EDIT_LIMIT)
        });

        cx.spawn_in(window, async move |this, cx| {
            let result = task.await;
            this.update_in(cx, |this, window, cx| {
                if this.editor_generation != generation {
                    return;
                }
                let Some(editor) = this.editor.as_mut() else {
                    return;
                };
                editor.loading = false;
                match result {
                    Ok(preview) if !preview.truncated => {
                        editor
                            .textarea
                            .update(cx, |state, cx| state.set_value(preview.text, window, cx));
                        editor.dirty = false;
                    }
                    Ok(_) => {
                        editor.error = Some(FsError::Io {
                            path: editor.path.clone(),
                            message: rust_i18n::t!("editor.too_large").to_string(),
                        });
                    }
                    Err(error) => editor.error = Some(error),
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    fn save_editor(&mut self, cx: &mut Context<Self>) {
        let Some(editor) = self.editor.as_ref() else {
            return;
        };
        if editor.saving || editor.loading {
            return;
        }
        let path = editor.path.clone();
        let text = editor.textarea.read(cx).value().to_string();
        let Some(boundary) = self.boundary.clone() else {
            return;
        };
        let generation = self.editor_generation;

        if let Some(editor) = self.editor.as_mut() {
            editor.saving = true;
            editor.error = None;
        }
        cx.notify();

        let task = cx.background_spawn(async move { ops::write_text(&boundary, &path, &text) });

        cx.spawn(async move |this, cx| {
            let result = task.await;
            this.update(cx, |this, cx| {
                if this.editor_generation != generation {
                    return;
                }
                let mut saved = false;
                if let Some(editor) = this.editor.as_mut() {
                    editor.saving = false;
                    match result {
                        Ok(_) => {
                            editor.dirty = false;
                            this.notice = Some(Notice {
                                text: rust_i18n::t!("editor.saved").to_string(),
                                error: false,
                            });
                            saved = true;
                        }
                        Err(error) => editor.error = Some(error),
                    }
                }
                if saved {
                    // Размер и дата изменения в панелях должны обновиться.
                    this.reload(PaneSide::Left, cx);
                    this.reload(PaneSide::Right, cx);
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    fn close_editor(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(editor) = self.editor.as_ref() else {
            return;
        };
        if !editor.dirty {
            self.editor = None;
            self._editor_subscription = None;
            cx.notify();
            return;
        }

        let weak = self.downgrade(cx);
        window.open_alert_dialog(cx, move |alert, _, _| {
            let weak = weak.clone();
            alert
                .title(rust_i18n::t!("editor.discard.title").to_string())
                .description(rust_i18n::t!("editor.discard.description").to_string())
                .confirm()
                .ok_text(rust_i18n::t!("editor.discard.ok").to_string())
                .ok_variant(ButtonVariant::Danger)
                .cancel_text(rust_i18n::t!("common.cancel").to_string())
                .on_ok(move |_, _, cx| {
                    weak.update(cx, |this, cx| {
                        this.editor = None;
                        this._editor_subscription = None;
                        cx.notify();
                    })
                    .ok();
                    true
                })
        });
    }

    fn on_view(&mut self, _: &View, window: &mut Window, cx: &mut Context<Self>) {
        self.open_viewer(window, cx);
    }

    fn on_edit(&mut self, _: &Edit, window: &mut Window, cx: &mut Context<Self>) {
        self.open_editor(window, cx);
    }

    fn on_save_editor(&mut self, _: &SaveEditor, _: &mut Window, cx: &mut Context<Self>) {
        self.save_editor(cx);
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
        if self.editor.is_some() || self.viewer.is_some() {
            return;
        }
        let side = self.state.active();
        let query = self.state.pane(side).tab().filter().query().to_string();
        self.filter_visible = true;
        self.filter
            .update(cx, |state, cx| state.set_value(query, window, cx));
        let handle = self.filter.read(cx).focus_handle(cx);
        handle.focus(window, cx);
        cx.notify();
    }
}

impl Render for TotalNavigator {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let background = cx.theme().background;
        let foreground = cx.theme().foreground;

        let body = if self.showcase_open {
            self.showcase.clone().into_any_element()
        } else if self.editor.is_some() {
            views::editor::render(self, cx).into_any_element()
        } else if self.viewer.is_some() {
            views::viewer::render(self, cx).into_any_element()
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
            .on_action(cx.listener(Self::on_save_editor))
            .on_action(cx.listener(Self::on_toggle_hidden))
            .on_action(cx.listener(Self::on_toggle_showcase))
            .on_action(cx.listener(Self::on_close_showcase))
            .on_action(cx.listener(Self::on_toggle_command_palette))
            .on_action(cx.listener(Self::on_quit))
            .bg(background)
            .text_color(foreground)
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
    })
}

fn theme_row_height() -> f32 {
    crate::theme::row_height().0
}
