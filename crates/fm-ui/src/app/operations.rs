//! Запуск файловых операций и диалоги, которые их собирают.
//!
//! Copy/move/delete/rename и массовое переименование идут через
//! [`fm_fs::ops`] и общую очередь [`super::jobs`]; здесь только сбор входа и
//! показ стандартных диалогов.

use std::cell::Cell;
use std::collections::HashSet;
use std::path::{Path, PathBuf};

use fm_core::massrename::RenameSource;
use fm_core::{JobHandle, JobKind, JobLane, JobStatus};
use fm_fs::Boundary;
use fm_fs::ops::{self, ConflictPolicy};
use gpui_kit::component::ActiveTheme as _;
use gpui_kit::component::button::{Button, ButtonVariant, ButtonVariants as _};
use gpui_kit::component::dialog::DialogFooter;
use gpui_kit::component::input::{Input, InputState};
use gpui_kit::component::{Sizable as _, WindowExt as _, v_flex};
use gpui_kit::{
    App, AppContext as _, Context, FocusHandle, Focusable as _, ParentElement as _, Styled as _,
    Window, div,
};

use super::TotalNavigator;
use crate::theme;
use crate::theme::TextToken as _;
use crate::views;
use crate::views::dialogs;

/// Фокусирует контрол один раз — в первом кадре открытого диалога.
///
/// Колбэк построения диалога вызывается на каждый кадр, поэтому «сфокусируй
/// при открытии» — это флаг, который гасится после первой попытки.
pub(super) fn focus_on_open(
    initial: &Cell<bool>,
    handle: &FocusHandle,
    window: &mut Window,
    cx: &mut App,
) {
    if initial.replace(false) {
        handle.focus(window, cx);
    }
}

impl TotalNavigator {
    fn validated_name(&mut self, name: &str, cx: &mut Context<Self>) -> Option<String> {
        let name = name.trim();
        match fm_core::entry::validate_name(name) {
            Ok(()) => Some(name.to_string()),
            Err(error) => {
                let key = match error {
                    fm_core::entry::NameError::Empty => "error.name_empty",
                    fm_core::entry::NameError::TooLong => "error.name_too_long",
                    fm_core::entry::NameError::Reserved => "error.name_reserved",
                    fm_core::entry::NameError::InvalidCharacter => "error.name_invalid",
                };
                self.set_notice(rust_i18n::t!(key).to_string(), true, cx);
                None
            }
        }
    }

    fn rename_entry(
        &mut self,
        path: PathBuf,
        name: String,
        directory: bool,
        cx: &mut Context<Self>,
    ) {
        let Some(name) = self.validated_name(&name, cx) else {
            return;
        };
        let Some(parent) = path.parent() else {
            return;
        };
        let target = parent.join(&name);
        if target == path {
            return;
        }

        let side = self.state.active();
        self.pending_select[side.index()] = Some(name);
        let label = rust_i18n::t!("command.rename").to_string();
        self.start_operation(
            JobKind::Rename,
            label,
            move |sandbox, _| {
                ops::rename(sandbox, &path, &target).map(|_| {
                    if directory {
                        fm_fs::ops::OpOutcome {
                            dirs: 1,
                            ..fm_fs::ops::OpOutcome::default()
                        }
                    } else {
                        fm_fs::ops::OpOutcome {
                            files: 1,
                            ..fm_fs::ops::OpOutcome::default()
                        }
                    }
                })
            },
            cx,
        );
    }

    /// Запускает пакетное переименование по готовому плану.
    ///
    /// Пути назначения уже проверены диалогом на коллизии; операция идёт
    /// построчно в фоне и сообщает о каждой паре в статусной строке.
    pub(crate) fn apply_mass_rename(
        &mut self,
        pairs: Vec<(PathBuf, PathBuf)>,
        cx: &mut Context<Self>,
    ) {
        if pairs.is_empty() {
            return;
        }
        let side = self.state.active();
        if let Some((_, target)) = pairs.first()
            && let Some(name) = target.file_name()
        {
            self.pending_select[side.index()] = Some(name.to_string_lossy().into_owned());
        }
        let label = rust_i18n::t!("command.mass_rename").to_string();
        self.start_operation(
            JobKind::MassRename,
            label,
            move |sandbox, context| ops::rename_many(sandbox, &pairs, context),
            cx,
        );
    }

