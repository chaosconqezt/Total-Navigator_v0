//! Свойства файла и правка атрибутов: модалка поверх общей очереди.

use std::path::PathBuf;
use std::rc::Rc;

use fm_core::attributes::AttributePatch;
use fm_core::{JobHandle, JobKind, JobLane, JobStatus};
use gpui_kit::component::WindowExt as _;
use gpui_kit::{AppContext as _, Context, ParentElement as _, Window};

use super::TotalNavigator;
use crate::views;
use crate::views::dialogs;

impl TotalNavigator {
    pub(super) fn open_properties(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let side = self.state.active();
        let Some(entry) = self.state.pane(side).tab().current() else {
            return;
        };
        if entry.is_parent() {
            return;
        }
        let path = entry.path().to_path_buf();
        self.open_properties_for(path, false, window, cx);
    }

    /// Пункт «Изменить атрибуты»: отметки, иначе строка под курсором.
    ///
    /// Один элемент открывается тем же диалогом свойств; пачка — сводкой
    /// атрибутов, без таблицы метаданных.
    pub(super) fn open_change_attributes(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !cfg!(target_os = "windows") {
            self.set_notice(
                rust_i18n::t!("notice.attributes_windows_only").to_string(),
                true,
                cx,
            );
            return;
        }

        let side = self.state.active();
        let targets = self.state.pane(side).tab().targets();
        let Some(first) = targets.first().cloned() else {
            return;
        };
        if targets.len() == 1 {
            self.open_properties_for(first, true, window, cx);
            return;
        }

        let Some(boundary) = self.boundary.clone() else {
            self.set_notice(
                rust_i18n::t!("error.boundary_missing").to_string(),
                true,
                cx,
            );
            return;
        };
        let app = self.downgrade(cx);
        let task_paths = targets.clone();
        let task = cx
            .background_spawn(async move { fm_fs::read_attribute_summary(&boundary, &task_paths) });

        cx.spawn_in(window, async move |this, cx| {
            let result = task.await;
            this.update_in(cx, |this, window, cx| match result {
                Ok(summary) => {
                    let view = cx.new(|cx| {
                        views::properties::PropertiesView::batch(summary, targets, app, window, cx)
                    });
                    this.show_properties(
                        view,
                        rust_i18n::t!("dialog.change_attributes.title").to_string(),
                        window,
                        cx,
                    );
                }
                Err(error) => {
                    this.set_notice(crate::views::pane_view::error_message(&error), true, cx)
                }
            })
            .ok();
        })
        .detach();
    }

    fn open_properties_for(
        &mut self,
        path: PathBuf,
        edit_attributes: bool,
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
        let app = self.downgrade(cx);

        // Свойства показываем сразу: обход дерева каталога может идти минутами
        // и должен обновлять уже открытую модалку, а не задерживать её.
        let task_path = path.clone();
        let task =
            cx.background_spawn(async move { fm_fs::read_properties(&boundary, &task_path) });

        cx.spawn_in(window, async move |this, cx| {
            let result = task.await;
            this.update_in(cx, |this, window, cx| match result {
                Ok(properties) => {
                    let directory = properties.is_dir();
                    let view = cx.new(|cx| {
                        views::properties::PropertiesView::single(properties, app, window, cx)
                    });
                    let title = if edit_attributes {
                        rust_i18n::t!("dialog.change_attributes.title").to_string()
                    } else {
                        rust_i18n::t!("dialog.properties.title").to_string()
                    };
                    this.show_properties(view.clone(), title, window, cx);
                    if directory {
                        this.spawn_properties_size(view, path, cx);
                    }
                }
                Err(error) => {
                    this.set_notice(crate::views::pane_view::error_message(&error), true, cx)
                }
            })
            .ok();
        })
        .detach();
    }

    /// Запускает запись атрибутов и дат через общую очередь операций.
    pub(crate) fn apply_attributes(
        &mut self,
        targets: Vec<PathBuf>,
        patch: AttributePatch,
        cx: &mut Context<Self>,
    ) {
        if targets.is_empty() || patch.is_empty() {
            return;
        }
        let label = rust_i18n::t!("command.change_attributes").to_string();
        self.start_operation(
            JobKind::ChangeAttributes,
            label,
            move |sandbox, context| {
                fm_fs::attributes::apply_attributes(sandbox, &targets, &patch, context)
            },
            cx,
        );
    }

    /// Досчитывает размер каталога для уже открытой модалки свойств.
    fn spawn_properties_size(
        &mut self,
        view: gpui_kit::Entity<views::properties::PropertiesView>,
        path: PathBuf,
        cx: &mut Context<Self>,
    ) {
        let job = JobHandle::new(
            JobKind::Measure,
            JobLane::Background,
            rust_i18n::t!("dialog.properties.title").to_string(),
        );
        job.set_status(JobStatus::Running);
        let job_id = job.id();
        self.background_jobs.push(job.clone());
        cx.notify();

        let task_path = path.clone();
        let task = cx.background_spawn(async move { fm_fs::directory_size(&task_path) });

        cx.spawn(async move |this, cx| {
            let result = task.await;
            this.update(cx, |this, cx| {
                job.set_status(if result.is_ok() {
                    JobStatus::Done
                } else {
                    JobStatus::Failed
                });
                this.background_jobs.retain(|job| job.id() != job_id);
                let size = result.ok();
                if let Some(size) = size {
                    Rc::make_mut(&mut this.dir_sizes).insert(path.clone(), size);
                }
                view.update(cx, |view, cx| view.set_content_size(size, cx));
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    fn show_properties(
        &mut self,
        view: gpui_kit::Entity<views::properties::PropertiesView>,
        title: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        window.open_dialog(cx, move |dialog, _, _| {
            dialog
                .title(dialogs::title(title.clone()))
                .child(view.clone())
        });
    }
}
