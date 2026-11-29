//! Виртуализированный список файлов (`uniform_list`).

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::time::SystemTime;

use fm_core::entry::{FileEntry, SortKey, SortOrder, SortSpec, format_modified, format_size};
use fm_core::state::PaneSide;
use gpui_kit::base::Selectable as _;
use gpui_kit::component::breadcrumb::{Breadcrumb, BreadcrumbItem};
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::tab::{Tab, TabBar};
use gpui_kit::component::{ActiveTheme as _, Icon, IconName, Sizable as _, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    Anchor, AnyElement, Context, Hsla, InteractiveElement as _, IntoElement, MouseButton,
    ParentElement as _, SharedString, StatefulInteractiveElement as _, Styled as _, WeakEntity,
    anchored, deferred, div, uniform_list,
};

use crate::app::TotalNavigator;
use crate::theme;
use crate::theme::TextToken as _;

/// Цвета строки, снятые из темы на время кадра.
#[derive(Clone, Copy)]
struct RowColors {
    background: Hsla,
    foreground: Hsla,
    muted: Hsla,
    muted_foreground: Hsla,
    cursor: Hsla,
    cursor_foreground: Hsla,
    marked: Hsla,
    marked_foreground: Hsla,
    border: Hsla,
    folder_icon: Hsla,
    file_icon: Hsla,
    missing: Hsla,
    newer: Hsla,
}

/// Состояние строки в списке.
#[derive(Clone, Copy)]
struct RowState {
    cursor: bool,
    marked: bool,
}

/// Пометка сравнения с соседней панелью.
#[derive(Clone, Copy)]
struct RowCompare {
    marker: &'static str,
    color: Hsla,
}

/// Данные строки, которые не меняются от строки к строке.
#[derive(Clone, Copy)]
struct RowContext<'a> {
    colors: RowColors,
    folder_sizes: &'a HashMap<PathBuf, u64>,
    folder_pending: &'a HashSet<PathBuf>,
    other_modified: &'a HashMap<String, Option<SystemTime>>,
    compare_enabled: bool,
}

/// Сегмент кликабельного пути в заголовке панели.
struct PathSegment {
    label: String,
    path: Option<PathBuf>,
}

