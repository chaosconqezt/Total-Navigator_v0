//! Окно редактора (F4): кодировка, концы строк, зум, HEX-цвета и JSON.
//!
//! Редактор живёт в собственном окне. Сам текст по-прежнему в `Editor` из
//! gpui-kit: номера строк, поиск и замена, мультикурсор и прокрутка уже его.
//! Здесь — состояние окна, загрузка/сохранение и жизненный цикл; шапка,
//! палитра, проверки и диалоги вынесены в подмодули.

mod colors;
mod dialogs;
mod header;
mod validation;

use std::collections::HashSet;
use std::path::PathBuf;

use fm_fs::{Boundary, FileStamp, FsError, LineEnding, TextEncoding, WrittenText};
use gpui_kit::component::input::{EditorState, GutterDecorationCollection, InputEvent, TabSize};
use gpui_kit::component::select::{SelectEvent, SelectState};
use gpui_kit::component::{ActiveTheme as _, IndexPath, v_flex};
use gpui_kit::{
    AnyWindowHandle, App, AppContext as _, Bounds, Context, Entity, FocusHandle, Focusable as _,
    InteractiveElement as _, IntoElement, KeyBinding, ParentElement as _, Render, ScrollDelta,
    ScrollEvent, SharedString, Styled as _, Subscription, Window, WindowBounds, WindowOptions,
    actions, size,
};

use crate::theme;
use crate::theme::TextToken as _;

/// Контекст клавиатуры окна редактора.
pub(crate) const EDITOR_CONTEXT: &str = "TotalNavigatorEditor";

actions!(
    total_navigator_editor,
    [
        SaveEditor,
        GoToLine,
        CloseEditorWindow,
        ZoomIn,
        ZoomOut,
        ZoomReset,
    ]
);

/// Регистрирует клавиши окна редактора. Новые фичевые шорткаты F4
/// добавляются здесь, а не в `app.rs`.
pub(crate) fn init(cx: &mut App) {
    cx.bind_keys([
        KeyBinding::new("ctrl-s", SaveEditor, Some(EDITOR_CONTEXT)),
        KeyBinding::new("ctrl-g", GoToLine, Some(EDITOR_CONTEXT)),
        KeyBinding::new("ctrl-w", CloseEditorWindow, Some(EDITOR_CONTEXT)),
        KeyBinding::new("ctrl-=", ZoomIn, Some(EDITOR_CONTEXT)),
        KeyBinding::new("ctrl-shift-=", ZoomIn, Some(EDITOR_CONTEXT)),
        KeyBinding::new("ctrl-+", ZoomIn, Some(EDITOR_CONTEXT)),
        KeyBinding::new("ctrl--", ZoomOut, Some(EDITOR_CONTEXT)),
        KeyBinding::new("ctrl-0", ZoomReset, Some(EDITOR_CONTEXT)),
    ]);
}

/// Реестр открытых окон редактора: одно окно на путь.
///
/// Живёт в модуле фичи, чтобы открытие, фокус и будущие команды F4
/// не требовали правок общего `app.rs`.
#[derive(Default)]
pub(crate) struct EditorHost {
    windows: Vec<OpenEditor>,
}

impl EditorHost {
    /// Открывает окно для пути или активирует уже открытое.
    ///
    /// При ошибке создания окна возвращает готовое для статусной строки
    /// сообщение; состояние приложения остаётся прежним.
    pub(crate) fn open(
        &mut self,
        boundary: Boundary,
        path: PathBuf,
        title: String,
        cx: &mut App,
    ) -> Result<(), String> {
        let open: HashSet<_> = cx
            .windows()
            .iter()
            .map(|handle| handle.window_id())
            .collect();
        self.windows
            .retain(|editor| open.contains(&editor.window.window_id()));

        if let Some(existing) = self.windows.iter().find(|editor| editor.path == path) {
            let view = existing.view.clone();
            let _ = existing.window.update(cx, |_, window, cx| {
                window.activate_window();
                view.update(cx, |view, cx| view.focus(window, cx));
            });
            return Ok(());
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
            Ok((window, view)) => {
                self.windows.push(OpenEditor { path, window, view });
                Ok(())
            }
            Err(error) => {
                Err(rust_i18n::t!("editor.open_failed", message = error.to_string()).to_string())
            }
        }
    }
}

/// Независимое окно редактора, открытое из панели.
struct OpenEditor {
    path: PathBuf,
    window: AnyWindowHandle,
    view: Entity<EditorWindow>,
}