    fn create_entry(&mut self, name: String, directory: bool, cx: &mut Context<Self>) {
        let Some(name) = self.validated_name(&name, cx) else {
            return;
        };
        let side = self.state.active();
        let Some(parent) = self.state.pane(side).tab().path().map(Path::to_path_buf) else {
            return;
        };
        let target = parent.join(&name);
        self.pending_select[side.index()] = Some(name);

        let label = if directory {
            rust_i18n::t!("command.create_dir").to_string()
        } else {
            rust_i18n::t!("command.create_file").to_string()
        };
        self.start_operation(
            JobKind::Create,
            label,
            move |sandbox, _| {
                if directory {
                    ops::create_dir(sandbox, &target).map(|_| fm_fs::ops::OpOutcome {
                        dirs: 1,
                        ..fm_fs::ops::OpOutcome::default()
                    })
                } else {
                    ops::create_file(sandbox, &target).map(|_| fm_fs::ops::OpOutcome {
                        files: 1,
                        ..fm_fs::ops::OpOutcome::default()
                    })
                }
            },
            cx,
        );
    }

    fn delete_entries(&mut self, paths: Vec<PathBuf>, cx: &mut Context<Self>) {
        let label = rust_i18n::t!("command.delete").to_string();
        // Полоса C (I12): при постановке delete отменить размеры для удаляемых
        // путей/потомков и не конкурировать с удалением за диск.
        self.cancel_dir_sizes_for_delete(&paths);
        self.start_operation(
            JobKind::Delete,
            label,
            move |sandbox, context| ops::delete_with(sandbox, &paths, context),
            cx,
        );
    }

    fn start_transfer(
        &mut self,
        sources: Vec<PathBuf>,
        target: PathBuf,
        move_mode: bool,
        policy: ConflictPolicy,
        cx: &mut Context<Self>,
    ) {
        let label = if move_mode {
            rust_i18n::t!("command.move").to_string()
        } else {
            rust_i18n::t!("command.copy").to_string()
        };
        let kind = if move_mode {
            JobKind::Move
        } else {
            JobKind::Copy
        };
        self.start_operation(
            kind,
            label,
            move |sandbox, context| {
                if move_mode {
                    ops::move_entries_with(sandbox, &sources, &target, policy, context)
                } else {
                    ops::copy_with(sandbox, &sources, &target, policy, context)
                }
            },
            cx,
        );
    }

    /// Перетаскивание файлов на панель: Ctrl — копирование, иначе перенос.
    pub(crate) fn drop_files(
        &mut self,
        target: PathBuf,
        sources: Vec<PathBuf>,
        move_mode: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let sources: Vec<PathBuf> = sources
            .into_iter()
            .filter(|source| {
                // Уже лежит в этой папке: перенос в себя — ошибка, копирование
                // дало бы «имя (2)». Сравнение путей — через fm-fs, а не строки.
                !source
                    .parent()
                    .is_some_and(|parent| ops::same_path(parent, &target))
            })
            .collect();
        if sources.is_empty() {
            return;
        }
        self.request_transfer(sources, target, move_mode, window, cx);
    }

    /// Внешние файлы из Проводника: в песочницу их не пускаем, иначе
    /// операция читала бы источник за границей. В свободном режиме — обычная
    /// вставка с проверкой конфликтов.
    pub(crate) fn drop_external_files(
        &mut self,
        target: PathBuf,
        sources: Vec<PathBuf>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.boundary.as_ref().is_some_and(Boundary::is_sandboxed) {
            self.set_notice(
                rust_i18n::t!("error.external_into_sandbox").to_string(),
                true,
                cx,
            );
            return;
        }
        self.drop_files(target, sources, false, window, cx);
    }

