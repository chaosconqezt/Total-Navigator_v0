//! Тестовая панель всех GUI-токенов и состояний.

use gpui_kit::component::breadcrumb::{Breadcrumb, BreadcrumbItem};
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::input::{Input, InputState};
use gpui_kit::component::progress::Progress;
use gpui_kit::component::scroll::ScrollableElement as _;
use gpui_kit::component::tag::Tag;
use gpui_kit::component::{
    ActiveTheme as _, Disableable as _, Icon, IconName, Selectable as _, Sizable as _, h_flex,
    v_flex,
};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    AppContext as _, Context, Entity, FontWeight, Hsla, InteractiveElement as _, IntoElement,
    ParentElement as _, Pixels, Render, SharedString, Styled as _, Window, div,
};
use gpui_kit_theme::roles::RowLook;
use gpui_kit_theme::{
    CONTROL_SIZE, CURSOR_BAR, FOCUS_RING, MARK_BAR, MARK_SLOT, Palette, RADIUS_CONTROL,
    RADIUS_SURFACE, ROW_HEIGHT, SHADOW,
};

use crate::theme;
use crate::theme::TextToken as _;

/// Панель-справочник по дизайн-токенам и базовым контролам.
pub struct Showcase {
    filter: Entity<InputState>,
    rename: Entity<InputState>,
}

impl Showcase {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let filter = cx.new(|cx| {
            InputState::new(window, cx).placeholder(rust_i18n::t!("showcase.filter").to_string())
        });
        let rename = cx.new(|cx| InputState::new(window, cx).default_value("report.txt"));
        Self { filter, rename }
    }

    fn render_locale(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let muted_foreground = cx.theme().muted_foreground;
        let current = gpui_kit::component::locale();

        h_flex()
            .gap_2()
            .child(section_title(
                rust_i18n::t!("showcase.language").to_string(),
                muted_foreground,
            ))
            .child(
                demo_button("locale-ru", "RU")
                    .selected(current.starts_with("ru"))
                    .on_click(cx.listener(|_, _, _, cx| {
                        crate::i18n::set_language("ru");
                        cx.refresh_windows();
                    })),
            )
            .child(
                demo_button("locale-en", "EN")
                    .selected(current.starts_with("en"))
                    .on_click(cx.listener(|_, _, _, cx| {
                        crate::i18n::set_language("en");
                        cx.refresh_windows();
                    })),
            )
    }
}

impl Render for Showcase {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme();
        let palette = theme::palette(cx);
        let background = theme.background;
        let foreground = theme.foreground;
        let muted_foreground = theme.muted_foreground;
        let border = theme.border;
        let radius = theme.radius;
        let selection = theme::selection_background(&palette);
        let cursor = theme::row_background(
            RowLook {
                cursor: true,
                active: true,
                ..RowLook::default()
            },
            &palette,
        );
        let mark = theme::mark_color(&palette);
        let folder_icon = theme::folder_icon(&palette);
        let file_icon = theme::file_icon(&palette);
        let missing = theme::compare_missing(&palette);
        let newer = theme::compare_newer(&palette);
        let mode = theme.mode;
        let row_colors = RowColors {
            palette,
            background,
            muted_foreground,
            hover: theme::row_background(
                RowLook {
                    hover: true,
                    active: true,
                    ..RowLook::default()
                },
                &palette,
            ),
            usage: theme::usage_bar(&palette),
            folder_icon,
            file_icon,
            missing,
            newer,
        };

