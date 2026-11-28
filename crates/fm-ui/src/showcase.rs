//! Тестовая панель всех GUI-токенов и состояний.

use gpui_kit::component::breadcrumb::{Breadcrumb, BreadcrumbItem};
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::input::{Input, InputState};
use gpui_kit::component::scroll::ScrollableElement as _;
use gpui_kit::component::tag::Tag;
use gpui_kit::component::{
    ActiveTheme as _, Disableable as _, Icon, IconName, Selectable as _, h_flex, v_flex,
};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    AppContext as _, Context, Entity, FontWeight, Hsla, InteractiveElement as _, IntoElement,
    ParentElement as _, Pixels, Render, SharedString, Styled as _, Window, div,
};

use crate::theme;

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
        let background = theme.background;
        let foreground = theme.foreground;
        let muted = theme.muted;
        let muted_foreground = theme.muted_foreground;
        let accent = theme.accent;
        let primary = theme.primary;
        let secondary = theme.secondary;
        let border = theme.border;
        let danger = theme.danger;
        let warning = theme.warning;
        let success = theme.success;
        let radius = theme.radius;
        let selection = theme::selection_background(theme);
        let folder_icon = theme::folder_icon(theme);
        let file_icon = theme::file_icon(theme);
        let missing = theme::compare_missing(theme);
        let newer = theme::compare_newer(theme);
        let mode = theme.mode;
        let row_colors = RowColors {
            background,
            foreground,
            muted,
            muted_foreground,
            cursor: theme::cursor_background(theme, true),
            cursor_foreground: theme::cursor_foreground(theme, true),
            marked: theme::marked_background(theme),
            marked_foreground: theme::marked_foreground(theme),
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
            .bg(background)
            .text_color(foreground)
            .child(
                v_flex()
                    .gap_1()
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
                                "background",
                                background,
                                border,
                                radius,
                                muted_foreground,
                            ))
                            .child(swatch("muted", muted, border, radius, muted_foreground))
                            .child(swatch("accent", accent, border, radius, muted_foreground))
                            .child(swatch(
                                "secondary",
                                secondary,
                                border,
                                radius,
                                muted_foreground,
                            ))
                            .child(swatch("primary", primary, border, radius, muted_foreground))
                            .child(swatch("danger", danger, border, radius, muted_foreground))
                            .child(swatch("warning", warning, border, radius, muted_foreground))
                            .child(swatch("success", success, border, radius, muted_foreground))
                            .child(swatch(
                                "selection",
                                selection,
                                border,
                                radius,
                                muted_foreground,
                            ))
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
                    .child(div().w_full().child(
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
                                        .w_full()
                                        .label(rust_i18n::t!("bottom.view").to_string()),
                                ),
                            )
                            .child(
                                div().flex_1().min_w_0().child(
                                    Button::new("demo-bottom-copy")
                                        .w_full()
                                        .label(rust_i18n::t!("bottom.copy").to_string()),
                                ),
                            )
                            .child(
                                div().flex_1().min_w_0().child(
                                    Button::new("demo-bottom-delete")
                                        .w_full()
                                        .label(rust_i18n::t!("bottom.delete").to_string()),
                                ),
                            )
                            .child(
                                Button::new("demo-bottom-tokens")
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
                                    .child(rust_i18n::t!("app.sandbox").to_string()),
                            )
                            .child(
                                Tag::warning().child(rust_i18n::t!("app.unrestricted").to_string()),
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
                            .child(div().w_64().child(Input::new(&self.filter).cleanable(true)))
                            .child(div().w_64().child(Input::new(&self.rename).disabled(true))),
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
                    .child(
                        v_flex()
                            .border_1()
                            .border_color(border)
                            .rounded(radius)
                            .overflow_hidden()
                            .child(column_header_demo(muted_foreground))
                            .child(row(
                                IconName::Folder,
                                "Documents",
                                "4.2 MB",
                                "2026-11-28 14:32",
                                DemoRowState::Cursor,
                                row_colors,
                                None,
                            ))
                            .child(row(
                                IconName::File,
                                "notes.txt",
                                "1.2 KB",
                                "2026-11-28 11:02",
                                DemoRowState::InactiveCursor,
                                row_colors,
                                None,
                            ))
                            .child(row(
                                IconName::File,
                                "report-final.pdf",
                                "4.8 MB",
                                "2026-11-27 18:45",
                                DemoRowState::Marked,
                                row_colors,
                                None,
                            ))
                            .child(row(
                                IconName::File,
                                "readme.md",
                                "812 B",
                                "2026-11-26 09:10",
                                DemoRowState::Normal,
                                row_colors,
                                None,
                            ))
                            .child(row(
                                IconName::File,
                                "missing-in-other.txt",
                                "2.1 KB",
                                "2026-11-28 15:10",
                                DemoRowState::Normal,
                                row_colors,
                                Some(("≠", row_colors.missing)),
                            ))
                            .child(row(
                                IconName::File,
                                "newer-than-other.txt",
                                "3.4 KB",
                                "2026-11-28 16:05",
                                DemoRowState::Normal,
                                row_colors,
                                Some(("↑", row_colors.newer)),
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
                                "column_header_height()",
                                theme::column_header_height(),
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
            .child(self.render_locale(cx))
    }
}

fn demo_button(id: &'static str, label: &'static str) -> Button {
    Button::new(id).w(theme::button_width()).label(label)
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
    background: Hsla,
    foreground: Hsla,
    muted: Hsla,
    muted_foreground: Hsla,
    cursor: Hsla,
    cursor_foreground: Hsla,
    marked: Hsla,
    marked_foreground: Hsla,
    folder_icon: Hsla,
    file_icon: Hsla,
    missing: Hsla,
    newer: Hsla,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum DemoRowState {
    Normal,
    Cursor,
    InactiveCursor,
    Marked,
}

fn column_header_demo(muted_foreground: Hsla) -> impl IntoElement {
    h_flex()
        .h(theme::column_header_height())
        .w_full()
        .px_2()
        .gap_2()
        .text_color(muted_foreground)
        .child(div().w(theme::compare_marker_column()).flex_none())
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

fn row(
    icon: IconName,
    name: &'static str,
    size: &'static str,
    modified: &'static str,
    state: DemoRowState,
    colors: RowColors,
    compare: Option<(&'static str, Hsla)>,
) -> impl IntoElement {
    let (background, foreground) = match state {
        DemoRowState::Cursor => (colors.cursor, colors.cursor_foreground),
        DemoRowState::InactiveCursor => (colors.muted, colors.foreground),
        DemoRowState::Marked => (colors.marked, colors.marked_foreground),
        DemoRowState::Normal => (colors.background, colors.foreground),
    };
    let metadata = if state == DemoRowState::Normal {
        colors.muted_foreground
    } else {
        foreground
    };
    let icon_color = if state == DemoRowState::Normal {
        if matches!(icon, IconName::Folder) {
            colors.folder_icon
        } else {
            colors.file_icon
        }
    } else {
        foreground
    };
    let name_color = match compare {
        Some((_, color)) if state == DemoRowState::Normal => color,
        _ => foreground,
    };
    let marker = compare.map(|(marker, _)| marker).unwrap_or("");
    let marker_color = match compare {
        Some((_, color)) if state == DemoRowState::Normal => color,
        Some(_) => foreground,
        None => colors.muted_foreground,
    };

    h_flex()
        .h(theme::row_height())
        .w_full()
        .px_2()
        .gap_2()
        .bg(background)
        .text_color(foreground)
        .when(state == DemoRowState::Normal, |this| {
            this.hover(|style| style.bg(colors.muted))
        })
        .child(
            h_flex()
                .w(theme::compare_marker_column())
                .flex_none()
                .justify_center()
                .text_color(marker_color)
                .child(SharedString::from(marker)),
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
