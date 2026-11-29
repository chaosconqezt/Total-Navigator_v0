//! Автопроверка JSON в редакторе.

use std::time::Duration;

use fm_core::json::{self, JsonError};
use gpui_kit::{AppContext as _, Context, Window};

use super::EditorWindow;

/// Состояние автопроверки JSON.
#[derive(Clone, Debug)]
pub(super) enum JsonStatus {
    NotJson,
    Checking,
    Valid,
    Invalid(JsonError),
}

impl EditorWindow {
    pub(super) fn is_json_file(&self) -> bool {
        self.path
            .extension()
            .is_some_and(|extension| extension.eq_ignore_ascii_case("json"))
    }

    pub(super) fn schedule_json_check(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.is_json_file() {
            if !matches!(self.json, JsonStatus::NotJson) {
                self.json = JsonStatus::NotJson;
                self.apply_gutter(cx);
            }
            return;
        }

        self.json_generation = self.json_generation.wrapping_add(1);
        let generation = self.json_generation;
        if !matches!(self.json, JsonStatus::Checking) {
            self.json = JsonStatus::Checking;
            self.apply_gutter(cx);
            cx.notify();
        }

        cx.spawn_in(window, async move |this, cx| {
            cx.background_executor()
                .timer(Duration::from_millis(250))
                .await;
            this.update_in(cx, |this, window, cx| {
                if this.json_generation != generation {
                    return;
                }
                this.start_json_check(window, cx);
            })
            .ok();
        })
        .detach();
    }

    pub(super) fn start_json_check(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.is_json_file() {
            self.json = JsonStatus::NotJson;
            self.apply_gutter(cx);
            return;
        }

        self.json_generation = self.json_generation.wrapping_add(1);
        let generation = self.json_generation;
        self.json = JsonStatus::Checking;
        self.apply_gutter(cx);
        cx.notify();

        let text = self.editor.read(cx).value();
        let task = cx.background_spawn(async move { json::validate(&text) });

        cx.spawn_in(window, async move |this, cx| {
            let result = task.await;
            this.update_in(cx, |this, _window, cx| {
                if this.json_generation != generation {
                    return;
                }
                this.json = match result {
                    Ok(()) => JsonStatus::Valid,
                    Err(error) => JsonStatus::Invalid(error),
                };
                this.apply_gutter(cx);
                cx.notify();
            })
            .ok();
        })
        .detach();
    }
}