/// Самостоятельное окно редактора.
pub(crate) struct EditorWindow {
    path: PathBuf,
    title: String,
    boundary: Boundary,
    editor: Entity<EditorState>,
    focus_handle: FocusHandle,
    dirty: bool,
    saving: bool,
    loading: bool,
    ready: bool,
    error: Option<FsError>,
    notice: Option<String>,
    encoding: TextEncoding,
    encoding_auto: bool,
    line_ending: LineEnding,
    wrap: bool,
    /// Индекс в `theme::EDITOR_ZOOM_STEPS`.
    zoom: usize,
    /// Кэш байтов с диска для повторного декодирования. Живёт только пока
    /// буфер чистый: после первой правки и после сохранения освобождается.
    bytes: Vec<u8>,
    stamp: Option<FileStamp>,
    size: u64,
    colors: Vec<fm_core::color::HexColor>,
    swatches: Vec<colors::ColorSwatch>,
    gutter: GutterDecorationCollection,
    scan_generation: u64,
    json: validation::JsonStatus,
    json_generation: u64,
    /// Накопитель точного скролла: одно деление колеса — один шаг зума.
    scroll_accum: f32,
    encoding_select: Entity<SelectState<Vec<SharedString>>>,
    eol_select: Entity<SelectState<Vec<SharedString>>>,
    _encoding_subscription: Subscription,
    _eol_subscription: Subscription,
    _input_subscription: Subscription,
}

/// Итог фоновой записи редактора.
enum EditorSave {
    Saved(WrittenText),
    Conflict,
}

impl EditorWindow {
    pub(crate) fn new(
        window: &mut Window,
        cx: &mut Context<Self>,
        boundary: Boundary,
        path: PathBuf,
    ) -> Self {
        let title = path
            .file_name()
            .map(|name| name.to_string_lossy().into_owned())
            .unwrap_or_else(|| path.to_string_lossy().into_owned());

        let editor_state = cx.new(|cx| {
            EditorState::new(window, cx)
                .line_number(true)
                .folding(false)
                .tab_size(TabSize {
                    tab_size: 4,
                    hard_tabs: false,
                })
        });
        let gutter = editor_state.update(cx, |state, cx| {
            state.create_gutter_decorations_collection(Vec::new(), cx)
        });
        let input_subscription = cx.subscribe_in(
            &editor_state,
            window,
            |this, _, event: &InputEvent, window, cx| {
                if let InputEvent::Change = event {
                    this.drop_bytes();
                    this.set_dirty(true, window);
                    this.notice = None;
                    this.schedule_editor_color_scan(window, cx);
                    this.schedule_json_check(window, cx);
                    cx.notify();
                }
            },
        );

        let encoding_items: Vec<SharedString> = TextEncoding::ALL
            .iter()
            .map(|encoding| SharedString::from(encoding.label()))
            .collect();
        let encoding_select = cx.new(|cx| {
            SelectState::new(
                encoding_items,
                Some(IndexPath::default().row(0)),
                window,
                cx,
            )
        });
        let encoding_subscription = cx.subscribe_in(
            &encoding_select,
            window,
            |this, state, event, window, cx| {
                if let SelectEvent::Confirm(Some(value)) = event {
                    this.set_editor_encoding(value.to_string(), window, cx);
                }
                let state = state.clone();
                cx.defer_in(window, move |this, window, cx| {
                    let selected = TextEncoding::ALL
                        .iter()
                        .position(|encoding| *encoding == this.encoding);
                    state.update(cx, |state, cx| {
                        state.set_selected_index(
                            selected.map(|index| IndexPath::default().row(index)),
                            window,
                            cx,
                        );
                    });
                    this.focus(window, cx);
                    cx.notify();
                });
            },
        );

        let ending_items: Vec<SharedString> = LineEnding::ALL
            .iter()
            .map(|ending| SharedString::from(ending.label()))
            .collect();
        let eol_select = cx.new(|cx| {
            SelectState::new(ending_items, Some(IndexPath::default().row(0)), window, cx)
        });
        let eol_subscription =
            cx.subscribe_in(&eol_select, window, |this, state, event, window, cx| {
                if let SelectEvent::Confirm(Some(value)) = event {
                    this.set_editor_line_ending(value.as_ref(), window, cx);
                }
                let state = state.clone();
                cx.defer_in(window, move |this, window, cx| {
                    let selected = LineEnding::ALL
                        .iter()
                        .position(|ending| *ending == this.line_ending);
                    state.update(cx, |state, cx| {
                        state.set_selected_index(
                            selected.map(|index| IndexPath::default().row(index)),
                            window,
                            cx,
                        );
                    });
                    this.focus(window, cx);
                    cx.notify();
                });
            });

        let focus_handle = cx.focus_handle();
        let mut this = Self {
            path,
            title,
            boundary,
            editor: editor_state,
            focus_handle,
            dirty: false,
            saving: false,
            loading: true,
            ready: false,
            error: None,
            notice: None,
            encoding: TextEncoding::Utf8,
            encoding_auto: true,
            line_ending: LineEnding::Lf,
            wrap: true,
            zoom: theme::EDITOR_ZOOM_STEPS
                .iter()
                .position(|step| *step == theme::EDITOR_ZOOM_DEFAULT)
                .unwrap_or(0),
            bytes: Vec::new(),
            stamp: None,
            size: 0,
            colors: Vec::new(),
            swatches: Vec::new(),
            gutter,
            scan_generation: 0,
            json: validation::JsonStatus::NotJson,
            json_generation: 0,
            scroll_accum: 0.0,
            encoding_select,
            eol_select,
            _encoding_subscription: encoding_subscription,
            _eol_subscription: eol_subscription,
            _input_subscription: input_subscription,
        };

        let weak = cx.entity().downgrade();
        window.on_window_should_close(cx, move |window, cx| {
            weak.update(cx, |this, cx| this.allow_close(window, cx))
                .unwrap_or(true)
        });

        this.load(window, cx);
        this.focus(window, cx);
        this
    }