        v_flex()
            .id("showcase-scroll")
            .w_full()
            .flex_1()
            .min_h_0()
            .overflow_y_scrollbar()
            .p_3()
            .gap_4()
            .text_body()
            .bg(background)
            .text_color(foreground)
            .child(
                v_flex()
                    .gap_1()
                    .text_body()
                    .child(
                        div()
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(rust_i18n::t!("showcase.title").to_string()),
                    )
                    .child(
                        div()
                            .text_color(muted_foreground)
                            .child(rust_i18n::t!("showcase.hint").to_string()),
                    )
                    .child(
                        h_flex()
                            .gap_2()
                            .child(
                                div()
                                    .text_color(muted_foreground)
                                    .child(rust_i18n::t!("showcase.theme").to_string()),
                            )
                            .child(div().child(mode.name().to_string())),
                    ),
            )
            .child(
                v_flex()
                    .gap_2()
                    .child(section_title(
                        rust_i18n::t!("showcase.colors").to_string(),
                        muted_foreground,
                    ))
                    .child(
                        h_flex()
                            .flex_wrap()
                            .gap_2()
                            .child(swatch(
                                "window",
                                palette.window,
                                border,
                                radius,
                                muted_foreground,
                            ))
                            .child(swatch(
                                "chrome",
                                palette.chrome,
                                border,
                                radius,
                                muted_foreground,
                            ))
                            .child(swatch(
                                "panel",
                                palette.panel,
                                border,
                                radius,
                                muted_foreground,
                            ))
                            .child(swatch(
                                "row alt",
                                palette.row_alt,
                                border,
                                radius,
                                muted_foreground,
                            ))
                            .child(swatch(
                                "row hover",
                                palette.row_hover,
                                border,
                                radius,
                                muted_foreground,
                            ))
                            .child(swatch(
                                "row selected",
                                palette.row_selected,
                                border,
                                radius,
                                muted_foreground,
                            ))
                            .child(swatch(
                                "border",
                                palette.border,
                                border,
                                radius,
                                muted_foreground,
                            ))
                            .child(swatch(
                                "text",
                                palette.text,
                                border,
                                radius,
                                muted_foreground,
                            ))
                            .child(swatch(
                                "text muted",
                                palette.text_muted,
                                border,
                                radius,
                                muted_foreground,
                            ))
                            .child(swatch(
                                "text on accent",
                                palette.text_on_accent,
                                border,
                                radius,
                                muted_foreground,
                            ))
                            .child(swatch(
                                "accent",
                                palette.accent,
                                border,
                                radius,
                                muted_foreground,
                            ))
                            .child(swatch(
                                "control",
                                palette.control,
                                border,
                                radius,
                                muted_foreground,
                            ))
                            .child(swatch(
                                "control hover",
                                palette.control_hover,
                                border,
                                radius,
                                muted_foreground,
                            ))
                            .child(swatch(
                                "info",
                                palette.info,
                                border,
                                radius,
                                muted_foreground,
                            ))
                            .child(swatch(
                                "success",
                                palette.success,
                                border,
                                radius,
                                muted_foreground,
                            ))
                            .child(swatch(
                                "warning",
                                palette.warning,
                                border,
                                radius,
                                muted_foreground,
                            ))
                            .child(swatch(
                                "destructive",
                                palette.destructive,
                                border,
                                radius,
                                muted_foreground,
                            ))
                            .child(swatch(
                                "danger",
                                palette.danger,
                                border,
                                radius,
                                muted_foreground,
                            ))
                            .child(swatch(
                                "folder",
                                palette.folder,
                                border,
                                radius,
                                muted_foreground,
                            ))
                            .child(swatch(
                                "selection",
                                selection,
                                border,
                                radius,
                                muted_foreground,
                            ))
                            .child(swatch("cursor", cursor, border, radius, muted_foreground))
                            .child(swatch("mark", mark, border, radius, muted_foreground))
                            .child(swatch(
                                "folder icon",
                                folder_icon,
                                border,
                                radius,
                                muted_foreground,
                            ))
                            .child(swatch(
                                "file icon",
                                file_icon,
                                border,
                                radius,
                                muted_foreground,
                            ))
                            .child(swatch(
                                "compare missing",
                                missing,
                                border,
                                radius,
                                muted_foreground,
                            ))
                            .child(swatch(
                                "compare newer",
                                newer,
                                border,
                                radius,
                                muted_foreground,
                            )),
                    ),
            )
            .child(
                v_flex()
                    .gap_2()
                    .child(section_title(
                        rust_i18n::t!("showcase.path").to_string(),
                        muted_foreground,
                    ))
                    .child(div().w_full().text_body().child(
                        Breadcrumb::new().text_color(foreground).children([
                            BreadcrumbItem::new("sandbox").on_click(|_, _, _| {}),
                            BreadcrumbItem::new("projects").on_click(|_, _, _| {}),
                            BreadcrumbItem::new("total-navigator").disabled(true),
                        ]),
                    )),
            )
            .child(
                v_flex()
                    .gap_2()
                    .child(section_title(
                        rust_i18n::t!("showcase.buttons").to_string(),
                        muted_foreground,
                    ))
                    .child(
                        h_flex()
                            .flex_wrap()
                            .gap_2()
                            .child(demo_button("btn-default", "Default"))
                            .child(demo_button("btn-primary", "Primary").primary())
                            .child(demo_button("btn-outline", "Outline").outline())
                            .child(demo_button("btn-ghost", "Ghost").ghost())
                            .child(demo_button("btn-danger", "Delete").danger())
                            .child(demo_button("btn-disabled", "Disabled").disabled(true))
                            .child(demo_button("btn-loading", "Loading").loading(true)),
                    ),
            )
            .child(
                v_flex()
                    .gap_2()
                    .child(section_title(
                        rust_i18n::t!("showcase.bottom_bar").to_string(),
                        muted_foreground,
                    ))
                    .child(
                        h_flex()
                            .w_full()
                            .gap_2()
                            .child(
                                div().flex_1().min_w_0().child(
                                    Button::new("demo-bottom-view")
                                        .small()
                                        .w_full()
                                        .label(rust_i18n::t!("bottom.view").to_string()),
                                ),
                            )
                            .child(
                                div().flex_1().min_w_0().child(
                                    Button::new("demo-bottom-copy")
                                        .small()
                                        .w_full()
                                        .label(rust_i18n::t!("bottom.copy").to_string()),
                                ),
                            )
                            .child(
                                div().flex_1().min_w_0().child(
                                    Button::new("demo-bottom-delete")
                                        .small()
                                        .w_full()
                                        .label(rust_i18n::t!("bottom.delete").to_string()),
                                ),
                            )
                            .child(
                                Button::new("demo-bottom-tokens")
                                    .small()
                                    .w(theme::button_width())
                                    .label(rust_i18n::t!("showcase.open").to_string()),
                            ),
                    ),
            )
            .child(
                v_flex()
                    .gap_2()
                    .child(section_title(
                        rust_i18n::t!("showcase.badges").to_string(),
                        muted_foreground,
                    ))
                    .child(
                        h_flex()
                            .gap_2()
                            .child(
                                Tag::secondary()
                                    .outline()
                                    .small()
                                    .text_body()
                                    .child(rust_i18n::t!("app.sandbox").to_string()),
                            )
                            .child(
                                Tag::warning()
                                    .small()
                                    .text_body()
                                    .child(rust_i18n::t!("app.unrestricted").to_string()),
                            ),
                    ),
            )
            .child(
                v_flex()
                    .gap_2()
                    .child(section_title(
                        rust_i18n::t!("showcase.progress").to_string(),
                        muted_foreground,
                    ))
                    .child(
                        h_flex()
                            .gap_3()
                            .items_center()
                            .child(
                                Progress::new("showcase-progress")
                                    .small()
                                    .value(62.0)
                                    .w(theme::progress_width()),
                            )
                            .child(
                                Progress::new("showcase-progress-loading")
                                    .small()
                                    .loading(true)
                                    .w(theme::progress_width()),
                            ),
                    ),
            )
            .child(
                v_flex()
                    .gap_2()
                    .child(section_title(
                        rust_i18n::t!("showcase.inputs").to_string(),
                        muted_foreground,
                    ))
                    .child(
                        h_flex()
                            .gap_3()
                            .items_start()
                            .child(
                                div()
                                    .w_64()
                                    .child(Input::new(&self.filter).small().cleanable(true)),
                            )
                            .child(
                                div()
                                    .w_64()
                                    .child(Input::new(&self.rename).small().disabled(true)),
                            ),
                    ),
            )
            .child(
                v_flex()
                    .gap_2()
                    .child(section_title(
                        rust_i18n::t!("showcase.typography").to_string(),
                        muted_foreground,
                    ))
                    .child(
                        v_flex()
                            .gap_1()
                            .text_body()
                            .child(div().child("Regular"))
                            .child(div().font_weight(FontWeight::SEMIBOLD).child("Semibold"))
                            .child(div().font_weight(FontWeight::BOLD).child("Bold"))
                            .child(div().text_color(muted_foreground).child("Muted metadata")),
                    ),
            )
            .child(
                v_flex()
                    .gap_2()
                    .child(section_title(
                        rust_i18n::t!("showcase.rows").to_string(),
                        muted_foreground,
                    ))
                    .child(row_state_strip(row_colors))
                    .child(
                        v_flex()
                            .border_1()
                            .border_color(border)
                            .rounded(radius)
                            .overflow_hidden()
                            .child(column_header_demo(muted_foreground))
                            .child(row(
                                row_colors,
                                DemoRow {
                                    icon: IconName::Folder,
                                    name: "Documents",
                                    size: "4.2 MB",
                                    modified: "2026-11-28 14:32",
                                    state: DemoRowState::CursorMarked,
                                    usage: Some(0.72),
                                    compare: None,
                                },
                            ))
                            .child(row(
                                row_colors,
                                DemoRow {
                                    icon: IconName::File,
                                    name: "notes.txt",
                                    size: "1.2 KB",
                                    modified: "2026-11-28 11:02",
                                    state: DemoRowState::InactiveMarked,
                                    usage: None,
                                    compare: None,
                                },
                            ))
                            .child(row(
                                row_colors,
                                DemoRow {
                                    icon: IconName::File,
                                    name: "report-final.pdf",
                                    size: "4.8 MB",
                                    modified: "2026-11-27 18:45",
                                    state: DemoRowState::Marked,
                                    usage: None,
                                    compare: None,
                                },
                            ))
                            .child(row(
                                row_colors,
                                DemoRow {
                                    icon: IconName::File,
                                    name: "hover.txt",
                                    size: "812 B",
                                    modified: "2026-11-26 09:10",
                                    state: DemoRowState::Hover,
                                    usage: None,
                                    compare: None,
                                },
                            ))
                            .child(row(
                                row_colors,
                                DemoRow {
                                    icon: IconName::File,
                                    name: "readme.md",
                                    size: "1.4 KB",
                                    modified: "2026-11-26 09:10",
                                    state: DemoRowState::Normal,
                                    usage: None,
                                    compare: None,
                                },
                            ))
                            .child(row(
                                row_colors,
                                DemoRow {
                                    icon: IconName::File,
                                    name: "missing-in-other.txt",
                                    size: "2.1 KB",
                                    modified: "2026-11-28 15:10",
                                    state: DemoRowState::Normal,
                                    usage: None,
                                    compare: Some(("≠", row_colors.missing)),
                                },
                            ))
                            .child(row(
                                row_colors,
                                DemoRow {
                                    icon: IconName::File,
                                    name: "newer-than-other.txt",
                                    size: "3.4 KB",
                                    modified: "2026-11-28 16:05",
                                    state: DemoRowState::Normal,
                                    usage: None,
                                    compare: Some(("↑", row_colors.newer)),
                                },
                            )),
                    ),
            )
            .child(
                v_flex()
                    .gap_2()
                    .child(section_title(
                        rust_i18n::t!("showcase.density").to_string(),
                        muted_foreground,
                    ))
                    .child(
                        h_flex()
                            .gap_2()
                            .child(density_box(
                                "row_height()",
                                theme::row_height(),
                                border,
                                muted_foreground,
                            ))
                            .child(density_box(
                                "bar_height()",
                                theme::bar_height(),
                                border,
                                muted_foreground,
                            ))
                            .child(density_box(
                                "toolbar_height()",
                                theme::toolbar_height(),
                                border,
                                muted_foreground,
                            ))
                            .child(density_box(
                                "toolbar_control_size()",
                                theme::toolbar_control_size(),
                                border,
                                muted_foreground,
                            ))
                            .child(density_box(
                                "column_header_height()",
                                theme::column_header_height(),
                                border,
                                muted_foreground,
                            ))
                            .child(density_box(
                                "thumbnail_row_height()",
                                theme::thumbnail_row_height(),
                                border,
                                muted_foreground,
                            ))
                            .child(density_box(
                                "thumbnail_image_height()",
                                theme::thumbnail_image_height(),
                                border,
                                muted_foreground,
                            ))
                            .child(density_box(
                                "compare_marker_column()",
                                theme::compare_marker_column(),
                                border,
                                muted_foreground,
                            )),
                    ),
            )
            .child(
                v_flex()
                    .gap_2()
                    .child(section_title(
                        rust_i18n::t!("showcase.family_tokens").to_string(),
                        muted_foreground,
                    ))
                    .child(
                        h_flex()
                            .flex_wrap()
                            .gap_2()
                            .child(metric(
                                "row height",
                                format!("{:.2} rem", ROW_HEIGHT.0),
                                border,
                                muted_foreground,
                            ))
                            .child(metric(
                                "menu width",
                                format!("{:.2} rem", theme::menu_width().0),
                                border,
                                muted_foreground,
                            ))
                            .child(metric(
                                "thumbnail cell width",
                                format!("{:.2} rem", theme::thumbnail_cell_width().0),
                                border,
                                muted_foreground,
                            ))
                            .child(metric(
                                "encoding width",
                                format!("{:.2} rem", theme::encoding_select_width().0),
                                border,
                                muted_foreground,
                            ))
                            .child(metric(
                                "line ending width",
                                format!("{:.2} rem", theme::line_ending_select_width().0),
                                border,
                                muted_foreground,
                            ))
                            .child(metric(
                                "progress width",
                                format!("{:.2} rem", theme::progress_width().0),
                                border,
                                muted_foreground,
                            ))
                            .child(metric(
                                "progress file width",
                                format!("{:.2} rem", theme::progress_current_width().0),
                                border,
                                muted_foreground,
                            ))
                            .child(metric(
                                "properties width",
                                format!("{:.2} rem", theme::properties_width().0),
                                border,
                                muted_foreground,
                            ))
                            .child(metric(
                                "mass rename width",
                                format!("{:.2} rem", theme::mass_rename_width().0),
                                border,
                                muted_foreground,
                            ))
                            .child(metric(
                                "color panel width",
                                format!("{:.2} rem", theme::color_panel_width().0),
                                border,
                                muted_foreground,
                            ))
                            .child(metric(
                                "search count width",
                                format!("{:.2} rem", theme::search_count_width().0),
                                border,
                                muted_foreground,
                            ))
                            .child(metric(
                                "editor zoom",
                                format!(
                                    "{}–{}%",
                                    theme::EDITOR_ZOOM_STEPS[0],
                                    theme::EDITOR_ZOOM_STEPS
                                        [theme::EDITOR_ZOOM_STEPS.len().saturating_sub(1)]
                                ),
                                border,
                                muted_foreground,
                            ))
                            .child(metric(
                                "viewer zoom",
                                format!(
                                    "{}–{}%",
                                    theme::VIEWER_ZOOM_STEPS[0],
                                    theme::VIEWER_ZOOM_STEPS
                                        [theme::VIEWER_ZOOM_STEPS.len().saturating_sub(1)]
                                ),
                                border,
                                muted_foreground,
                            ))
                            .child(metric(
                                "viewer h-limit",
                                format!("{:.0} px", theme::VIEWER_H_LIMIT),
                                border,
                                muted_foreground,
                            ))
                            .child(metric(
                                "editor window",
                                format!(
                                    "{:.0}×{:.0} px",
                                    f32::from(theme::editor_window_width()),
                                    f32::from(theme::editor_window_height())
                                ),
                                border,
                                muted_foreground,
                            ))
                            .child(metric(
                                "radius control",
                                format!("{RADIUS_CONTROL} px"),
                                border,
                                muted_foreground,
                            ))
                            .child(metric(
                                "radius surface",
                                format!("{RADIUS_SURFACE} px"),
                                border,
                                muted_foreground,
                            ))
                            .child(metric(
                                "focus ring",
                                format!("{FOCUS_RING}"),
                                border,
                                muted_foreground,
                            ))
                            .child(metric(
                                "shadow",
                                format!("{SHADOW}"),
                                border,
                                muted_foreground,
                            ))
                            .child(metric(
                                "control size",
                                format!("{CONTROL_SIZE:?}"),
                                border,
                                muted_foreground,
                            )),
                    ),
            )
            .child(self.render_locale(cx))
    }
}