pub(crate) fn render_pane(
    app: &TotalNavigator,
    side: PaneSide,
    cx: &mut Context<TotalNavigator>,
) -> AnyElement {
    let theme = cx.theme();
    let palette = theme::palette(theme);
    let active = app.state().active() == side;
    let tab = app.state().pane(side).tab();
    let rows = tab.rows_rc();
    let marked = tab.marked_rc();
    let cursor = tab.cursor();
    let sort = tab.sort();
    let loading = app.is_loading(side);
    let error = app.pane_error(side);

    let colors = RowColors {
        background: theme.background,
        foreground: theme.foreground,
        muted: theme.muted,
        muted_foreground: theme.muted_foreground,
        cursor: theme::cursor_background(&palette, active),
        cursor_foreground: theme::cursor_foreground(&palette, active),
        marked: theme::marked_background(&palette),
        marked_foreground: theme::marked_foreground(&palette),
        border: theme.border,
        folder_icon: theme::folder_icon(&palette),
        file_icon: theme::file_icon(&palette),
        missing: theme::compare_missing(&palette),
        newer: theme::compare_newer(&palette),
    };
    let border = theme.border;
    let header_background = if active {
        theme.muted
    } else {
        theme.background
    };
    let foreground = theme.foreground;
    let muted_foreground = theme.muted_foreground;
    let danger = theme.danger;

    let weak = app.downgrade(cx);
    let folder_sizes = app.folder_sizes();
    let folder_pending = app.folder_sizes_pending();
    let other_loading = app.is_loading(side.other());
    let other_modified: Rc<HashMap<String, Option<SystemTime>>> = if other_loading {
        Rc::new(HashMap::new())
    } else {
        let mut modified = HashMap::new();
        for entry in app.state().pane(side.other()).tab().rows() {
            if !entry.is_parent() && !entry.is_dir() {
                modified.insert(entry.name().to_lowercase(), entry.modified());
            }
        }
        Rc::new(modified)
    };

    let title = match side {
        PaneSide::Left => rust_i18n::t!("pane.left").to_string(),
        PaneSide::Right => rust_i18n::t!("pane.right").to_string(),
    };
    let title_color = if active { foreground } else { muted_foreground };
    let path_element: AnyElement = match tab.path() {
        Some(full_path) => path_breadcrumb(
            side,
            full_path,
            tab.boundary(),
            active,
            foreground,
            muted_foreground,
            weak.clone(),
        ),
        None => div()
            .flex_1()
            .min_w_0()
            .truncate()
            .text_body()
            .text_color(title_color)
            .child(SharedString::from(tab.display_path()))
            .into_any_element(),
    };
    let tab_counter = tab_count_label(
        app.state().pane(side).tabs().len(),
        app.state().pane(side).active_ix(),
    );
    let drive_open = app.drive_menu_side() == Some(side);
    let drive_popup = drive_open.then(|| app.drive_popup()).flatten();
    let tabs_len = app.state().pane(side).tabs().len();
    let active_tab = app.state().pane(side).active_ix();
    let tab_elements: Vec<Tab> = if tabs_len > 1 {
        app.state()
            .pane(side)
            .tabs()
            .iter()
            .enumerate()
            .map(|(index, tab)| {
                Tab::new().label(SharedString::from(tab.title())).suffix(
                    Button::new(SharedString::from(format!(
                        "pane-tab-close-{}-{index}",
                        side.index()
                    )))
                    .small()
                    .ghost()
                    .icon(IconName::Close)
                    .on_click(cx.listener(move |this, _, _, cx| {
                        cx.stop_propagation();
                        this.close_tab_at(side, index, cx);
                    })),
                )
            })
            .collect()
    } else {
        Vec::new()
    };

    let count = rows.len();
    let list_weak = weak.clone();
    let list_folder_sizes = folder_sizes.clone();
    let list_folder_pending = folder_pending.clone();
    let list_other_modified = other_modified.clone();
    let compare_enabled = !other_loading;

    let list = uniform_list(
        SharedString::from(format!("pane-rows-{}", side.index())),
        count,
        move |range, _, _| {
            range
                .map(|index| {
                    let entry = &rows[index];
                    render_row(
                        index,
                        entry,
                        RowState {
                            cursor: index == cursor,
                            marked: marked.contains(entry.path()),
                        },
                        list_weak.clone(),
                        side,
                        RowContext {
                            colors,
                            folder_sizes: &list_folder_sizes,
                            folder_pending: &list_folder_pending,
                            other_modified: &list_other_modified,
                            compare_enabled,
                        },
                    )
                })
                .collect::<Vec<AnyElement>>()
        },
    )
    .track_scroll(app.pane_scroll(side))
    .flex_1()
    .min_h_0()
    .w_full();

    let body: AnyElement = if count == 0 && !loading {
        v_flex()
            .flex_1()
            .min_h_0()
            .items_center()
            .justify_center()
            .child(
                div()
                    .text_body()
                    .text_color(muted_foreground)
                    .child(rust_i18n::t!("pane.empty").to_string()),
            )
            .into_any_element()
    } else {
        list.into_any_element()
    };

    v_flex()
        .flex_1()
        .min_w_0()
        .h_full()
        .bg(colors.background)
        .when(side == PaneSide::Right, |this| {
            this.border_l_1().border_color(border)
        })
        .child(
            h_flex()
                .h(theme::bar_height())
                .px_2()
                .gap_2()
                .text_body()
                .bg(header_background)
                .border_b_1()
                .border_color(border)
                .child(
                    div()
                        .font_weight(if active {
                            gpui_kit::FontWeight::SEMIBOLD
                        } else {
                            gpui_kit::FontWeight::NORMAL
                        })
                        .text_color(title_color)
                        .child(SharedString::from(title)),
                )
                .child(
                    div()
                        .relative()
                        .flex_none()
                        .child(
                            Button::new(("pane-drive", side.index()))
                                .icon(IconName::HardDrive)
                                .tooltip(rust_i18n::t!("pane.drives.tooltip").to_string())
                                .ghost()
                                .small()
                                .open(drive_open)
                                .on_mouse_down(
                                    MouseButton::Left,
                                    cx.listener(move |this, _, window, cx| {
                                        window.prevent_default();
                                        cx.stop_propagation();
                                        this.toggle_drive_menu(side, window, cx);
                                    }),
                                ),
                        )
                        .when_some(drive_popup, |this, popup| {
                            this.child(deferred(
                                anchored()
                                    .anchor(Anchor::TopLeft)
                                    .child(div().occlude().child(popup)),
                            ))
                        }),
                )
                .child(path_element)
                .when(tab.is_filtered(), |this| {
                    this.child(div().text_color(muted_foreground).child(SharedString::from(
                        rust_i18n::t!("pane.filter.chip", query = tab.filter().query()).to_string(),
                    )))
                })
                .when(loading, |this| {
                    this.child(
                        div()
                            .text_color(muted_foreground)
                            .child(rust_i18n::t!("pane.loading").to_string()),
                    )
                })
                .when(!tab_counter.is_empty(), |this| {
                    this.child(
                        div()
                            .text_color(muted_foreground)
                            .child(SharedString::from(tab_counter)),
                    )
                }),
        )
        .when(tabs_len > 1, |this| {
            this.child(
                TabBar::new(SharedString::from(format!("pane-tabs-{}", side.index())))
                    .selected_index(active_tab)
                    .on_click(cx.listener(move |this, index: &usize, _, cx| {
                        this.activate_tab(side, *index, cx);
                    }))
                    .children(tab_elements),
            )
        })
        .child(column_header(sort, colors, side, cx))
        .when_some(error, |this, error| {
            this.child(error_banner(
                error_message(error),
                weak.clone(),
                side,
                border,
                danger,
            ))
        })
        .child(body)
        .into_any_element()
}

