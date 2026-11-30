//! Полоса A (I7): guard закрытия главного окна при активной операции.
//!
//! Пока операция активна или стоит в очереди, закрытие главного окна
//! требует явного решения: штатный `Dialog`, `Esc` = «Остаться»,
//! «Отменить и закрыть» очищает очередь и отменяет активную задачу.
//! Окна F3/F4 независимы и это правило не отменяют.
//!
//! Закрытие перехватывается одной точкой — `on_window_should_close`;
//! `Command::Quit`, который зовёт `window.remove_window()`, идёт через тот же
//! [`TotalNavigator::allow_close`], потому что `remove_window` сам по себе
//! хук не дёргает.

use std::cell::Cell;

use gpui_kit::component::Sizable as _;
use gpui_kit::component::WindowExt as _;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::dialog::DialogFooter;
use gpui_kit::{Context, ParentElement as _, Styled as _, Window, div};

use super::TotalNavigator;
use crate::theme;
use crate::theme::TextToken as _;
use crate::views::dialogs;

impl TotalNavigator {
    /// Можно ли закрывать окно прямо сейчас.
    ///
    /// Нет активной задачи и пуста очередь — закрываемся без диалога.
    /// Иначе показываем подтверждение и возвращаем `false` (для
    /// `on_window_should_close`) / ничего не закрываем (для `Command::Quit`).
    pub(super) fn allow_close(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        if self.active_job.is_none() && self.pending_jobs.is_empty() {
            return true;
        }
        // Повторный клик по крестику не открывает второй диалог поверх первого.
        if window.has_active_dialog(cx) {
            return false;
        }
        self.open_close_confirm(window, cx);
        false
    }

    /// Диалог закрытия при активной операции или очереди.
    fn open_close_confirm(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let queued = self.pending_jobs.len();
        let active = self.active_job.is_some();

        // «Операция выполняется» / «В очереди N задач» — точные строки задачи.
        let mut message = String::new();
        if active {
            message.push_str(&rust_i18n::t!("dialog.close_busy.operation_running"));
        }
        if queued > 0 {
            if !message.is_empty() {
                message.push(' ');
            }
            message.push_str(&rust_i18n::t!("dialog.close_busy.queued", count = queued));
        }

        let title = rust_i18n::t!("dialog.close_busy.title").to_string();
        let cancel_label = rust_i18n::t!("dialog.close_busy.cancel_and_close").to_string();
        let stay_label = rust_i18n::t!("dialog.close_busy.stay").to_string();
        let button_width = theme::button_width();

        let weak = self.downgrade(cx);
        // Кнопки строятся на каждый кадр; фокус «Остаться» — один раз,
        // при открытии (`docs`: one-time guard).
        let initial = Cell::new(true);
        let stay_focus = cx.focus_handle();

        window.open_dialog(cx, move |dialog, window, cx| {
            let cancel_weak = weak.clone();
            let stay_track = stay_focus.clone();

            if initial.replace(false) {
                window.focus(&stay_focus, cx);
            }

            dialog
                .title(dialogs::title(title.clone()))
                .child(div().text_body().child(message.clone()))
                .keyboard(true)
                .overlay_closable(false)
                .close_button(false)
                .footer(
                    DialogFooter::new()
                        .gap_2()
                        // «Остаться» — безопасный вариант и фокус по умолчанию;
                        // `Esc` = «Остаться».
                        .child(
                            Button::new("close-busy-stay")
                                .small()
                                .outline()
                                .w(button_width)
                                .track_focus(&stay_track)
                                .label(stay_label.clone())
                                .on_click(|_, window, cx| window.close_dialog(cx)),
                        )
                        .child(
                            Button::new("close-busy-cancel-and-close")
                                .small()
                                .danger()
                                .w(button_width)
                                .label(cancel_label.clone())
                                .on_click(move |_, window, cx| {
                                    let _ = cancel_weak.update(cx, |this, cx| {
                                        this.cancel_and_close(window, cx);
                                    });
                                }),
                        ),
                )
        });
    }

    /// «Отменить и закрыть»: очистить очередь, отменить активную задачу,
    /// закрыть диалог и окно.
    ///
    /// Отмена останавливает остаток, но не откатывает уже завершённое;
    /// уже отменённый результат не применяется. Закрываем окно сразу:
    /// дождаться фактического завершения отменённой задачи нельзя без
    /// проброса `&mut Window` в `finish_operation`; фоновый результат на
    /// закрытом окне молча отбрасывается, процесс не виснет.
    pub(super) fn cancel_and_close(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        window.close_dialog(cx);
        // Не запускать новые задачи из очереди.
        self.pending_jobs.clear();
        // Остановить активную; уже выполненное не откатывается.
        if let Some(job) = &self.active_job {
            job.cancel();
        }
        window.remove_window();
    }
}