    /// Проверяет конфликты в фоне и открывает диалог, если они есть.
    fn request_transfer(
        &mut self,
        sources: Vec<PathBuf>,
        target: PathBuf,
        move_mode: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(boundary) = self.boundary.clone() else {
            self.set_notice(
                rust_i18n::t!("error.boundary_missing").to_string(),
                true,
                cx,
            );
            return;
        };
        let job = JobHandle::new(
            JobKind::CheckConflicts,
            JobLane::Background,
            rust_i18n::t!("notice.checking_conflicts").to_string(),
        );
        job.set_status(JobStatus::Running);
        self.background_jobs.push(job.clone());
        cx.notify();

        let job_id = job.id();
        let check_sources = sources.clone();
        let check_target = target.clone();
        let task = cx.background_spawn(async move {
            ops::find_conflicts(&boundary, &check_sources, &check_target)
        });

        cx.spawn_in(window, async move |this, cx| {
            let result = task.await;
            this.update_in(cx, |this, window, cx| {
                this.background_jobs.retain(|job| job.id() != job_id);
                job.set_status(if result.is_ok() {
                    JobStatus::Done
                } else {
                    JobStatus::Failed
                });
                match result {
                    Err(error) => {
                        this.set_notice(crate::views::pane_view::error_message(&error), true, cx)
                    }
                    Ok(conflicts) if conflicts.is_empty() => {
                        this.start_transfer(sources, target, move_mode, ConflictPolicy::Rename, cx);
                    }
                    Ok(conflicts) => {
                        this.open_conflict_dialog(
                            conflicts, sources, target, move_mode, window, cx,
                        );
                        cx.notify();
                    }
                }
            })
            .ok();
        })
        .detach();
    }

