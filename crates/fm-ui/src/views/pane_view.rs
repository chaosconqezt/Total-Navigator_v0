//! Виртуализированный список файлов (`uniform_list`).

use std::collections::{BTreeSet, HashMap, HashSet};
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
    Anchor, AnyElement, AppContext as _, Context, ExternalPaths, FontWeight, Hsla,
    InteractiveElement as _, IntoElement, MouseButton, ObjectFit, ParentElement as _, Pixels,
    Render, SharedString, StatefulInteractiveElement as _, Styled as _, StyledImage as _,
    UniformListScrollHandle, WeakEntity, Window, anchored, deferred, div, img, uniform_list,
};
use gpui_kit_theme::roles::{self, RowLook};
use gpui_kit_theme::{CURSOR_BAR, MARK_BAR, MARK_SLOT, PANE_UNDERLINE, Palette};

use crate::app::TotalNavigator;
use crate::theme;
use crate::theme::TextToken as _;

/// Цвета строки, снятые из темы на время кадра.
#[derive(Clone, Copy)]
struct RowColors {
    palette: Palette,
    background: Hsla,
    foreground: Hsla,
    muted_foreground: Hsla,
    hover: Hsla,
    /// Заливка панели и строки, на которую сейчас бросят файлы.
    drop: Hsla,
    usage: Hsla,
    border: Hsla,
    folder_icon: Hsla,
    file_icon: Hsla,
    missing: Hsla,
    newer: Hsla,
    radius: Pixels,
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
    active: bool,
    usage_max: u64,
}

/// Сегмент кликабельного пути в заголовке панели.
struct PathSegment {
    label: String,
    path: Option<PathBuf>,
}

/// Набор файлов, который тащат из панели.
///
/// Пути живут в `Rc`, чтобы каждая видимая строка не копировала весь набор
/// отметок: полезная нагрузка собирается один раз за кадр.
struct DraggedFiles {
    paths: Rc<Vec<PathBuf>>,
}

/// Маленькая плашка, которая летит за курсором при перетаскивании.
struct DragChip {
    count: usize,
}

impl Render for DragChip {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme();
        h_flex()
            .px_2()
            .py_1()
            .gap_2()
            .rounded(theme.radius)
            .bg(theme.popover)
            .border_1()
            .border_color(theme.border)
            .text_body()
            .child(Icon::new(IconName::File).text_color(theme.muted_foreground))
            .child(SharedString::from(self.count.to_string()))
    }
}