fn tab_count_label(count: usize, active: usize) -> String {
    if count <= 1 {
        String::new()
    } else {
        format!("{}/{}", active + 1, count)
    }
}

/// Кликабельные сегменты пути; при длинном пути середина сворачивается.
fn path_breadcrumb(
    side: PaneSide,
    path: &Path,
    boundary: &Path,
    active: bool,
    foreground: Hsla,
    muted_foreground: Hsla,
    weak: WeakEntity<TotalNavigator>,
) -> AnyElement {
    const MAX_SEGMENTS: usize = 5;

    let mut ancestors: Vec<&Path> = path
        .ancestors()
        .take_while(|ancestor| within_boundary(ancestor, boundary))
        .collect();
    ancestors.reverse();
    if ancestors.is_empty() {
        ancestors.push(path);
    }

    let mut segments: Vec<PathSegment> = ancestors
        .into_iter()
        .map(|ancestor| PathSegment {
            label: path_label(ancestor),
            path: Some(ancestor.to_path_buf()),
        })
        .collect();

    if segments.len() > MAX_SEGMENTS {
        let mut shortened = Vec::with_capacity(MAX_SEGMENTS);
        shortened.push(PathSegment {
            label: segments[0].label.clone(),
            path: segments[0].path.clone(),
        });
        shortened.push(PathSegment {
            label: "…".to_string(),
            path: None,
        });
        shortened.extend(segments.split_off(segments.len() - (MAX_SEGMENTS - 2)));
        segments = shortened;
    }

    let items: Vec<BreadcrumbItem> = segments
        .into_iter()
        .map(|segment| {
            let label = SharedString::from(segment.label);
            match segment.path {
                Some(target) if target.as_path() != path => {
                    let weak = weak.clone();
                    BreadcrumbItem::new(label).on_click(move |_, window, cx| {
                        let target = target.clone();
                        weak.update(cx, |this, cx| {
                            this.click_path(side, target, window, cx);
                        })
                        .ok();
                    })
                }
                _ => BreadcrumbItem::new(label).disabled(true),
            }
        })
        .collect();

    div()
        .id(SharedString::from(format!(
            "pane-breadcrumb-{}",
            side.index()
        )))
        .flex_1()
        .min_w_0()
        .overflow_hidden()
        .text_body()
        .child(
            Breadcrumb::new()
                .text_color(if active { foreground } else { muted_foreground })
                .children(items),
        )
        .into_any_element()
}

