//! Автопроверка структурированных файлов: JSON и TOML.

use std::ops::Range;
use std::path::Path;
use std::time::Duration;

use fm_core::json;
use fm_core::toml_check;
use gpui_kit::{AppContext as _, Context, Window};

use super::EditorWindow;

/// Формат, который проверяется в фоне.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum CheckKind {
    Json,
    Toml,
}

impl CheckKind {
    /// Короткая подпись для шапки и статуса.
    pub(super) fn label(self) -> &'static str {
        match self {
            Self::Json => "JSON",
            Self::Toml => "TOML",
        }
    }

    fn for_path(path: &Path) -> Option<Self> {
        let extension = path.extension()?.to_str()?;
        if extension.eq_ignore_ascii_case("json") {
            Some(Self::Json)
        } else if extension.eq_ignore_ascii_case("toml") {
            Some(Self::Toml)
        } else {
            None
        }
    }
}

/// Ошибка проверки с координатами для шапки и gutter.
#[derive(Clone, Debug)]
pub(super) struct CheckError {
    pub(super) message: String,
    pub(super) line: usize,
    pub(super) column: usize,
    pub(super) range: Range<usize>,
}

impl From<json::JsonError> for CheckError {
    fn from(error: json::JsonError) -> Self {
        Self {
            message: error.message,
            line: error.line,
            column: error.column,
            range: error.range,
        }
    }
}

impl From<toml_check::TomlError> for CheckError {
    fn from(error: toml_check::TomlError) -> Self {
        Self {
            message: error.message,
            line: error.line,
            column: error.column,
            range: error.range,
        }
    }
}

/// Выше этого размера JSON/TOML не разбирается: полное дерево на 8 МиБ
/// занимает секунды процессора на каждую правку.
const CHECK_LIMIT: usize = 2 * 1024 * 1024;

/// Состояние автопроверки текущего файла.
#[derive(Clone, Debug)]
pub(super) enum CheckStatus {
    Unsupported,
    Checking(CheckKind),
    Valid(CheckKind),
    TooLarge(CheckKind),
    Invalid { kind: CheckKind, error: CheckError },
}

impl EditorWindow {
    pub(super) fn check_kind(&self) -> Option<CheckKind> {
        CheckKind::for_path(&self.path)
    }

    pub(super) fn schedule_check(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(kind) = self.check_kind() else {
            if !matches!(self.check, CheckStatus::Unsupported) {
                self.check = CheckStatus::Unsupported;
                self.apply_gutter(cx);
            }
            return;
        };

        self.check_generation = self.check_generation.wrapping_add(1);
        let generation = self.check_generation;
        if !matches!(self.check, CheckStatus::Checking(current) if current == kind) {
            self.check = CheckStatus::Checking(kind);
            self.apply_gutter(cx);
            cx.notify();
        }

        cx.spawn_in(window, async move |this, cx| {
            cx.background_executor()
                .timer(Duration::from_millis(250))
                .await;
            this.update_in(cx, |this, window, cx| {
                if this.check_generation != generation {
                    return;
                }
                this.start_check(window, cx);
            })
            .ok();
        })
        .detach();
    }

    pub(super) fn start_check(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(kind) = self.check_kind() else {
            self.check = CheckStatus::Unsupported;
            self.apply_gutter(cx);
            return;
        };

        self.check_generation = self.check_generation.wrapping_add(1);
        let generation = self.check_generation;
        let text = self.editor.read(cx).value();
        if text.len() > CHECK_LIMIT {
            self.check = CheckStatus::TooLarge(kind);
            self.apply_gutter(cx);
            cx.notify();
            return;
        }
        self.check = CheckStatus::Checking(kind);
        self.apply_gutter(cx);
        cx.notify();

        let task = cx.background_spawn(async move {
            match kind {
                CheckKind::Json => json::validate(&text).map_err(CheckError::from),
                CheckKind::Toml => toml_check::validate(&text).map_err(CheckError::from),
            }
        });

        cx.spawn_in(window, async move |this, cx| {
            let result = task.await;
            this.update_in(cx, |this, _window, cx| {
                if this.check_generation != generation {
                    return;
                }
                this.check = match result {
                    Ok(()) => CheckStatus::Valid(kind),
                    Err(error) => CheckStatus::Invalid { kind, error },
                };
                this.apply_gutter(cx);
                cx.notify();
            })
            .ok();
        })
        .detach();
    }
}