pub(crate) fn render_pane(
    app: &TotalNavigator,
    side: PaneSide,
    cx: &mut Context<TotalNavigator>,
) -> AnyElement {
    let theme = cx.theme();
    let palette = theme::palette(cx);
    let active = app.state().active() == side;
    let tab = app.state().pane(side).tab();
    let thumbnails = tab.view().is_thumbnails();
    let rows = tab.rows_rc();
    let marked = tab.marked_rc();
    let cursor = tab.cursor();
    let sort = tab.sort();
    let loading = app.is_loading(side);
    let error = app.pane_error(side);

    let colors = RowColors {
        palette,
        background: theme.background,
        foreground: theme.foreground,
        muted_foreground: theme.muted_foreground,
        hover: theme::row_background(
            RowLook {
                hover: true,
                active,
                ..RowLook::default()
            },
            &palette,
        ),
        drop: theme.drop_target,
        usage: theme::usage_bar(&palette),
        border: theme.border,
        folder_icon: theme::folder_icon(&palette),
        file_icon: theme::file_icon(&palette),
        missing: theme::compare_missing(&palette),
        newer: theme::compare_newer(&palette),
        radius: theme.radius,
    };
    let border = theme.border;
    // Шапка одинакова у обеих панелей: «какая панель» показывает только
    // акцентная линия снизу, а не заливка заголовка.
    let header_background = palette.chrome;
    let header_foreground = theme.foreground;
    let header_accent = roles::pane_header_underline(&palette);
    let muted_foreground = theme.muted_foreground;
    let danger = theme.danger;

    let weak = app.downgrade(cx);
    let folder_sizes = app.folder_sizes();
    let folder_pending = app.folder_sizes_pending();
    let other_loading = app.is_loading(side.other());
    // Карта сравнения строится при чтении каталога, а не на каждый кадр.
    let other_modified: Rc<HashMap<String, Option<SystemTime>>> = if other_loading {
        Rc::new(HashMap::new())
    } else {
        app.compare_map(side.other())
    };
    // Все отметки — один раз на кадр, а не на каждую видимую строку.
    let marked_paths: Rc<Vec<PathBuf>> = Rc::new(marked.iter().cloned().collect());
    // Полоса размера масштабируется по самой большой папке в видимом списке.
    let usage_max = rows
        .iter()
        .filter(|entry| entry.is_dir() && !entry.is_parent())
        .filter_map(|entry| folder_sizes.get(entry.path()).copied())
        .max()
        .unwrap_or(0);

    let path_element: AnyElement = match tab.path() {
        Some(full_path) => path_breadcrumb(
            side,
            full_path,
            tab.boundary(),
            header_foreground,
            weak.clone(),
        ),
        None => div()
            .flex_1()
            .min_w_0()
            .truncate()
            .text_body()
            .text_color(header_foreground)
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
    let list_marked_paths = marked_paths.clone();
    let compare_enabled = !other_loading;
    let grid_rows = rows.clone();
    let grid_marked = marked.clone();
    let grid_marked_paths = marked_paths.clone();

    let list = uniform_list(
        SharedString::from(format!("pane-rows-{}", side.index())),
        count,
        move |range, _, _| {
            range
                .map(|index| {
                    let entry = &rows[index];
                    let look = row_look(index, entry, cursor, &marked, active);
                    let drag_paths = if look.marked {
                        list_marked_paths.clone()
                    } else {
                        Rc::new(vec![entry.path().to_path_buf()])
                    };
                    render_row(
                        index,
                        entry,
                        drag_paths,
                        look,
                        list_weak.clone(),
                        side,
                        RowContext {
                            colors,
                            folder_sizes: &list_folder_sizes,
                            folder_pending: &list_folder_pending,
                            other_modified: &list_other_modified,
                            compare_enabled,
                            active,
                            usage_max,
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
    } else if thumbnails {
        thumbnail_grid(
            grid_rows,
            app.thumbnail_columns(),
            cursor,
            grid_marked,
            grid_marked_paths,
            app.thumbnail_images(side),
            colors,
            active,
            weak.clone(),
            side,
            app.pane_scroll(side),
        )
    } else {
        list.into_any_element()
    };

    let drop_target = tab
        .path()
        .map(Path::to_path_buf)
        .or_else(|| tab.source().base_path().map(Path::to_path_buf));
    let drop_weak = weak.clone();
    let drag_highlight = colors.drop;
    let internal_weak = drop_weak.clone();
    let internal_target = drop_target.clone();
    let external_target = drop_target.clone();
    let body = v_flex()
        .id(SharedString::from(format!("pane-body-{}", side.index())))
        .flex_1()
        .min_h_0()
        .w_full()
        .can_drop(|value, _, _| value.is::<DraggedFiles>() || value.is::<ExternalPaths>())
        .drag_over::<DraggedFiles>(move |style, _, _, _| style.bg(drag_highlight))
        .drag_over::<ExternalPaths>(move |style, _, _, _| style.bg(drag_highlight))
        .on_drop(move |drag: &DraggedFiles, window, cx| {
            let Some(target) = internal_target.clone() else {
                return;
            };
            let move_mode = !window.modifiers().control;
            internal_weak
                .update(cx, |this, cx| {
                    this.drop_files(target, drag.paths.to_vec(), move_mode, window, cx);
                })
                .ok();
        })
        .on_drop(move |paths: &ExternalPaths, window, cx| {
            let Some(target) = external_target.clone() else {
                return;
            };
            drop_weak
                .update(cx, |this, cx| {
                    this.drop_external_files(target, paths.paths().to_vec(), window, cx);
                })
                .ok();
        })
        .child(body)
        .into_any_element();

    v_flex()
        .flex_1()
        .min_w_0()
        .h_full()
        .bg(colors.background)
        .on_mouse_down(
            MouseButton::Left,
            cx.listener(move |this, _, window, cx| {
                this.focus_pane(side, window, cx);
            }),
        )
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
                .when(active, |this| {
                    this.border_b(PANE_UNDERLINE).border_color(header_accent)
                })
                .when(!active, |this| this.border_b_1().border_color(border))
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
                    this.child(
                        div()
                            .text_color(header_foreground)
                            .child(SharedString::from(
                                rust_i18n::t!("pane.filter.chip", query = tab.filter().query())
                                    .to_string(),
                            )),
                    )
                })
                .when(loading, |this| {
                    this.child(
                        div()
                            .text_color(header_foreground)
                            .child(rust_i18n::t!("pane.loading").to_string()),
                    )
                })
                .when(!tab_counter.is_empty(), |this| {
                    this.child(
                        div()
                            .text_color(header_foreground)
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
        .when(!thumbnails, |this| {
            this.child(column_header(sort, colors, side, cx))
        })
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
    foreground: Hsla,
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
        .child(Breadcrumb::new().text_color(foreground).children(items))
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
        .child(div().w(MARK_SLOT).flex_none())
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
                .hover(|style| style.bg(colors.hover))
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
                .hover(|style| style.bg(colors.hover))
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
                .hover(|style| style.bg(colors.hover))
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

/// Предел размера файла, для которого сетка грузит полноразмерный эскиз.
const THUMBNAIL_PREVIEW_LIMIT: u64 = 32 * 1024 * 1024;

/// Один предикат для списка и сетки: курсор и отметка независимы, `..` не
/// отмечается никогда.
fn row_look(
    index: usize,
    entry: &FileEntry,
    cursor: usize,
    marked: &BTreeSet<PathBuf>,
    active: bool,
) -> RowLook {
    RowLook {
        cursor: index == cursor,
        marked: fm_core::pane::row_is_marked(marked, entry),
        hover: false,
        active,
    }
}

/// Сетка эскизов: строки `uniform_list` по несколько ячеек.
#[allow(clippy::too_many_arguments)]
fn thumbnail_grid(
    rows: Rc<Vec<FileEntry>>,
    columns: usize,
    cursor: usize,
    marked: Rc<BTreeSet<PathBuf>>,
    marked_paths: Rc<Vec<PathBuf>>,
    images: Rc<HashSet<PathBuf>>,
    colors: RowColors,
    active: bool,
    weak: WeakEntity<TotalNavigator>,
    side: PaneSide,
    scroll: &UniformListScrollHandle,
) -> AnyElement {
    let columns = columns.max(1);
    let count = rows.len().div_ceil(columns);
    uniform_list(
        SharedString::from(format!("pane-thumbs-{}", side.index())),
        count,
        move |range, _, _| {
            range
                .map(|row| {
                    let start = row * columns;
                    let cells: Vec<AnyElement> = (0..columns)
                        .map(|offset| match rows.get(start + offset) {
                            Some(entry) => thumbnail_cell(
                                start + offset,
                                entry,
                                &marked,
                                &marked_paths,
                                &images,
                                colors,
                                cursor,
                                active,
                                &weak,
                                side,
                            ),
                            None => div().flex_1().min_w_0().h_full().into_any_element(),
                        })
                        .collect();
                    h_flex()
                        .h(theme::thumbnail_row_height())
                        .w_full()
                        .px_2()
                        .gap_2()
                        .children(cells)
                        .into_any_element()
                })
                .collect::<Vec<AnyElement>>()
        },
    )
    .track_scroll(scroll)
    .flex_1()
    .min_h_0()
    .w_full()
    .into_any_element()
}

/// Одна ячейка сетки эскизов: картинка, подпись и выделение.
#[allow(clippy::too_many_arguments)]
fn thumbnail_cell(
    index: usize,
    entry: &FileEntry,
    marked: &BTreeSet<PathBuf>,
    marked_paths: &Rc<Vec<PathBuf>>,
    images: &HashSet<PathBuf>,
    colors: RowColors,
    cursor: usize,
    active: bool,
    weak: &WeakEntity<TotalNavigator>,
    side: PaneSide,
) -> AnyElement {
    let look = row_look(index, entry, cursor, marked, active);
    let background = theme::row_background(look, &colors.palette);
    let foreground = theme::row_foreground(look, &colors.palette);
    let name_foreground = theme::row_name_foreground(look, &colors.palette);
    let mark_bar = theme::mark_bar(look, &colors.palette);
    let border = colors.background.opacity(0.0);
    let icon_color = if look.cursor || look.marked {
        foreground
    } else if entry.is_dir() {
        colors.folder_icon
    } else {
        colors.file_icon
    };
    let drag_paths: Rc<Vec<PathBuf>> = if look.marked {
        marked_paths.clone()
    } else {
        Rc::new(vec![entry.path().to_path_buf()])
    };

    let thumb: AnyElement = if entry.is_dir() || entry.is_parent() {
        thumbnail_placeholder(IconName::Folder, icon_color)
    } else if images.contains(entry.path()) && entry.size() <= THUMBNAIL_PREVIEW_LIMIT {
        let loading_color = colors.muted_foreground;
        let fallback_color = colors.file_icon;
        img(entry.path())
            .id(SharedString::from(format!(
                "pane-thumb-{}-{}",
                side.index(),
                entry.path().display()
            )))
            .w_full()
            .h_full()
            .object_fit(ObjectFit::Contain)
            .with_loading(move || thumbnail_placeholder(IconName::File, loading_color))
            .with_fallback(move || thumbnail_placeholder(IconName::File, fallback_color))
            .into_any_element()
    } else {
        thumbnail_placeholder(IconName::File, icon_color)
    };

    let click_weak = weak.clone();
    let double_click_weak = weak.clone();

    v_flex()
        .id(SharedString::from(format!(
            "pane-thumb-cell-{}-{index}",
            side.index()
        )))
        .flex_1()
        .min_w_0()
        .h_full()
        .relative()
        .items_center()
        .justify_center()
        .gap_1()
        .p_1()
        .rounded(colors.radius)
        .overflow_hidden()
        .bg(background)
        .border_1()
        .border_color(border)
        .when_some(mark_bar, |this, color| {
            this.child(
                div()
                    .absolute()
                    .top_0()
                    .bottom_0()
                    .left_0()
                    .w(MARK_BAR)
                    .bg(color),
            )
        })
        .when(!look.cursor && !look.marked, |this| {
            this.hover(|style| style.bg(colors.hover))
        })
        .when(!entry.is_parent(), |this| {
            this.on_drag(DraggedFiles { paths: drag_paths }, |drag, _, _, cx| {
                cx.new(|_| DragChip {
                    count: drag.paths.len(),
                })
            })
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
                .w_full()
                .h(theme::thumbnail_image_height())
                .justify_center()
                .overflow_hidden()
                .child(thumb),
        )
        .child(
            div()
                .w_full()
                .min_w_0()
                .truncate()
                .text_center()
                .text_color(name_foreground)
                .child(SharedString::from(entry.name().to_owned())),
        )
        .into_any_element()
}

/// Иконка вместо эскиза: каталог, не-картинка или битый файл.
fn thumbnail_placeholder(icon: IconName, color: Hsla) -> AnyElement {
    Icon::new(icon)
        .with_size(theme::thumbnail_icon_size())
        .text_color(color)
        .into_any_element()
}

fn render_row(
    index: usize,
    entry: &FileEntry,
    drag_paths: Rc<Vec<PathBuf>>,
    look: RowLook,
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
        active,
        usage_max,
    } = context;
    let is_cursor = look.cursor;
    let is_marked = look.marked;
    let background = theme::row_background(look, &colors.palette);
    let foreground = theme::row_foreground(look, &colors.palette);
    let name_foreground = theme::row_name_foreground(look, &colors.palette);
    let metadata_color = if is_cursor || is_marked {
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
        let key = entry
            .path()
            .file_name()
            .map(|name| name.to_string_lossy().to_lowercase())
            .unwrap_or_else(|| entry.name().to_lowercase());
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
    let icon_color = if is_cursor || is_marked {
        foreground
    } else if entry.is_dir() {
        colors.folder_icon
    } else {
        colors.file_icon
    };
    let name_color = match compare {
        Some(compare) if !is_cursor && !is_marked => compare.color,
        _ => name_foreground,
    };
    let marker_text = compare.map(|compare| compare.marker).unwrap_or("");
    let marker_color = match compare {
        Some(_) if is_cursor || is_marked => foreground,
        Some(compare) => compare.color,
        None => colors.muted_foreground,
    };
    let mark_bar = theme::mark_bar(look, &colors.palette);
    let cursor_bar = (is_cursor && active).then(|| theme::cursor_bar(&colors.palette));

    let click_weak = weak.clone();
    let double_click_weak = weak.clone();
    let usage = if entry.is_dir() && !entry.is_parent() && usage_max > 0 {
        folder_sizes
            .get(entry.path())
            .map(|size| (*size as f32 / usage_max as f32).clamp(0.0, 1.0))
    } else {
        None
    };

    h_flex()
        .id(SharedString::from(format!(
            "pane-row-{}-{index}",
            side.index()
        )))
        .when(!entry.is_parent(), |this| {
            this.on_drag(DraggedFiles { paths: drag_paths }, |drag, _, _, cx| {
                cx.new(|_| DragChip {
                    count: drag.paths.len(),
                })
            })
        })
        .when(entry.is_dir() && !entry.is_parent(), |this| {
            let target = entry.path().to_path_buf();
            let drag_highlight = colors.drop;
            let internal_target = target.clone();
            let external_target = target.clone();
            let drop_weak = weak.clone();
            let external_weak = weak.clone();
            this.can_drop(|value, _, _| value.is::<DraggedFiles>() || value.is::<ExternalPaths>())
                .drag_over::<DraggedFiles>(move |style, _, _, _| style.bg(drag_highlight))
                .drag_over::<ExternalPaths>(move |style, _, _, _| style.bg(drag_highlight))
                .on_drop(move |drag: &DraggedFiles, window, cx| {
                    let move_mode = !window.modifiers().control;
                    drop_weak
                        .update(cx, |this, cx| {
                            this.drop_files(
                                internal_target.clone(),
                                drag.paths.to_vec(),
                                move_mode,
                                window,
                                cx,
                            );
                        })
                        .ok();
                })
                .on_drop(move |paths: &ExternalPaths, window, cx| {
                    external_weak
                        .update(cx, |this, cx| {
                            this.drop_external_files(
                                external_target.clone(),
                                paths.paths().to_vec(),
                                window,
                                cx,
                            );
                        })
                        .ok();
                })
        })
        .h(theme::row_height())
        .w_full()
        .relative()
        .px_2()
        .gap_2()
        .text_body()
        .bg(background)
        .text_color(foreground)
        .when_some(cursor_bar, |this, color| {
            this.child(
                div()
                    .absolute()
                    .top_0()
                    .bottom_0()
                    .left_0()
                    .w(CURSOR_BAR)
                    .bg(color),
            )
        })
        .when_some(usage, |this, fraction| {
            this.child(
                h_flex()
                    .absolute()
                    .top_0()
                    .bottom_0()
                    .left_0()
                    .right_0()
                    .child(div().h_full().flex_grow(fraction).bg(colors.usage))
                    .child(div().h_full().flex_grow((1.0 - fraction).max(0.0))),
            )
        })
        .when(!is_cursor && !is_marked, |this| {
            this.hover(|style| style.bg(colors.hover))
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
            h_flex()
                .w(MARK_SLOT)
                .h_full()
                .flex_none()
                .items_center()
                .when_some(mark_bar, |this, color| {
                    this.child(div().w(MARK_BAR).h_full().bg(color))
                }),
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
/// Превью файла в неактивной панели (`Ctrl+Q`).
pub(crate) fn render_quick_view(
    app: &TotalNavigator,
    side: PaneSide,
    cx: &mut Context<TotalNavigator>,
) -> AnyElement {
    let theme = cx.theme();
    let chrome = theme::palette(cx).chrome;
    let title = app.quick_view_title();
    let preview = app.quick_view_preview();

    let mut header = h_flex()
        .h(theme::bar_height())
        .px_2()
        .gap_2()
        .text_body()
        .bg(chrome)
        .border_b_1()
        .border_color(theme.border)
        .child(
            div()
                .flex_none()
                .text_color(theme.muted_foreground)
                .child(SharedString::from(
                    rust_i18n::t!("viewer.quick_view").to_string(),
                )),
        );
    if let Some(title) = title {
        header = header.child(
            div()
                .flex_1()
                .min_w_0()
                .truncate()
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(theme.foreground)
                .child(SharedString::from(title)),
        );
    }

    let body: AnyElement =
        match preview {
            Some(preview) => preview.into_any_element(),
            None => v_flex()
                .flex_1()
                .min_h_0()
                .items_center()
                .justify_center()
                .child(div().text_body().text_color(theme.muted_foreground).child(
                    SharedString::from(rust_i18n::t!("viewer.no_file").to_string()),
                ))
                .into_any_element(),
        };

    v_flex()
        .flex_1()
        .min_w_0()
        .h_full()
        .bg(theme.background)
        .when(side == PaneSide::Right, |this| {
            this.border_l_1().border_color(theme.border)
        })
        .child(header)
        .child(body)
        .into_any_element()
}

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
        FsError::Changed(path) => {
            rust_i18n::t!("error.changed", path = fm_fs::platform::display_path(path)).to_string()
        }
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
///
/// Отметки живут в обеих панелях, но статус описывает активную. Чужие отметки
/// показываем только числом в скобках, чтобы счётчик не выглядел ошибкой.
pub(crate) fn marked_label(count: usize, size: u64, other: usize) -> String {
    if other > 0 {
        rust_i18n::t!(
            "pane.status.marked_other",
            count = count,
            size = format_size(size),
            other = other
        )
        .to_string()
    } else {
        rust_i18n::t!(
            "pane.status.marked",
            count = count,
            size = format_size(size)
        )
        .to_string()
    }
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