fn path_label(path: &Path) -> String {
    path.file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_else(|| fm_fs::platform::display_path(path))
}

/// Сравнивает пути без служебного verbatim-префикса Windows.
fn within_boundary(path: &Path, boundary: &Path) -> bool {
    let path = fm_fs::platform::display_path(path);
    let boundary = fm_fs::platform::display_path(boundary);

    #[cfg(target_os = "windows")]
    {
        let path = path.to_lowercase();
        let boundary = boundary.to_lowercase();
        let prefix = if boundary.ends_with('\\') {
            boundary.clone()
        } else {
            format!("{boundary}\\")
        };
        path == boundary || path.starts_with(&prefix)
    }

    #[cfg(not(target_os = "windows"))]
    {
        Path::new(&path).starts_with(Path::new(&boundary))
    }
}

fn column_header(
    sort: SortSpec,
    colors: RowColors,
    side: PaneSide,
    cx: &mut Context<TotalNavigator>,
) -> AnyElement {
    let name = column_label(
        rust_i18n::t!("pane.column.name").to_string(),
        sort.key() == SortKey::Name,
        sort.order(),
    );
    let size = column_label(
        rust_i18n::t!("pane.column.size").to_string(),
        sort.key() == SortKey::Size,
        sort.order(),
    );
    let modified = column_label(
        rust_i18n::t!("pane.column.modified").to_string(),
        sort.key() == SortKey::Modified,
        sort.order(),
    );

    let name_click = cx.listener(move |this, _: &gpui_kit::ClickEvent, window, cx| {
        this.click_column(side, SortKey::Name, window, cx);
    });
    let size_click = cx.listener(move |this, _: &gpui_kit::ClickEvent, window, cx| {
        this.click_column(side, SortKey::Size, window, cx);
    });
    let modified_click = cx.listener(move |this, _: &gpui_kit::ClickEvent, window, cx| {
        this.click_column(side, SortKey::Modified, window, cx);
    });

    h_flex()
        .h(theme::column_header_height())
        .w_full()
        .px_2()
        .gap_2()
        .text_body()
        .bg(colors.background)
        .border_b_1()
        .border_color(colors.border)
        .text_color(colors.muted_foreground)
        .child(div().w(theme::compare_marker_column()).flex_none())
        .child(
            h_flex()
                .id(SharedString::from(format!(
                    "pane-column-name-{}",
                    side.index()
                )))
                .flex_1()
                .min_w_0()
                .h_full()
                .text_color(if sort.key() == SortKey::Name {
                    colors.foreground
                } else {
                    colors.muted_foreground
                })
                .hover(|style| style.bg(colors.muted))
                .on_click(name_click)
                .child(SharedString::from(name)),
        )
        .child(
            h_flex()
                .id(SharedString::from(format!(
                    "pane-column-size-{}",
                    side.index()
                )))
                .w(theme::size_column())
                .flex_none()
                .h_full()
                .pr_2()
                .justify_end()
                .text_color(if sort.key() == SortKey::Size {
                    colors.foreground
                } else {
                    colors.muted_foreground
                })
                .hover(|style| style.bg(colors.muted))
                .on_click(size_click)
                .child(SharedString::from(size)),
        )
        .child(
            h_flex()
                .id(SharedString::from(format!(
                    "pane-column-modified-{}",
                    side.index()
                )))
                .w(theme::modified_column())
                .flex_none()
                .h_full()
                .text_color(if sort.key() == SortKey::Modified {
                    colors.foreground
                } else {
                    colors.muted_foreground
                })
                .hover(|style| style.bg(colors.muted))
                .on_click(modified_click)
                .child(SharedString::from(modified)),
        )
        .into_any_element()
}

