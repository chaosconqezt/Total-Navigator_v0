//! HEX-палитра редактора и маркеры строк в gutter.

use std::time::Duration;

use gpui_kit::component::ActiveTheme as _;
use gpui_kit::component::color_picker::{ColorPicker, ColorPickerEvent, ColorPickerState};
use gpui_kit::component::scroll::ScrollableElement as _;
use gpui_kit::component::{Colorize as _, Sizable as _, h_flex, v_flex};
use gpui_kit::{
    Anchor, AnyElement, AppContext as _, Context, FontWeight, InteractiveElement as _, IntoElement,
    ParentElement as _, SharedString, Styled as _, Subscription, Window, div,
};

use super::EditorWindow;
use super::validation::CheckStatus;
use crate::theme;
use crate::theme::TextToken as _;

/// Один цвет в палитре и его пикер.
pub(super) struct ColorSwatch {
    hex: String,
    count: usize,
    picker: gpui_kit::Entity<ColorPickerState>,
    _subscription: Subscription,
}

/// `#RRGGBB` из цвета пикера; альфа в текстовый HEX не попадает.
fn color_hex(color: gpui_kit::Hsla) -> String {
    let hex = color.to_hex().to_ascii_uppercase();
    let digits = hex.trim_start_matches('#');
    format!("#{}", &digits[..digits.len().min(6)])
}

impl EditorWindow {
    pub(super) fn schedule_editor_color_scan(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.scan_generation = self.scan_generation.wrapping_add(1);
        let generation = self.scan_generation;

        cx.spawn_in(window, async move |this, cx| {
            cx.background_executor()
                .timer(Duration::from_millis(200))
                .await;
            this.update_in(cx, |this, window, cx| {
                if this.scan_generation != generation {
                    return;
                }
                this.refresh_editor_colors_now(window, cx);
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    pub(super) fn refresh_editor_colors_now(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.scan_generation = self.scan_generation.wrapping_add(1);
        let text = self.editor.read(cx).value();
        self.colors = fm_core::color::scan_hex_colors(&text);
        self.sync_swatches(window, cx);
        self.apply_gutter(cx);
    }

    pub(super) fn apply_gutter(&mut self, cx: &mut Context<Self>) {
        let danger = cx.theme().danger;
        let mut decorations = Vec::new();
        for color in &self.colors {
            let Some(parsed) = gpui_kit::Hsla::parse_hex(&color.hex).ok() else {
                continue;
            };
            for range in &color.ranges {
                decorations.push(
                    gpui_kit::component::input::GutterDecoration::new(range.clone())
                        .with_color(parsed),
                );
            }
        }
        if let CheckStatus::Invalid { error, .. } = &self.check {
            decorations.push(
                gpui_kit::component::input::GutterDecoration::new(error.range.clone())
                    .with_color(danger),
            );
        }
        self.gutter.set(decorations, cx);
    }

    fn sync_swatches(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let colors = std::mem::take(&mut self.colors);
        let mut previous = std::mem::take(&mut self.swatches);
        let mut next = Vec::with_capacity(colors.len());

        for color in &colors {
            if let Some(index) = previous.iter().position(|swatch| swatch.hex == color.hex) {
                let mut swatch = previous.remove(index);
                swatch.count = color.count();
                next.push(swatch);
                continue;
            }
            let Some(value) = gpui_kit::Hsla::parse_hex(&color.hex).ok() else {
                continue;
            };
            let picker = cx.new(|cx| ColorPickerState::new(window, cx).default_value(value));
            let entity = picker.clone();
            let subscription = cx.subscribe_in(
                &picker,
                window,
                move |this, _, event: &ColorPickerEvent, window, cx| {
                    if let ColorPickerEvent::Change(Some(color)) = event {
                        // Текстовый HEX в коде — только 6 цифр. Альфа-слайдер
                        // пикера не прячется API, поэтому значение принудительно
                        // делаем непрозрачным: иначе палитра и gutter разойдутся.
                        let opaque = color.opacity(1.0);
                        if (color.a - 1.0).abs() > f32::EPSILON {
                            entity.update(cx, |state, cx| state.set_value(opaque, window, cx));
                        }
                        this.apply_color(entity.clone(), color_hex(opaque), window, cx);
                    }
                },
            );
            next.push(ColorSwatch {
                hex: color.hex.clone(),
                count: color.count(),
                picker,
                _subscription: subscription,
            });
        }

        self.colors = colors;
        self.swatches = next;
    }

    fn apply_color(
        &mut self,
        picker: gpui_kit::Entity<ColorPickerState>,
        new_hex: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.readonly {
            self.notice = Some(rust_i18n::t!("editor.readonly_notice").to_string());
            cx.notify();
            return;
        }
        let Some(swatch) = self.swatches.iter().find(|swatch| swatch.picker == picker) else {
            return;
        };
        let old_hex = swatch.hex.clone();
        if old_hex == new_hex {
            return;
        }

        let state = self.editor.clone();

        cx.spawn_in(window, async move |this, cx| {
            state
                .update_in(cx, |state, window, cx| {
                    let live = state.value();
                    let ranges = fm_core::color::scan_hex_colors(&live)
                        .into_iter()
                        .find(|group| group.hex == old_hex)
                        .map(|group| group.ranges)
                        .unwrap_or_default();
                    for range in ranges.iter().rev() {
                        state.set_selected_range(range.clone(), cx);
                        state.replace(new_hex.clone(), window, cx);
                    }
                })
                .ok();

            this.update_in(cx, |this, window, cx| {
                if let Some(swatch) = this
                    .swatches
                    .iter_mut()
                    .find(|swatch| swatch.picker == picker)
                {
                    swatch.hex = new_hex.clone();
                }
                this.set_dirty(true, window);
                this.refresh_editor_colors_now(window, cx);
                this.schedule_check(window, cx);
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    pub(super) fn render_colors(&self, cx: &Context<Self>) -> AnyElement {
        let palette = cx.theme();
        let rows = self.swatches.iter().map(|swatch| {
            h_flex()
                .h(theme::row_height())
                .w_full()
                .px_2()
                .gap_2()
                .text_body()
                .child(
                    ColorPicker::new(&swatch.picker)
                        .small()
                        .anchor(Anchor::BottomRight),
                )
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .truncate()
                        .text_color(palette.foreground)
                        .child(SharedString::from(swatch.hex.clone())),
                )
                .child(
                    div()
                        .flex_none()
                        .text_color(palette.muted_foreground)
                        .child(SharedString::from(format!("×{}", swatch.count))),
                )
                .into_any_element()
        });

        v_flex()
            .w(theme::color_panel_width())
            .flex_none()
            .h_full()
            .min_h_0()
            .border_l_1()
            .border_color(palette.border)
            .child(
                h_flex()
                    .h(theme::bar_height())
                    .flex_none()
                    .px_2()
                    .gap_2()
                    .text_body()
                    .bg(palette.muted)
                    .border_b_1()
                    .border_color(palette.border)
                    .child(
                        div()
                            .flex_1()
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(palette.foreground)
                            .child(rust_i18n::t!("editor.colors").to_string()),
                    )
                    .child(
                        div()
                            .text_color(palette.muted_foreground)
                            .child(SharedString::from(format!("{}", self.swatches.len()))),
                    ),
            )
            .child(
                v_flex()
                    .id("editor-colors")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scrollbar()
                    .children(rows),
            )
            .into_any_element()
    }
}
