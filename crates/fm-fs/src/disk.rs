//! Свободное место на диске, которому принадлежит путь.

use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

use sysinfo::Disks;

/// Сколько живёт список томов: перечисление дисков на Windows с «спящими»
/// сетевыми томами занимает десятки миллисекунд, а навигация спрашивает его
/// после каждого перехода.
const CACHE_TTL: Duration = Duration::from_secs(2);

struct CachedDisks {
    loaded: Instant,
    mounts: Vec<(PathBuf, u64)>,
}

/// Свободное место на диске для `path`; `None`, если диск не определён.
pub fn available_space(path: &Path) -> Option<u64> {
    let path = absolute_path(path);
    mounts()
        .into_iter()
        .filter(|(mount, _)| is_on_disk(&path, mount))
        .max_by_key(|(mount, _)| mount.as_os_str().len())
        .map(|(_, available)| available)
}

fn mounts() -> Vec<(PathBuf, u64)> {
    static CACHE: OnceLock<Mutex<Option<CachedDisks>>> = OnceLock::new();
    let cache = CACHE.get_or_init(|| Mutex::new(None));
    let mut guard = cache
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    if let Some(cached) = guard.as_ref()
        && cached.loaded.elapsed() < CACHE_TTL
    {
        return cached.mounts.clone();
    }

    let disks = Disks::new_with_refreshed_list();
    let mounts: Vec<(PathBuf, u64)> = disks
        .iter()
        .map(|disk| (disk.mount_point().to_path_buf(), disk.available_space()))
        .collect();
    *guard = Some(CachedDisks {
        loaded: Instant::now(),
        mounts: mounts.clone(),
    });
    mounts
}

fn absolute_path(path: &Path) -> PathBuf {
    if path.is_absolute() {
        path.to_path_buf()
    } else {
        std::env::current_dir()
            .map(|current| current.join(path))
            .unwrap_or_else(|_| path.to_path_buf())
    }
}

#[cfg(target_os = "windows")]
fn is_on_disk(path: &Path, mount_point: &Path) -> bool {
    windows_path(path).starts_with(&windows_path(mount_point))
}

#[cfg(target_os = "windows")]
fn windows_path(path: &Path) -> String {
    let text = path.to_string_lossy().to_lowercase();
    text.strip_prefix(r"\\?\").unwrap_or(&text).to_string()
}

#[cfg(not(target_os = "windows"))]
fn is_on_disk(path: &Path, mount_point: &Path) -> bool {
    path.starts_with(mount_point)
}
