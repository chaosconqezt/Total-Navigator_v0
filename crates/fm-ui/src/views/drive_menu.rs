//! Пункт попапа выбора диска (`Alt+F1`/`Alt+F2`).

use std::path::PathBuf;

use gpui_kit::component::{ActiveTheme as _, Icon, IconName, h_flex};
use gpui_kit::{AnyElement, App, IntoElement, ParentElement as _, SharedString, Styled as _, div};

use crate::theme::TextToken as _;

/// Один пункт списка дисков.
pub(crate) struct DriveChoice {
    pub(crate) path: PathBuf,
    pub(crate) label: String,
    pub(crate) detail: String,
    pub(crate) enabled: bool,
}

/// Строка попапа: диск и его метка либо свободное место.
pub(crate) fn row(label: &str, detail: &str, cx: &App) -> AnyElement {
    let muted = cx.theme().muted_foreground;
    h_flex()
        .items_center()
        .gap_2()
        .child(Icon::new(IconName::HardDrive).text_color(muted))
        .child(
            div()
                .text_body()
                .min_w_0()
                .overflow_hidden()
                .text_ellipsis()
                .child(SharedString::from(label.to_string())),
        )
        .child(
            div()
                .text_body()
                .flex_shrink_0()
                .text_color(muted)
                .child(SharedString::from(detail.to_string())),
        )
        .into_any_element()
}
