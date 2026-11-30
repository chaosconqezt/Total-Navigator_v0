//! Фоновый обмер папок: очередь с пределом параллелизма.

use std::path::PathBuf;
use std::rc::Rc;

use fm_core::{JobHandle, JobKind, JobLane, JobStatus};
use gpui_kit::{AppContext as _, Context};

use super::TotalNavigator;

/// Сколько каталогов обмеряется одновременно: больше — и фоновый обмер
/// забивает пул, в котором живут копирование и удаление.
const MAX_CONCURRENT_DIR_SIZES: usize = 4;

impl TotalNavigator {
    /// Считает размеры перечисленных каталогов в фоне.
    pub(super) fn measure_sizes(&mut self, paths: Vec<PathBuf>, cx: &mut Context<Self>) {
        let mut started = Vec::new();
        {
            let pending = Rc::make_mut(&mut self.dir_size_pending);
            for path in paths {
                if pending.insert(path.clone()) {
                    started.push(path);
                }
            }
        }
        if started.is_empty() {
            return;
        }
        self.dir_size_queue.extend(started);
        self.pump_dir_sizes(cx);
        cx.notify();
    }

    /// Запускает обмер из очереди, пока не упрёмся в предел параллелизма.
    fn pump_dir_sizes(&mut self, cx: &mut Context<Self>) {
        while self.dir_size_active < MAX_CONCURRENT_DIR_SIZES {
            let Some(path) = self.dir_size_queue.pop_front() else {
                break;
            };
            self.dir_size_active += 1;
            self.spawn_dir_size(path, cx);
        }
    }

    fn spawn_dir_size(&mut self, path: PathBuf, cx: &mut Context<Self>) {
        let task_path = path.clone();
        let job = JobHandle::new(
            JobKind::Measure,
            JobLane::Background,
            rust_i18n::t!("pane.size_calculating").to_string(),
        );
        job.set_status(JobStatus::Running);
        let job_id = job.id();
        self.background_jobs.push(job.clone());
        let task = cx.background_spawn(async move { fm_fs::directory_size(&task_path) });

        cx.spawn(async move |this, cx| {
            let result = task.await;
            this.update(cx, |this, cx| {
                job.set_status(match &result {
                    Ok(_) => JobStatus::Done,
                    Err(_) => JobStatus::Failed,
                });
                this.background_jobs.retain(|job| job.id() != job_id);
                Rc::make_mut(&mut this.dir_size_pending).remove(&path);
                if let Ok(size) = result {
                    Rc::make_mut(&mut this.dir_sizes).insert(path.clone(), size);
                }
                this.dir_size_active = this.dir_size_active.saturating_sub(1);
                this.pump_dir_sizes(cx);
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    pub(super) fn calculate_size(&mut self, cx: &mut Context<Self>) {
        let side = self.state.active();
        let Some(entry) = self.state.pane(side).tab().current() else {
            return;
        };
        if entry.is_parent() || !entry.is_dir() {
            return;
        }
        self.measure_sizes(vec![entry.path().to_path_buf()], cx);
    }

    pub(super) fn calculate_all_sizes(&mut self, cx: &mut Context<Self>) {
        let side = self.state.active();
        let paths: Vec<PathBuf> = self
            .state
            .pane(side)
            .tab()
            .rows()
            .iter()
            .filter(|entry| entry.is_dir() && !entry.is_parent())
            .map(|entry| entry.path().to_path_buf())
            .collect();
        self.measure_sizes(paths, cx);
    }
}
