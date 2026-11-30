//! Диалоги редактора: конфликт на диске, потеря изменений, переход к строке.

use std::cell::Cell;
use std::rc::Rc;

use gpui_kit::component::button::{Button, ButtonVariant, ButtonVariants as _};
use gpui_kit::component::dialog::DialogFooter;
use gpui_kit::component::input::{Input, InputState, Position};
use gpui_kit::component::{Sizable as _, WindowExt as _};
use gpui_kit::{
    AppContext as _, Context, Focusable as _, ParentElement as _, Styled as _, Window, div,
};

use super::EditorWindow;
use crate::theme;
use crate::theme::TextToken as _;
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

    /// Закрытие с несохранёнными правками: сохранить, потерять или отмена.
    ///
    /// Повторный клик по крестику не открывает второй диалог поверх первого.
    pub(super) fn confirm_discard(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if window.has_active_dialog(cx) {
            return;
        }
        let weak = cx.entity().downgrade();
        window.open_dialog(cx, move |dialog, _, _| {
            let save = weak.clone();
            dialog
                .title(dialogs::title(
                    rust_i18n::t!("editor.discard.title").to_string(),
                ))
                .child(
                    div()
                        .text_body()
                        .child(rust_i18n::t!("editor.discard.description").to_string()),
                )
                .footer(
                    DialogFooter::new()
                        .gap_2()
                        .child(
                            Button::new("editor-discard-cancel")
                                .small()
                                .outline()
                                .w(theme::button_width())
                                .label(rust_i18n::t!("common.cancel").to_string())
                                .on_click(|_, window, cx| window.close_dialog(cx)),
                        )
                        .child(
                            Button::new("editor-discard-confirm")
                                .small()
                                .outline()
                                .w(theme::button_width())
                                .label(rust_i18n::t!("editor.discard.ok").to_string())
                                .on_click(|_, window, cx| {
                                    window.close_dialog(cx);
                                    window.remove_window();
                                }),
                        )
                        .child(
                            Button::new("editor-discard-save")
                                .small()
                                .primary()
                                .w(theme::button_width())
                                .label(rust_i18n::t!("editor.discard.save").to_string())
                                .on_click(move |_, window, cx| {
                                    window.close_dialog(cx);
                                    save.update(cx, |this, cx| this.save_and_close(window, cx))
                                        .ok();
                                }),
                        ),
                )
        });
    }

    /// Перезагрузка с диска при несохранённых правках спрашивает согласие.
    ///
    /// Enter не должен молча терять правки: диалог собран как обычный
    /// `Dialog` с явными кнопками, а фокус по умолчанию стоит на отмене.
    pub(super) fn confirm_reload(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let weak = cx.entity().downgrade();
        let cancel_focus = cx.focus_handle();
        let initial = Cell::new(true);
        window.open_dialog(cx, move |dialog, window, cx| {
            if initial.replace(false) {
                cancel_focus.focus(window, cx);
            }
            let reload = weak.clone();
            dialog
                .title(dialogs::title(
                    rust_i18n::t!("editor.reload_dirty.title").to_string(),
                ))
                .child(
                    div()
                        .text_body()
                        .child(rust_i18n::t!("editor.reload_dirty.description").to_string()),
                )
                .footer(
                    DialogFooter::new()
                        .gap_2()
                        .child(
                            Button::new("editor-reload-cancel")
                                .small()
                                .outline()
                                .w(theme::button_width())
                                .track_focus(&cancel_focus)
                                .label(rust_i18n::t!("common.cancel").to_string())
                                .on_click(|_, window, cx| window.close_dialog(cx)),
                        )
                        .child(
                            Button::new("editor-reload-confirm")
                                .small()
                                .danger()
                                .w(theme::button_width())
                                .label(rust_i18n::t!("editor.reload_dirty.ok").to_string())
                                .on_click(move |_, window, cx| {
                                    window.close_dialog(cx);
                                    reload.update(cx, |this, cx| this.load(window, cx)).ok();
                                }),
                        ),
                )
        });
    }

    pub(super) fn confirm_overwrite(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let weak = cx.entity().downgrade();
        // Диалог может закрыться кнопкой, Esc или кликом мимо. Только
        // подтверждение перезаписи должно сохранить «закрыть после записи».
        let confirmed = Rc::new(Cell::new(false));
        window.open_alert_dialog(cx, move |alert, _, _| {
            let weak = weak.clone();
            let cancel_weak = weak.clone();
            let ok_confirmed = confirmed.clone();
            let close_confirmed = confirmed.clone();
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
                    ok_confirmed.set(true);
                    weak.update(cx, |this, cx| this.save_editor_inner(true, window, cx))
                        .ok();
                    true
                })
                .on_close(move |_, _, cx| {
                    if !close_confirmed.get() {
                        cancel_weak
                            .update(cx, |this, _| this.close_after_save = false)
                            .ok();
                    }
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