    pub(crate) fn focus(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let handle = self.editor.read(cx).focus_handle(cx);
        handle.focus(window, cx);
    }

    fn zoom_percent(&self) -> u16 {
        theme::EDITOR_ZOOM_STEPS[self.zoom]
    }

    fn zoom_label(&self) -> String {
        format!("{}%", self.zoom_percent())
    }

    fn zoom_by(&mut self, steps: isize, cx: &mut Context<Self>) {
        let last = theme::EDITOR_ZOOM_STEPS.len().saturating_sub(1);
        let index = (self.zoom as isize + steps).clamp(0, last as isize) as usize;
        if index != self.zoom {
            self.zoom = index;
            cx.notify();
        }
    }

    fn set_dirty(&mut self, dirty: bool, window: &mut Window) {
        if self.dirty != dirty {
            self.dirty = dirty;
            window.set_window_edited(dirty);
        }
    }

    fn drop_bytes(&mut self) {
        if !self.bytes.is_empty() {
            self.bytes.clear();
            self.bytes.shrink_to_fit();
        }
    }

    // --- Загрузка и сохранение ------------------------------------------

    fn load(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let boundary = self.boundary.clone();
        let path = self.path.clone();
        let task = cx.background_spawn(async move {
            fm_fs::read_text_file(&boundary, &path, fm_fs::EDIT_LIMIT)
        });

        cx.spawn_in(window, async move |this, cx| {
            let result = task.await;
            this.update_in(cx, |this, window, cx| {
                this.loading = false;
                let mut loaded = false;
                match result {
                    Ok(file) if !file.truncated => {
                        this.editor
                            .update(cx, |state, cx| state.set_value(file.text, window, cx));
                        this.encoding = file.encoding;
                        this.encoding_auto = true;
                        this.line_ending = file.line_ending;
                        this.bytes = file.bytes;
                        this.stamp = Some(file.stamp);
                        this.size = file.size;
                        this.error = None;
                        this.notice = None;
                        this.ready = true;
                        this.set_dirty(false, window);

                        let encoding_index = TextEncoding::ALL
                            .iter()
                            .position(|encoding| *encoding == file.encoding);
                        this.encoding_select.update(cx, |state, cx| {
                            state.set_selected_index(
                                encoding_index.map(|index| IndexPath::default().row(index)),
                                window,
                                cx,
                            );
                        });
                        let ending_index = LineEnding::ALL
                            .iter()
                            .position(|ending| *ending == file.line_ending);
                        this.eol_select.update(cx, |state, cx| {
                            state.set_selected_index(
                                ending_index.map(|index| IndexPath::default().row(index)),
                                window,
                                cx,
                            );
                        });
                        loaded = true;
                    }
                    Ok(_) => {
                        this.error = Some(FsError::Io {
                            path: this.path.clone(),
                            message: rust_i18n::t!("editor.too_large").to_string(),
                        });
                    }
                    Err(error) => this.error = Some(error),
                }
                if loaded {
                    this.refresh_editor_colors_now(window, cx);
                    this.start_json_check(window, cx);
                    this.focus(window, cx);
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    fn save_editor(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.save_editor_inner(false, window, cx);
    }

    fn save_editor_inner(&mut self, force: bool, window: &mut Window, cx: &mut Context<Self>) {
        if self.saving || self.loading || !self.ready {
            return;
        }
        let path = self.path.clone();
        let text = self.editor.read(cx).value().to_string();
        let encoding = self.encoding;
        let line_ending = self.line_ending;
        let stamp = self.stamp;
        let boundary = self.boundary.clone();

        self.saving = true;
        self.error = None;
        self.notice = None;
        cx.notify();

        let task = cx.background_spawn(async move {
            match fm_fs::file_stamp(&boundary, &path) {
                Ok(current) if force || stamp.is_none() || stamp == Some(current) => {
                    fm_fs::write_text_file(&boundary, &path, &text, encoding, line_ending)
                        .map(EditorSave::Saved)
                }
                Ok(_) => Ok(EditorSave::Conflict),
                Err(error) => Err(error),
            }
        });

        cx.spawn_in(window, async move |this, cx| {
            let result = task.await;
            this.update_in(cx, |this, window, cx| {
                this.saving = false;
                let mut conflict = false;
                match result {
                    Ok(EditorSave::Saved(written)) => {
                        this.set_dirty(false, window);
                        this.stamp = Some(written.stamp);
                        this.size = written.stamp.len;
                        // На диске уже актуальные байты; кэш для смены
                        // кодировки перечитаем при следующей необходимости.
                        this.drop_bytes();
                    }
                    Ok(EditorSave::Conflict) => conflict = true,
                    Err(error) => this.error = Some(error),
                }
                cx.notify();
                if conflict {
                    this.confirm_overwrite(window, cx);
                }
            })
            .ok();
        })
        .detach();
    }

    // --- Кодировка, EOL и перенос ---------------------------------------

    fn set_editor_encoding(&mut self, label: String, window: &mut Window, cx: &mut Context<Self>) {
        let Some(target) = TextEncoding::from_label(&label) else {
            return;
        };
        if !self.ready || self.encoding == target {
            return;
        }
        if self.dirty {
            self.notice = Some(rust_i18n::t!("editor.encoding_locked").to_string());
            cx.notify();
            return;
        }

        if self.bytes.is_empty() {
            self.reload_for_encoding(target, window, cx);
            return;
        }

        let text = fm_fs::decode_file_bytes(&self.bytes, target);
        self.editor
            .update(cx, |state, cx| state.set_value(text, window, cx));
        self.encoding = target;
        self.encoding_auto = false;
        self.error = None;
        self.notice = None;
        self.refresh_editor_colors_now(window, cx);
        self.start_json_check(window, cx);
        cx.notify();
    }

    /// Буфер чистый, но байты уже освобождены: перечитываем файл, чтобы
    /// смена кодировки не зависела от удержания всего файла в памяти.
    fn reload_for_encoding(
        &mut self,
        target: TextEncoding,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let boundary = self.boundary.clone();
        let path = self.path.clone();
        let task = cx.background_spawn(async move {
            fm_fs::read_text_file(&boundary, &path, fm_fs::EDIT_LIMIT)
        });

        self.loading = true;
        self.ready = false;
        self.error = None;
        self.notice = None;
        cx.notify();

        cx.spawn_in(window, async move |this, cx| {
            let result = task.await;
            this.update_in(cx, |this, window, cx| {
                this.loading = false;
                this.ready = true;
                match result {
                    Ok(file) if !file.truncated => {
                        let text = fm_fs::decode_file_bytes(&file.bytes, target);
                        this.editor
                            .update(cx, |state, cx| state.set_value(text, window, cx));
                        this.encoding = target;
                        this.encoding_auto = false;
                        this.line_ending = file.line_ending;
                        this.stamp = Some(file.stamp);
                        this.size = file.size;
                        this.drop_bytes();
                        this.error = None;
                        this.notice = None;
                        this.set_dirty(false, window);

                        let encoding_index = TextEncoding::ALL
                            .iter()
                            .position(|encoding| *encoding == target);
                        this.encoding_select.update(cx, |state, cx| {
                            state.set_selected_index(
                                encoding_index.map(|index| IndexPath::default().row(index)),
                                window,
                                cx,
                            );
                        });
                        let ending_index = LineEnding::ALL
                            .iter()
                            .position(|ending| *ending == file.line_ending);
                        this.eol_select.update(cx, |state, cx| {
                            state.set_selected_index(
                                ending_index.map(|index| IndexPath::default().row(index)),
                                window,
                                cx,
                            );
                        });
                        this.refresh_editor_colors_now(window, cx);
                        this.start_json_check(window, cx);
                        this.focus(window, cx);
                    }
                    Ok(_) => {
                        this.error = Some(FsError::Io {
                            path: this.path.clone(),
                            message: rust_i18n::t!("editor.too_large").to_string(),
                        });
                    }
                    Err(error) => this.error = Some(error),
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    fn set_editor_line_ending(&mut self, label: &str, window: &mut Window, cx: &mut Context<Self>) {
        let Some(ending) = LineEnding::from_label(label) else {
            return;
        };
        if self.line_ending == ending {
            return;
        }
        self.line_ending = ending;
        self.set_dirty(true, window);
        cx.notify();
    }

    fn toggle_wrap(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.wrap = !self.wrap;
        let wrap = self.wrap;
        self.editor
            .update(cx, |state, cx| state.set_soft_wrap(wrap, window, cx));
        cx.notify();
    }

    // --- Действия --------------------------------------------------------

    fn on_save_editor(&mut self, _: &SaveEditor, window: &mut Window, cx: &mut Context<Self>) {
        self.save_editor(window, cx);
    }

    fn on_go_to_line(&mut self, _: &GoToLine, window: &mut Window, cx: &mut Context<Self>) {
        self.open_go_to_line(window, cx);
    }

    fn on_close_window(
        &mut self,
        _: &CloseEditorWindow,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.request_close(window, cx);
    }

    fn on_zoom_in(&mut self, _: &ZoomIn, _: &mut Window, cx: &mut Context<Self>) {
        self.zoom_by(1, cx);
    }

    fn on_zoom_out(&mut self, _: &ZoomOut, _: &mut Window, cx: &mut Context<Self>) {
        self.zoom_by(-1, cx);
    }

    fn on_zoom_reset(&mut self, _: &ZoomReset, _: &mut Window, cx: &mut Context<Self>) {
        let default = theme::EDITOR_ZOOM_STEPS
            .iter()
            .position(|step| *step == theme::EDITOR_ZOOM_DEFAULT)
            .unwrap_or(0);
        if self.zoom != default {
            self.zoom = default;
            cx.notify();
        }
    }

    fn on_scroll(&mut self, event: &ScrollEvent, _: &mut Window, cx: &mut Context<Self>) {
        if !event.modifiers.secondary(cx) {
            self.scroll_accum = 0.0;
            return;
        }
        cx.stop_propagation();

        let lines = match event.delta {
            ScrollDelta::Lines(point) => point.y,
            ScrollDelta::Pixels(point) => f32::from(point.y) / 40.0,
        };
        self.scroll_accum += lines;
        let mut steps = 0;
        while self.scroll_accum >= 1.0 {
            steps += 1;
            self.scroll_accum -= 1.0;
        }
        while self.scroll_accum <= -1.0 {
            steps -= 1;
            self.scroll_accum += 1.0;
        }
        if steps != 0 {
            self.zoom_by(steps, cx);
        }
    }
}

impl Render for EditorWindow {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme();
        let background = theme.background;
        let foreground = theme.foreground;

        v_flex()
            .size_full()
            .text_body()
            .key_context(EDITOR_CONTEXT)
            .track_focus(&self.focus_handle)
            .on_action(cx.listener(Self::on_save_editor))
            .on_action(cx.listener(Self::on_go_to_line))
            .on_action(cx.listener(Self::on_close_window))
            .on_action(cx.listener(Self::on_zoom_in))
            .on_action(cx.listener(Self::on_zoom_out))
            .on_action(cx.listener(Self::on_zoom_reset))
            .on_scroll(cx.listener(Self::on_scroll))
            .bg(background)
            .text_color(foreground)
            .child(self.render_header(cx))
            .child(self.render_banner(cx))
            .child(self.render_body(cx))
            .child(self.render_status(cx))
    }
}