    fn open_conflict_dialog(
        &mut self,
        conflicts: Vec<PathBuf>,
        sources: Vec<PathBuf>,
        target: PathBuf,
        move_mode: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let count = conflicts.len();
        let names: Vec<String> = conflicts
            .iter()
            .filter_map(|path| {
                path.file_name()
                    .map(|name| name.to_string_lossy().into_owned())
            })
            .collect();
        let title = if count == 1 && !names.is_empty() {
            rust_i18n::t!("dialog.conflict.one", name = names[0].clone()).to_string()
        } else {
            rust_i18n::t!("dialog.conflict.many", count = count).to_string()
        };
        let description = rust_i18n::t!("dialog.conflict.hint").to_string();
        let more = rust_i18n::t!(
            "dialog.conflict.more",
            count = names.len().saturating_sub(5)
        )
        .to_string();
        let cancel_text = rust_i18n::t!("common.cancel").to_string();
        let skip_text = rust_i18n::t!("dialog.conflict.skip").to_string();
        let rename_text = rust_i18n::t!("dialog.conflict.rename").to_string();
        let overwrite_text = rust_i18n::t!("dialog.conflict.overwrite").to_string();
        let weak = self.downgrade(cx);
        let target_label = rust_i18n::t!(
            "dialog.conflict.target",
            path = fm_fs::platform::display_path(&target)
        )
        .to_string();

        window.open_dialog(cx, move |dialog, _, cx| {
            let muted = cx.theme().muted_foreground;
            let button_width = theme::button_width();
            let skip_weak = weak.clone();
            let skip_sources = sources.clone();
            let skip_target = target.clone();
            let rename_weak = weak.clone();
            let rename_sources = sources.clone();
            let rename_target = target.clone();
            let overwrite_weak = weak.clone();
            let overwrite_sources = sources.clone();
            let overwrite_target = target.clone();

            let mut body = v_flex()
                .gap_2()
                .text_body()
                .child(div().text_color(muted).child(target_label.clone()));
            if names.len() > 1 {
                body = body.child(v_flex().gap_1().children(names.iter().take(5).map(|name| {
                    div()
                        .w_full()
                        .truncate()
                        .text_color(muted)
                        .child(name.clone())
                })));
                if names.len() > 5 {
                    body = body.child(div().text_color(muted).child(more.clone()));
                }
            }
            let body = body.child(div().child(description.clone()));

            dialog
                .title(dialogs::title(title.clone()))
                .child(body)
                .footer(
                    DialogFooter::new()
                        .gap_2()
                        .child(
                            Button::new("conflict-cancel")
                                .small()
                                .outline()
                                .w(button_width)
                                .label(cancel_text.clone())
                                .on_click(|_, window, cx| window.close_dialog(cx)),
                        )
                        .child(
                            Button::new("conflict-skip")
                                .small()
                                .w(button_width)
                                .label(skip_text.clone())
                                .on_click(move |_, window, cx| {
                                    skip_weak
                                        .update(cx, |this, cx| {
                                            this.start_transfer(
                                                skip_sources.clone(),
                                                skip_target.clone(),
                                                move_mode,
                                                ConflictPolicy::Skip,
                                                cx,
                                            );
                                        })
                                        .ok();
                                    window.close_dialog(cx);
                                }),
                        )
                        .child(
                            Button::new("conflict-rename")
                                .small()
                                .primary()
                                .w(button_width)
                                .label(rename_text.clone())
                                .on_click(move |_, window, cx| {
                                    rename_weak
                                        .update(cx, |this, cx| {
                                            this.start_transfer(
                                                rename_sources.clone(),
                                                rename_target.clone(),
                                                move_mode,
                                                ConflictPolicy::Rename,
                                                cx,
                                            );
                                        })
                                        .ok();
                                    window.close_dialog(cx);
                                }),
                        )
                        .child(
                            Button::new("conflict-overwrite")
                                .small()
                                .danger()
                                .w(button_width)
                                .label(overwrite_text.clone())
                                .on_click(move |_, window, cx| {
                                    overwrite_weak
                                        .update(cx, |this, cx| {
                                            this.start_transfer(
                                                overwrite_sources.clone(),
                                                overwrite_target.clone(),
                                                move_mode,
                                                ConflictPolicy::Overwrite,
                                                cx,
                                            );
                                        })
                                        .ok();
                                    window.close_dialog(cx);
                                }),
                        ),
                )
        });
    }