fn column_label(label: String, sorted: bool, order: SortOrder) -> String {
    if !sorted {
        return label;
    }
    let arrow = match order {
        SortOrder::Ascending => "▲",
        SortOrder::Descending => "▼",
    };
    format!("{label} {arrow}")
}

fn render_row(
    index: usize,
    entry: &FileEntry,
    state: RowState,
    weak: WeakEntity<TotalNavigator>,
    side: PaneSide,
    context: RowContext<'_>,
) -> AnyElement {
    let RowContext {
        colors,
        folder_sizes,
        folder_pending,
        other_modified,
        compare_enabled,
    } = context;
    let (background, foreground) = if state.cursor {
        (colors.cursor, colors.cursor_foreground)
    } else if state.marked {
        (colors.marked, colors.marked_foreground)
    } else {
        (colors.background, colors.foreground)
    };
    let metadata_color = if state.cursor || state.marked {
        foreground
    } else {
        colors.muted_foreground
    };

    let size_text = if entry.is_parent() {
        String::new()
    } else if entry.is_dir() {
        if folder_pending.contains(entry.path()) {
            rust_i18n::t!("pane.size_calculating").to_string()
        } else if let Some(size) = folder_sizes.get(entry.path()) {
            format_size(*size)
        } else {
            rust_i18n::t!("pane.directory_tag").to_string()
        }
    } else {
        format_size(entry.size())
    };
    let modified_text = if entry.is_parent() {
        String::new()
    } else {
        format_modified(entry.modified())
    };

    let compare = if compare_enabled && !entry.is_dir() && !entry.is_parent() {
        let key = entry.name().to_lowercase();
        match other_modified.get(&key) {
            None => Some(RowCompare {
                marker: "≠",
                color: colors.missing,
            }),
            Some(other) if is_newer(entry.modified(), *other) => Some(RowCompare {
                marker: "↑",
                color: colors.newer,
            }),
            _ => None,
        }
    } else {
        None
    };
    let icon_color = if state.cursor || state.marked {
        foreground
    } else if entry.is_dir() {
        colors.folder_icon
    } else {
        colors.file_icon
    };
    let name_color = match compare {
        Some(compare) if !state.cursor && !state.marked => compare.color,
        _ => foreground,
    };
    let marker_text = compare.map(|compare| compare.marker).unwrap_or("");
    let marker_color = match compare {
        Some(_) if state.cursor || state.marked => foreground,
        Some(compare) => compare.color,
        None => colors.muted_foreground,
    };

    let click_weak = weak.clone();
    let double_click_weak = weak.clone();

    h_flex()
        .id(SharedString::from(format!(
            "pane-row-{}-{index}",
            side.index()
        )))
        .h(theme::row_height())
        .w_full()
        .px_2()
        .gap_2()
        .text_body()
        .bg(background)
        .text_color(foreground)
        .when(!state.cursor && !state.marked, |this| {
            this.hover(|style| style.bg(colors.muted))
        })
        .on_mouse_down(MouseButton::Left, move |event, window, cx| {
            let extend = event.modifiers.shift;
            let toggle = event.modifiers.control || event.modifiers.platform;
            click_weak
                .update(cx, |this, cx| {
                    this.click_row(side, index, extend, toggle, window, cx);
                })
                .ok();
        })
        .on_click(move |event, window, cx| {
            if event.click_count() >= 2 {
                double_click_weak
                    .update(cx, |this, cx| {
                        this.double_click_row(side, index, window, cx);
                    })
                    .ok();
            }
        })
        .child(
            h_flex()
                .w(theme::compare_marker_column())
                .flex_none()
                .justify_center()
                .text_color(marker_color)
                .child(SharedString::from(marker_text)),
        )
        .child(
            Icon::new(if entry.is_dir() {
                IconName::Folder
            } else {
                IconName::File
            })
            .text_color(icon_color),
        )
        .child(
            div()
                .flex_1()
                .min_w_0()
                .truncate()
                .text_color(name_color)
                .child(SharedString::from(entry.name().to_owned())),
        )
        .child(
            h_flex()
                .w(theme::size_column())
                .flex_none()
                .pr_2()
                .justify_end()
                .text_color(metadata_color)
                .child(SharedString::from(size_text)),
        )
        .child(
            h_flex()
                .w(theme::modified_column())
                .flex_none()
                .text_color(metadata_color)
                .child(SharedString::from(modified_text)),
        )
        .into_any_element()
}

