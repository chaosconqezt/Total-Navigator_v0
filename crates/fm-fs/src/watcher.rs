//! Отслеживание изменений в папках (`notify`).
//!
//! Один watcher на активную панель. События не несут смысла для UI: любое
//! изменение каталога взводит флаг, а окно раз в 250 мс снимает его и
//! перечитывает список. Так пакетная запись сотни файлов даёт одно обновление,
//! а не сотню.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use fm_core::WatchTarget;
use notify::{RecommendedWatcher, RecursiveMode, Watcher};

use crate::error::FsError;

/// Watcher текущего каталога активной панели.
pub struct DirectoryWatcher {
    watcher: RecommendedWatcher,
    dirty: Arc<AtomicBool>,
    watched: Option<WatchTarget>,
}

impl DirectoryWatcher {
    /// Создаёт watcher; ошибка означает, что автообновление недоступно.
    pub fn new() -> Result<Self, FsError> {
        let dirty = Arc::new(AtomicBool::new(false));
        let flag = dirty.clone();
        let watcher = notify::recommended_watcher(move |event: notify::Result<notify::Event>| {
            if event.is_ok() {
                flag.store(true, Ordering::Relaxed);
            }
        })
        .map_err(|error| FsError::Watch(error.to_string()))?;
        Ok(Self {
            watcher,
            dirty,
            watched: None,
        })
    }

    /// Переключает наблюдение на `target`. `None` отписывает от всего:
    /// виртуальные списки (поиск, корзина) не следят за диском.
    pub fn watch(&mut self, target: Option<&WatchTarget>) -> Result<(), FsError> {
        if self.watched.as_ref() == target {
            return Ok(());
        }
        if let Some(previous) = self.watched.take() {
            // Старый каталог мог исчезнуть; отписка не должна мешать новой.
            let _ = self.watcher.unwatch(&previous.path);
        }
        let Some(target) = target else {
            return Ok(());
        };
        let mode = if target.recursive {
            RecursiveMode::Recursive
        } else {
            RecursiveMode::NonRecursive
        };
        self.watcher
            .watch(&target.path, mode)
            .map_err(|error| FsError::Io {
                path: target.path.clone(),
                message: error.to_string(),
            })?;
        self.watched = Some(target.clone());
        Ok(())
    }

    /// Снимает накопленный флаг изменений.
    pub fn take_dirty(&self) -> bool {
        self.dirty.swap(false, Ordering::Relaxed)
    }
}
