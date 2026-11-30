//! Фоновый обмер папок: очередь с пределом параллелизма.
//!
//! Полоса C (I12/I3): каждый активный расчёт несёт `CancelToken`; при
//! постановке delete-операции расчёты для удаляемых путей (и их потомков)
//! отменяются, новые для них не запускаются, пока операция активна;
//! результат отменённого расчёта не попадает в `dir_sizes`.

use std::path::{Path, PathBuf};
use std::rc::Rc;

use fm_core::{CancelToken, JobHandle, JobKind, JobLane, JobStatus};
use fm_fs::FsError;
use gpui_kit::{AppContext as _, Context};

use super::TotalNavigator;

/// Сколько каталогов обмеряется одновременно: больше — и фоновый обмер
/// забивает пул, в котором живут копирование и удаление.
const MAX_CONCURRENT_DIR_SIZES: usize = 4;

impl TotalNavigator {
    /// Считает размеры перечисленных каталогов в фоне.
    pub(super) fn measure_sizes(&mut self, paths: Vec<PathBuf>, cx: &mut Context<Self>) {
        let mut started = Vec::new();
        // Не запускать новые расчёты для путей под удалением.
        for path in paths {
            if !self.path_under_delete(&path) {
                started.push(path);
            }
        }
        {
            let pending = Rc::make_mut(&mut self.dir_size_pending);
            started.retain(|path| pending.insert(path.clone()));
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
        while self.dir_size_tokens.len() < MAX_CONCURRENT_DIR_SIZES {
            let Some(path) = self.dir_size_queue.pop_front() else {
                break;
            };
            // Между постановкой в очередь и стартом путь мог уйти под удаление.
            if self.path_under_delete(&path) {
                Rc::make_mut(&mut self.dir_size_pending).remove(&path);
                continue;
            }
            self.spawn_dir_size(path, cx);
        }
    }

    fn spawn_dir_size(&mut self, path: PathBuf, cx: &mut Context<Self>) {
        let task_path = path.clone();
        let cancel = CancelToken::new();
        let task_cancel = cancel.clone();
        let check_cancel = cancel.clone();
        self.dir_size_tokens.insert(path.clone(), cancel);

        let job = JobHandle::new(
            JobKind::Measure,
            JobLane::Background,
            rust_i18n::t!("pane.size_calculating").to_string(),
        );
        job.set_status(JobStatus::Running);
        let job_id = job.id();
        self.background_jobs.push(job.clone());
        let task = cx
            .background_spawn(async move { fm_fs::directory_size_with(&task_path, &task_cancel) });

        cx.spawn(async move |this, cx| {
            let result = task.await;
            this.update(cx, |this, cx| {
                job.set_status(match &result {
                    Ok(_) => JobStatus::Done,
                    Err(FsError::Canceled) => JobStatus::Cancelled,
                    Err(_) => JobStatus::Failed,
                });
                this.background_jobs.retain(|job| job.id() != job_id);
                Rc::make_mut(&mut this.dir_size_pending).remove(&path);
                this.dir_size_tokens.remove(&path);
                // Результат отменённого расчёта не попадает в `dir_sizes`.
                if let Ok(size) = result
                    && !check_cancel.is_cancelled()
                {
                    Rc::make_mut(&mut this.dir_sizes).insert(path.clone(), size);
                }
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

    /// Полоса C (I12): при постановке delete-операции отменить расчёты для
    /// удаляемых путей (и потомков), убрать их из очереди и не запускать
    /// новые, пока операция активна.
    pub(super) fn cancel_dir_sizes_for_delete(&mut self, deleting: &[PathBuf]) {
        // Отменить активные расчёты для удаляемых путей/потомков.
        let active: Vec<PathBuf> = self.dir_size_tokens.keys().cloned().collect();
        for path in active {
            if path_under_any(&path, deleting)
                && let Some(token) = self.dir_size_tokens.get(&path)
            {
                token.cancel();
                // Результат не применится; пометка снимется в колбэке.
            }
        }
        // Убрать из очереди ожидающие и из `pending`.
        self.dir_size_queue
            .retain(|path| !path_under_any(path, deleting));
        {
            let pending = Rc::make_mut(&mut self.dir_size_pending);
            pending.retain(|path| !path_under_any(path, deleting));
        }
        // Заблокировать новые расчёты для этих путей, пока операция активна.
        for path in deleting {
            if !self.size_blocked.iter().any(|blocked| blocked == path) {
                self.size_blocked.push(path.clone());
            }
        }
    }

    /// Снять блокировку расчётов (delete-операция завершилась).
    pub(super) fn clear_dir_size_blocks(&mut self, cx: &mut Context<Self>) {
        self.size_blocked.clear();
        self.pump_dir_sizes(cx);
    }

    fn path_under_delete(&self, path: &Path) -> bool {
        path_under_any(path, &self.size_blocked)
    }
}

/// `path == root` или `path` лежит внутри `root`.
fn path_under_any(path: &Path, roots: &[PathBuf]) -> bool {
    roots
        .iter()
        .any(|root| path == root.as_path() || path.starts_with(root))
}