fn is_newer(current: Option<SystemTime>, other: Option<SystemTime>) -> bool {
    match (current, other) {
        (Some(current), Some(other)) => current > other,
        _ => false,
    }
}

fn error_banner(
    message: String,
    weak: WeakEntity<TotalNavigator>,
    side: PaneSide,
    border: Hsla,
    danger: Hsla,
) -> AnyElement {
    h_flex()
        .w_full()
        .px_2()
        .py_1()
        .gap_2()
        .text_body()
        .border_b_1()
        .border_color(border)
        .text_color(danger)
        .child(div().flex_1().min_w_0().child(SharedString::from(message)))
        .child(
            Button::new(SharedString::from(format!("retry-{}", side.index())))
                .small()
                .ghost()
                .w(theme::button_width())
                .label(rust_i18n::t!("common.retry").to_string())
                .on_click(move |_, _, cx| {
                    weak.update(cx, |this, cx| this.reload(side, cx)).ok();
                }),
        )
        .into_any_element()
}

/// Текст ошибки для показа в UI.
pub(crate) fn error_message(error: &fm_fs::FsError) -> String {
    use fm_fs::FsError;

    match error {
        FsError::NotFound(path) => rust_i18n::t!(
            "error.not_found",
            path = fm_fs::platform::display_path(path)
        )
        .to_string(),
        FsError::NotADirectory(path) => rust_i18n::t!(
            "error.not_a_directory",
            path = fm_fs::platform::display_path(path)
        )
        .to_string(),
        FsError::NotText(path) => {
            rust_i18n::t!("error.not_text", path = fm_fs::platform::display_path(path)).to_string()
        }
        FsError::PermissionDenied(path) => rust_i18n::t!(
            "error.permission_denied",
            path = fm_fs::platform::display_path(path)
        )
        .to_string(),
        FsError::OutsideSandbox { path, .. } => rust_i18n::t!(
            "error.outside_sandbox",
            path = fm_fs::platform::display_path(path)
        )
        .to_string(),
        FsError::Canceled => rust_i18n::t!("error.canceled").to_string(),
        FsError::Watch(message) => {
            rust_i18n::t!("error.watch", message = message.clone()).to_string()
        }
        FsError::Io { path, message } => rust_i18n::t!(
            "error.io",
            path = fm_fs::platform::display_path(path),
            message = message.clone()
        )
        .to_string(),
    }
}

/// Заголовок списка для статусной строки.
pub(crate) fn row_count_label(count: usize) -> String {
    if count == 1 {
        rust_i18n::t!("pane.status.one_item", count = count).to_string()
    } else {
        rust_i18n::t!("pane.status.items", count = count).to_string()
    }
}

/// Отметки для статусной строки.
pub(crate) fn marked_label(count: usize, size: u64) -> String {
    rust_i18n::t!(
        "pane.status.marked",
        count = count,
        size = format_size(size)
    )
    .to_string()
}

/// Собирает подпись текущего элемента для статусной строки.
pub(crate) fn current_entry_label(entry: &FileEntry) -> String {
    if entry.is_parent() {
        return rust_i18n::t!("pane.parent_label").to_string();
    }
    if entry.is_dir() {
        format!("{}/", entry.name())
    } else {
        format!("{} · {}", entry.name(), format_size(entry.size()))
    }
}
