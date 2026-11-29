//! Диалоги редактора: конфликт на диске, потеря изменений, переход к строке.

use gpui_kit::component::button::ButtonVariant;
use gpui_kit::component::input::{Input, InputState, Position};
use gpui_kit::component::{Sizable as _, WindowExt as _};
use gpui_kit::{AppContext as _, Context, Focusable as _, ParentElement as _, Window};

use super::EditorWindow;
use crate::views::dialogs;

impl EditorWindow {
    pub(super) fn request_close(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.dirty {
            self.confirm_discard(window, cx);
        } else {
            window.remove_window();
        }
    }

    pub(super) fn allow_close(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        if self.dirty {
            self.confirm_discard(window, cx);
            false
        } else {
            true
        }
    }

    pub(super) fn confirm_discard(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        window.open_alert_dialog(cx, |alert, _, _| {
            alert
                .title(dialogs::title(
                    rust_i18n::t!("editor.discard.title").to_string(),
                ))
                .description(rust_i18n::t!("editor.discard.description").to_string())
                .confirm()
                .ok_text(rust_i18n::t!("editor.discard.ok").to_string())
                .ok_variant(ButtonVariant::Danger)
                .cancel_text(rust_i18n::t!("common.cancel").to_string())
                .on_ok(|_, window, _| {
                    window.remove_window();
                    true
                })
        });
    }

    pub(super) fn confirm_overwrite(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let weak = cx.entity().downgrade();
        window.open_alert_dialog(cx, move |alert, _, _| {
            let weak = weak.clone();
            alert
                .title(dialogs::title(
                    rust_i18n::t!("editor.changed_on_disk.title").to_string(),
                ))
                .description(rust_i18n::t!("editor.changed_on_disk.description").to_string())
                .confirm()
                .ok_text(rust_i18n::t!("editor.changed_on_disk.overwrite").to_string())
                .ok_variant(ButtonVariant::Danger)
                .cancel_text(rust_i18n::t!("common.cancel").to_string())
                .on_ok(move |_, window, cx| {
                    weak.update(cx, |this, cx| this.save_editor_inner(true, window, cx))
                        .ok();
                    true
                })
        });
    }

    pub(super) fn open_go_to_line(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let state = self.editor.clone();
        let input = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder(rust_i18n::t!("editor.go_to_line.placeholder").to_string())
        });
        let initial = std::cell::Cell::new(true);
        let title = rust_i18n::t!("editor.go_to_line.title").to_string();
        let confirm = rust_i18n::t!("editor.go_to_line.ok").to_string();

        window.open_dialog(cx, move |dialog, window, cx| {
            if initial.replace(false) {
                input.focus_handle(cx).focus(window, cx);
            }
            let input = input.clone();
            let state = state.clone();
            dialog
                .title(dialogs::title(title.clone()))
                .child(Input::new(&input).small().cleanable(true))
                .footer(dialogs::footer(confirm.clone(), move |window, cx| {
                    let value = input.read(cx).value().to_string();
                    let Ok(line) = value.trim().parse::<usize>() else {
                        return;
                    };
                    let handle = state.read(cx).focus_handle(cx);
                    let lines = state.read(cx).value().lines().count().max(1);
                    let line = (line.max(1) - 1).min(lines - 1) as u32;
                    state.update(cx, |state, cx| {
                        state.set_cursor_position(Position::new(line, 0), window, cx);
                    });
                    handle.focus(window, cx);
                }))
        });
    }
}