    pub(super) fn open_mask_dialog(
        &mut self,
        select: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let input = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder(rust_i18n::t!("dialog.mask.placeholder").to_string())
        });
        let weak = self.downgrade(cx);
        let initial = Cell::new(true);
        let title = if select {
            rust_i18n::t!("dialog.mask.select").to_string()
        } else {
            rust_i18n::t!("dialog.mask.deselect").to_string()
        };
        let confirm = if select {
            rust_i18n::t!("common.select").to_string()
        } else {
            rust_i18n::t!("common.deselect").to_string()
        };

        window.open_dialog(cx, move |dialog, window, cx| {
            focus_on_open(&initial, &input.focus_handle(cx), window, cx);
            let typed = input.clone();
            let weak = weak.clone();
            dialog
                .title(dialogs::title(title.clone()))
                .child(Input::new(&input).small().cleanable(true))
                .footer(dialogs::footer(confirm.clone(), move |_, cx| {
                    let mask = typed.read(cx).value().to_string();
                    weak.update(cx, |this, cx| this.apply_mask(select, mask, cx))
                        .ok();
                }))
        });
    }

    pub(super) fn open_rename(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let side = self.state.active();
        let Some(entry) = self.state.pane(side).tab().current() else {
            return;
        };
        if entry.is_parent() {
            return;
        }
        let path = entry.path().to_path_buf();
        let value = entry.name().to_string();
        let directory = entry.is_dir();

        let input = cx.new(|cx| InputState::new(window, cx).default_value(value));
        let weak = self.downgrade(cx);
        let initial = Cell::new(true);
        let title = rust_i18n::t!("dialog.rename.title").to_string();
        let confirm = rust_i18n::t!("common.rename").to_string();

        window.open_dialog(cx, move |dialog, window, cx| {
            focus_on_open(&initial, &input.focus_handle(cx), window, cx);
            let typed = input.clone();
            let weak = weak.clone();
            let path = path.clone();
            dialog
                .title(dialogs::title(title.clone()))
                .child(Input::new(&input).small().cleanable(true))
                .footer(dialogs::footer(confirm.clone(), move |_, cx| {
                    let name = typed.read(cx).value().to_string();
                    weak.update(cx, |this, cx| {
                        this.rename_entry(path.clone(), name, directory, cx);
                    })
                    .ok();
                }))
        });
    }

    pub(super) fn open_mass_rename(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let side = self.state.active();
        let tab = self.state.pane(side).tab();
        // Правило живёт в одном каталоге и проверяет имена его соседей; в
        // Branch/Search/Basket строки могут быть из разных папок.
        if !tab.source().is_directory() {
            self.set_notice(
                rust_i18n::t!("notice.mass_rename_directory_only").to_string(),
                true,
                cx,
            );
            return;
        }
        // Порядок превью и счётчика — порядок видимого списка. Отмеченные, но
        // скрытые фильтром элементы добавляются следом, чтобы набор совпадал
        // с остальными файловыми операциями.
        let marked = tab.marked();
        let has_marks = tab.has_visible_marks();
        let current = tab.current().map(|entry| entry.path().to_path_buf());
        let selected = |entry: &fm_core::FileEntry| {
            if has_marks {
                marked.contains(entry.path())
            } else {
                current.as_deref() == Some(entry.path())
            }
        };
        let mut seen = HashSet::new();
        let mut sources = Vec::new();
        let mut push = |entry: &fm_core::FileEntry, seen: &mut HashSet<PathBuf>| {
            seen.insert(entry.path().to_path_buf());
            sources.push(RenameSource {
                path: entry.path().to_path_buf(),
                name: entry.name().to_string(),
                directory: entry.is_dir(),
            });
        };
        for entry in tab.rows() {
            if !entry.is_parent() && selected(entry) {
                push(entry, &mut seen);
            }
        }
        if has_marks {
            for entry in tab.entries() {
                if !entry.is_parent()
                    && marked.contains(entry.path())
                    && !seen.contains(entry.path())
                {
                    push(entry, &mut seen);
                }
            }
        }
        if sources.is_empty() {
            return;
        }

        // Занятость имён проверяется по уже прочитанному списку: диалог не
        // должен ходить на диск в потоке отрисовки.
        let existing: HashSet<String> = tab
            .entries()
            .iter()
            .filter(|entry| !entry.is_parent())
            .map(|entry| entry.name().to_lowercase())
            .collect();

        let app = self.downgrade(cx);
        let dialog = cx.new(|cx| {
            views::mass_rename::MassRenameDialog::new(sources, existing, app, window, cx)
        });
        let title = rust_i18n::t!("dialog.mass_rename.title").to_string();
        let initial = Cell::new(true);

        window.open_dialog(cx, move |shell, window, cx| {
            focus_on_open(
                &initial,
                &dialog.read(cx).prefix_input().focus_handle(cx),
                window,
                cx,
            );
            let submit = dialog.clone();
            shell
                .w(theme::mass_rename_width().to_pixels(window.rem_size()))
                .title(dialogs::title(title.clone()))
                .on_ok(move |_, window, cx| submit.update(cx, |this, cx| this.submit(window, cx)))
                .child(dialog.clone())
        });
    }

    pub(super) fn open_create(
        &mut self,
        directory: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let (title, placeholder, confirm) = if directory {
            (
                rust_i18n::t!("dialog.create_dir.title").to_string(),
                rust_i18n::t!("dialog.create_dir.placeholder").to_string(),
                rust_i18n::t!("common.create").to_string(),
            )
        } else {
            (
                rust_i18n::t!("dialog.create_file.title").to_string(),
                rust_i18n::t!("dialog.create_file.placeholder").to_string(),
                rust_i18n::t!("common.create").to_string(),
            )
        };

        let input = cx.new(|cx| InputState::new(window, cx).placeholder(placeholder));
        let weak = self.downgrade(cx);
        let initial = Cell::new(true);

        window.open_dialog(cx, move |dialog, window, cx| {
            focus_on_open(&initial, &input.focus_handle(cx), window, cx);
            let typed = input.clone();
            let weak = weak.clone();
            dialog
                .title(dialogs::title(title.clone()))
                .child(Input::new(&input).small().cleanable(true))
                .footer(dialogs::footer(confirm.clone(), move |_, cx| {
                    let name = typed.read(cx).value().to_string();
                    weak.update(cx, |this, cx| this.create_entry(name, directory, cx))
                        .ok();
                }))
        });
    }

    pub(super) fn open_delete(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let side = self.state.active();
        let targets = self.state.pane(side).tab().targets();
        if targets.is_empty() {
            return;
        }

        let title = if targets.len() == 1 {
            let name = targets[0]
                .file_name()
                .map(|name| name.to_string_lossy().into_owned())
                .unwrap_or_default();
            rust_i18n::t!("dialog.delete.one", name = name).to_string()
        } else {
            rust_i18n::t!("dialog.delete.many", count = targets.len()).to_string()
        };
        let description = rust_i18n::t!("dialog.delete.description").to_string();
        let ok_text = rust_i18n::t!("common.delete").to_string();
        let cancel_text = rust_i18n::t!("common.cancel").to_string();
        let weak = self.downgrade(cx);

        window.open_alert_dialog(cx, move |alert, _, _| {
            let weak = weak.clone();
            let paths = targets.clone();
            alert
                .title(dialogs::title(title.clone()))
                .description(description.clone())
                .confirm()
                .ok_text(ok_text.clone())
                .ok_variant(ButtonVariant::Danger)
                .cancel_text(cancel_text.clone())
                .on_ok(move |_, _, cx| {
                    weak.update(cx, |this, cx| this.delete_entries(paths.clone(), cx))
                        .ok();
                    true
                })
        });
    }

    pub(super) fn open_transfer(
        &mut self,
        move_mode: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let side = self.state.active();
        let sources = self.state.pane(side).tab().targets();
        if sources.is_empty() {
            return;
        }
        let Some(target) = self.state.target_dir() else {
            return;
        };
        let target_dir = fm_fs::platform::display_path(target);
        let (title, confirm) = if move_mode {
            (
                rust_i18n::t!("dialog.move.title").to_string(),
                rust_i18n::t!("common.move").to_string(),
            )
        } else {
            (
                rust_i18n::t!("dialog.copy.title").to_string(),
                rust_i18n::t!("common.copy").to_string(),
            )
        };
        let label = rust_i18n::t!("dialog.target.label").to_string();

        let input = cx.new(|cx| InputState::new(window, cx).default_value(target_dir));
        let weak = self.downgrade(cx);
        let initial = Cell::new(true);

        window.open_dialog(cx, move |dialog, window, cx| {
            focus_on_open(&initial, &input.focus_handle(cx), window, cx);
            let typed = input.clone();
            let weak = weak.clone();
            let sources = sources.clone();
            dialog
                .title(dialogs::title(title.clone()))
                .child(
                    v_flex()
                        .gap_2()
                        .child(
                            div()
                                .text_color(cx.theme().muted_foreground)
                                .child(label.clone()),
                        )
                        .child(Input::new(&input).small().cleanable(true)),
                )
                .footer(dialogs::footer(confirm.clone(), move |window, cx| {
                    let target = PathBuf::from(typed.read(cx).value().trim());
                    weak.update(cx, |this, cx| {
                        this.request_transfer(sources.clone(), target, move_mode, window, cx);
                    })
                    .ok();
                }))
        });
    }
}
