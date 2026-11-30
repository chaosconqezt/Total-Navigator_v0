//! Очередь файловых операций: одна активная задача и FIFO за ней.
//!
//! Каждая операция получает [`fm_core::JobHandle`] ещё при постановке в
//! очередь, активная задача одна, статусная строка читает снимок.

use std::time::Duration;

use fm_core::state::PaneSide;
use fm_core::{JobHandle, JobKind, JobLane, JobStatus};
use fm_fs::FsError;
use fm_fs::ops::OpContext;
use gpui_kit::{AppContext as _, Context};

use super::{Notice, PendingJob, TotalNavigator};
use crate::views::pane_view::error_message;

impl TotalNavigator {
    pub(crate) fn busy_snapshot(&self) -> Option<fm_core::JobSnapshot> {
        if let Some(job) = &self.active_job {
            return Some(job.snapshot());
        }
        if self.notice.is_some() {
            return None;
        }
        self.background_jobs.first().map(JobHandle::snapshot)
    }

    pub(crate) fn busy_cancellable(&self) -> bool {
        self.active_job.as_ref().is_some_and(|job| {
            !matches!(
                job.kind(),
                JobKind::CheckConflicts | JobKind::Rename | JobKind::Create
            )
        })
    }

    /// Сколько операций ждёт своей очереди после активной.
    pub(crate) fn queued_count(&self) -> usize {
        self.pending_jobs.len()
    }

    pub(crate) fn notice(&self) -> Option<(&str, bool)> {
        self.notice
            .as_ref()
            .map(|notice| (notice.text.as_str(), notice.error))
    }

    pub(crate) fn cancel_operation(&mut self) {
        if let Some(job) = &self.active_job {
            job.cancel();
        }
    }

    pub(super) fn set_notice(&mut self, text: String, error: bool, cx: &mut Context<Self>) {
        self.notice = Some(Notice { text, error });
        cx.notify();
    }

    pub(super) fn start_operation<F>(
        &mut self,
        kind: JobKind,
        label: String,
        operation: F,
        cx: &mut Context<Self>,
    ) where
        F: for<'a> FnOnce(
                &fm_fs::Boundary,
                &mut OpContext<'a>,
            ) -> Result<fm_fs::ops::OpOutcome, FsError>
            + Send
            + 'static,
    {
        let operation: PendingJob = PendingJob {
            job: {
                let job = JobHandle::new(kind, JobLane::Interactive, label);
                job.set_status(JobStatus::Queued);
                job
            },
            operation: Box::new(operation),
        };
        if self.active_job.is_some() {
            self.pending_jobs.push_back(operation);
            cx.notify();
            return;
        }
        self.run_operation(operation, cx);
    }

    fn run_operation(&mut self, pending: PendingJob, cx: &mut Context<Self>) {
        let Some(boundary) = self.boundary.clone() else {
            pending.job.set_status(JobStatus::Failed);
            self.set_notice(
                rust_i18n::t!("error.boundary_missing").to_string(),
                true,
                cx,
            );
            self.start_next_job(cx);
            return;
        };
        let job = pending.job;
        job.set_status(JobStatus::Running);
        self.active_job = Some(job.clone());
        cx.notify();

        let cancel = job.cancel_token();
        let progress_job = job.clone();
        let poll_job = job.clone();
        let operation = pending.operation;
        let task = cx.background_spawn(async move {
            let mut report = move |progress: fm_core::JobProgress| progress_job.report(progress);
            let mut context = OpContext::new(&cancel, &mut report);
            operation(&boundary, &mut context)
        });

        cx.spawn(async move |this, cx| {
            let result = task.await;
            this.update(cx, |this, cx| this.finish_operation(result, cx))
                .ok();
        })
        .detach();

        // Прогресс пишется в общий `JobHandle` из фонового потока; кадр
        // обновляем опросом, но только когда снимок прогресса изменился.
        cx.spawn(async move |this, cx| {
            let mut last: Option<fm_core::JobProgress> = None;
            loop {
                cx.background_executor()
                    .timer(Duration::from_millis(100))
                    .await;
                let active = this.update(cx, |this, cx| {
                    let Some(job) = this
                        .active_job
                        .as_ref()
                        .filter(|job| job.id() == poll_job.id())
                    else {
                        return false;
                    };
                    let progress = job.progress();
                    if last.as_ref() != Some(&progress) {
                        last = Some(progress);
                        cx.notify();
                    }
                    true
                });
                if !matches!(active, Ok(true)) {
                    break;
                }
            }
        })
        .detach();
    }

    fn start_next_job(&mut self, cx: &mut Context<Self>) {
        if self.active_job.is_some() {
            return;
        }
        if let Some(pending) = self.pending_jobs.pop_front() {
            self.run_operation(pending, cx);
        }
    }

    fn finish_operation(
        &mut self,
        result: Result<fm_fs::ops::OpOutcome, FsError>,
        cx: &mut Context<Self>,
    ) {
        let job = self.active_job.take();
        if let Some(job) = &job {
            job.set_status(match &result {
                Ok(_) => JobStatus::Done,
                Err(FsError::Canceled) => JobStatus::Cancelled,
                Err(_) => JobStatus::Failed,
            });
        }
        match result {
            Ok(outcome) => {
                let action = job
                    .as_ref()
                    .map(|job| job.snapshot().label)
                    .unwrap_or_default();
                let text = if outcome.kept_sources > 0 {
                    rust_i18n::t!(
                        "notice.done_source_kept",
                        action = action,
                        count = outcome.items(),
                        skipped = outcome.skipped
                    )
                    .to_string()
                } else if outcome.skipped > 0 {
                    rust_i18n::t!(
                        "notice.done_skipped",
                        action = action,
                        count = outcome.items(),
                        skipped = outcome.skipped
                    )
                    .to_string()
                } else {
                    rust_i18n::t!("notice.done", action = action, count = outcome.items())
                        .to_string()
                };
                self.notice = Some(Notice { text, error: false });
                // Свои же записи не должны вызвать ещё одно перечитывание:
                // результат операции уже перечитывает обе панели ниже.
                if let Some(watcher) = self.watcher.as_ref() {
                    watcher.take_dirty();
                }
                self.reload(PaneSide::Left, cx);
                self.reload(PaneSide::Right, cx);
            }
            Err(error) => {
                let canceled = matches!(error, FsError::Canceled);
                self.notice = Some(Notice {
                    text: error_message(&error),
                    error: !canceled,
                });
                // Операция останавливается на первой ошибке, но уже
                // перенесённые и удалённые элементы должны появиться в панели.
                if let Some(watcher) = self.watcher.as_ref() {
                    watcher.take_dirty();
                }
                self.reload(PaneSide::Left, cx);
                self.reload(PaneSide::Right, cx);
            }
        }
        cx.notify();
        // Полоса C (I12): после завершения delete снять блокировку расчётов.
        if job
            .as_ref()
            .is_some_and(|job| job.kind() == fm_core::JobKind::Delete)
        {
            self.clear_dir_size_blocks(cx);
        }
        self.start_next_job(cx);
    }
}
