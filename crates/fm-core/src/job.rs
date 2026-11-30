//! Фоновые задачи: идентификаторы, прогресс, статус и отмена.
//!
//! Модель не знает про потоки и исполнители: `JobHandle` — это разделяемое
//! состояние, которое обновляет воркер, а UI читает снимок для статусной
//! строки и диалога прогресса. Очередь и запуск живут в `fm-ui`.

use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

/// Уникальный идентификатор задачи.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct JobId(u64);

impl JobId {
    /// Следующий идентификатор в процессе.
    pub fn next() -> Self {
        static NEXT: AtomicU64 = AtomicU64::new(1);
        Self(NEXT.fetch_add(1, Ordering::Relaxed))
    }

    pub fn get(self) -> u64 {
        self.0
    }
}

/// Что делает задача.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum JobKind {
    Copy,
    Move,
    Delete,
    Rename,
    MassRename,
    ChangeAttributes,
    Create,
    CheckConflicts,
    Measure,
    PreviewIndex,
    Search,
    Hash,
}

/// Полоса выполнения: интерактивные задачи идут по очереди, фоновые —
/// параллельно с ограничением.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum JobLane {
    Interactive,
    Background,
}

/// Состояние задачи.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum JobStatus {
    Queued,
    Running,
    Done,
    Cancelled,
    Failed,
}

/// Прогресс в элементах и байтах; `current` — путь или подпись текущего шага.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct JobProgress {
    pub items_done: u64,
    pub items_total: Option<u64>,
    pub bytes_done: u64,
    pub bytes_total: Option<u64>,
    pub current: Option<String>,
}

impl JobProgress {
    /// Учитывает завершённый элемент и его размер.
    pub fn item_done(&mut self, bytes: u64) {
        self.items_done += 1;
        self.bytes_done += bytes;
    }
}

/// Флаг отмены, который можно передать в воркер.
#[derive(Clone, Debug, Default)]
pub struct CancelToken(Arc<AtomicBool>);

impl CancelToken {
    pub fn new() -> Self {
        Self::default()
    }

    /// Просит воркер остановиться; сам воркер решает, когда проверить флаг.
    pub fn cancel(&self) {
        self.0.store(true, Ordering::Relaxed);
    }

    pub fn is_cancelled(&self) -> bool {
        self.0.load(Ordering::Relaxed)
    }
}

/// Снимок задачи для отрисовки.
#[derive(Clone, Debug)]
pub struct JobSnapshot {
    pub id: JobId,
    pub kind: JobKind,
    pub lane: JobLane,
    pub label: String,
    pub status: JobStatus,
    pub progress: JobProgress,
}

#[derive(Debug)]
struct JobState {
    id: JobId,
    kind: JobKind,
    lane: JobLane,
    label: String,
    status: Mutex<JobStatus>,
    progress: Mutex<JobProgress>,
    cancel: CancelToken,
}

/// Разделяемая задача: воркер обновляет прогресс, UI читает снимок.
#[derive(Clone, Debug)]
pub struct JobHandle(Arc<JobState>);

impl JobHandle {
    pub fn new(kind: JobKind, lane: JobLane, label: impl Into<String>) -> Self {
        Self(Arc::new(JobState {
            id: JobId::next(),
            kind,
            lane,
            label: label.into(),
            status: Mutex::new(JobStatus::Queued),
            progress: Mutex::new(JobProgress::default()),
            cancel: CancelToken::new(),
        }))
    }

    pub fn id(&self) -> JobId {
        self.0.id
    }

    pub fn kind(&self) -> JobKind {
        self.0.kind
    }

    pub fn lane(&self) -> JobLane {
        self.0.lane
    }

    pub fn cancel_token(&self) -> CancelToken {
        self.0.cancel.clone()
    }

    pub fn cancel(&self) {
        self.0.cancel.cancel();
    }

    pub fn is_cancelled(&self) -> bool {
        self.0.cancel.is_cancelled()
    }

    pub fn set_status(&self, status: JobStatus) {
        *lock(&self.0.status) = status;
    }

    pub fn status(&self) -> JobStatus {
        *lock(&self.0.status)
    }

    pub fn report(&self, progress: JobProgress) {
        *lock(&self.0.progress) = progress;
    }

    pub fn update<F>(&self, update: F)
    where
        F: FnOnce(&mut JobProgress),
    {
        update(&mut lock(&self.0.progress));
    }

    pub fn progress(&self) -> JobProgress {
        lock(&self.0.progress).clone()
    }

    pub fn snapshot(&self) -> JobSnapshot {
        JobSnapshot {
            id: self.0.id,
            kind: self.0.kind,
            lane: self.0.lane,
            label: self.0.label.clone(),
            status: self.status(),
            progress: self.progress(),
        }
    }
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cancel_token_is_shared_between_handles() {
        let job = JobHandle::new(JobKind::Copy, JobLane::Interactive, "copy");
        let token = job.cancel_token();
        assert!(!token.is_cancelled());
        job.cancel();
        assert!(token.is_cancelled());
        assert!(job.is_cancelled());
    }

    #[test]
    fn progress_and_status_are_visible_in_the_snapshot() {
        let job = JobHandle::new(JobKind::Hash, JobLane::Background, "hash");
        job.set_status(JobStatus::Running);
        job.report(JobProgress {
            items_done: 3,
            items_total: Some(10),
            bytes_done: 1024,
            bytes_total: Some(4096),
            current: Some("a.txt".to_string()),
        });

        let snapshot = job.snapshot();
        assert_eq!(snapshot.status, JobStatus::Running);
        assert_eq!(snapshot.progress.items_done, 3);
        assert_eq!(snapshot.progress.items_total, Some(10));
        assert_eq!(snapshot.progress.current.as_deref(), Some("a.txt"));
    }

    #[test]
    fn ids_are_unique() {
        let first = JobHandle::new(JobKind::Copy, JobLane::Interactive, "a");
        let second = JobHandle::new(JobKind::Copy, JobLane::Interactive, "b");
        assert_ne!(first.id(), second.id());
    }
}