fn metric(
    label: &'static str,
    value: String,
    border: Hsla,
    muted_foreground: Hsla,
) -> impl IntoElement {
    h_flex()
        .gap_2()
        .px_2()
        .py_1()
        .border_1()
        .border_color(border)
        .text_body()
        .child(
            div()
                .text_color(muted_foreground)
                .child(SharedString::from(label)),
        )
        .child(SharedString::from(value))
}

fn demo_button(id: &'static str, label: &'static str) -> Button {
    Button::new(id)
        .small()
        .w(theme::button_width())
        .label(label)
}

fn section_title(text: String, color: Hsla) -> impl IntoElement {
    div()
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(color)
        .child(SharedString::from(text))
}

fn swatch(
    label: &'static str,
    color: Hsla,
    border: Hsla,
    radius: Pixels,
    label_color: Hsla,
) -> impl IntoElement {
    v_flex()
        .gap_1()
        .w_24()
        .child(
            div()
                .h_8()
                .w_full()
                .rounded(radius)
                .bg(color)
                .border_1()
                .border_color(border),
        )
        .child(
            div()
                .text_color(label_color)
                .child(SharedString::from(label)),
        )
}

#[derive(Clone, Copy)]
struct RowColors {
    palette: Palette,
    background: Hsla,
    muted_foreground: Hsla,
    hover: Hsla,
    usage: Hsla,
    folder_icon: Hsla,
    file_icon: Hsla,
    missing: Hsla,
    newer: Hsla,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum DemoRowState {
    Normal,
    Hover,
    Cursor,
    InactiveCursor,
    Marked,
    CursorMarked,
    InactiveMarked,
}

impl DemoRowState {
    fn look(self) -> RowLook {
        match self {
            Self::Normal => RowLook {
                active: true,
                ..RowLook::default()
            },
            Self::Hover => RowLook {
                hover: true,
                active: true,
                ..RowLook::default()
            },
            Self::Cursor => RowLook {
                cursor: true,
                active: true,
                ..RowLook::default()
            },
            Self::InactiveCursor => RowLook {
                cursor: true,
                active: false,
                ..RowLook::default()
            },
            Self::Marked => RowLook {
                marked: true,
                active: true,
                ..RowLook::default()
            },
            Self::CursorMarked => RowLook {
                cursor: true,
                marked: true,
                active: true,
                ..RowLook::default()
            },
            Self::InactiveMarked => RowLook {
                cursor: true,
                marked: true,
                active: false,
                ..RowLook::default()
            },
        }
    }
}

struct DemoRow {
    icon: IconName,
    name: &'static str,
    size: &'static str,
    modified: &'static str,
    state: DemoRowState,
    usage: Option<f32>,
    compare: Option<(&'static str, Hsla)>,
}

fn column_header_demo(muted_foreground: Hsla) -> impl IntoElement {
    h_flex()
        .h(theme::column_header_height())
        .w_full()
        .px_2()
        .gap_2()
        .text_body()
        .text_color(muted_foreground)
        .child(div().w(theme::compare_marker_column()).flex_none())
        .child(div().w(MARK_SLOT).flex_none())
        .child(
            div()
                .flex_1()
                .child(format!("{} ▲", rust_i18n::t!("pane.column.name"))),
        )
        .child(
            h_flex()
                .w(theme::size_column())
                .flex_none()
                .pr_2()
                .justify_end()
                .child(rust_i18n::t!("pane.column.size").to_string()),
        )
        .child(
            h_flex()
                .w(theme::modified_column())
                .flex_none()
                .child(rust_i18n::t!("pane.column.modified").to_string()),
        )
}

fn row_state_strip(colors: RowColors) -> impl IntoElement {
    let states = [
        ("cursor", DemoRowState::Cursor),
        ("inactive", DemoRowState::InactiveCursor),
        ("marked", DemoRowState::Marked),
        ("cursor+marked", DemoRowState::CursorMarked),
        ("inactive+marked", DemoRowState::InactiveMarked),
        ("hover", DemoRowState::Hover),
    ];

    h_flex().gap_2().children(states.map(|(label, state)| {
        let look = state.look();
        let background = theme::row_background(look, &colors.palette);
        let foreground = theme::row_foreground(look, &colors.palette);
        let bar = (look.cursor && look.active).then(|| theme::cursor_bar(&colors.palette));
        let mark_bar = theme::mark_bar(look, &colors.palette);
        v_flex()
            .flex_1()
            .min_w_0()
            .gap_1()
            .child(
                h_flex()
                    .relative()
                    .h(theme::row_height())
                    .w_full()
                    .px_2()
                    .gap_2()
                    .text_body()
                    .bg(background)
                    .text_color(foreground)
                    .when_some(bar, |this, color| {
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
                    .child(
                        h_flex()
                            .w(theme::compare_marker_column())
                            .flex_none()
                            .justify_center(),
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
                    .child(div().min_w_0().truncate().child(SharedString::from(label))),
            )
            .child(
                div()
                    .text_color(colors.muted_foreground)
                    .child(SharedString::from(label)),
            )
    }))
}

fn row(colors: RowColors, demo: DemoRow) -> impl IntoElement {
    let DemoRow {
        icon,
        name,
        size,
        modified,
        state,
        usage,
        compare,
    } = demo;
    let look = state.look();
    let background = theme::row_background(look, &colors.palette);
    let foreground = theme::row_foreground(look, &colors.palette);
    let name_foreground = theme::row_name_foreground(look, &colors.palette);
    let is_cursor = look.cursor;
    let is_marked = look.marked;
    let is_normal = !is_cursor && !is_marked;
    let metadata = if is_normal {
        colors.muted_foreground
    } else {
        foreground
    };
    let icon_color = if is_normal {
        if matches!(icon, IconName::Folder) {
            colors.folder_icon
        } else {
            colors.file_icon
        }
    } else {
        foreground
    };
    let name_color = match compare {
        Some((_, color)) if is_normal => color,
        _ => name_foreground,
    };
    let marker = compare.map(|(marker, _)| marker).unwrap_or("");
    let marker_color = match compare {
        Some((_, color)) if is_normal => color,
        Some(_) => foreground,
        None => colors.muted_foreground,
    };
    let mark_bar = theme::mark_bar(look, &colors.palette);
    let cursor_bar = (is_cursor && look.active).then(|| theme::cursor_bar(&colors.palette));

    h_flex()
        .h(theme::row_height())
        .w_full()
        .relative()
        .px_2()
        .gap_2()
        .text_body()
        .bg(background)
        .border_1()
        .border_color(colors.background.opacity(0.0))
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
        .when(is_normal, |this| this.hover(|style| style.bg(colors.hover)))
        .child(
            h_flex()
                .w(theme::compare_marker_column())
                .flex_none()
                .justify_center()
                .text_color(marker_color)
                .child(SharedString::from(marker)),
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
        .child(Icon::new(icon).text_color(icon_color))
        .child(
            div()
                .flex_1()
                .min_w_0()
                .truncate()
                .text_color(name_color)
                .child(SharedString::from(name)),
        )
        .child(
            h_flex()
                .w(theme::size_column())
                .flex_none()
                .pr_2()
                .justify_end()
                .text_color(metadata)
                .child(SharedString::from(size)),
        )
        .child(
            h_flex()
                .w(theme::modified_column())
                .flex_none()
                .text_color(metadata)
                .child(SharedString::from(modified)),
        )
}

fn density_box(
    label: &'static str,
    height: gpui_kit::Rems,
    border: Hsla,
    muted_foreground: Hsla,
) -> impl IntoElement {
    h_flex()
        .h(height)
        .px_2()
        .items_center()
        .border_1()
        .border_color(border)
        .text_color(muted_foreground)
        .child(SharedString::from(label))
}
