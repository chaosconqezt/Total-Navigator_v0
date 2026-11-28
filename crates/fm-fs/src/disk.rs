//! Свободное место на диске, которому принадлежит путь.

use std::path::Path;

use sysinfo::Disks;

/// Свободное место на диске для `path`; `None`, если диск не определён.
pub fn available_space(path: &Path) -> Option<u64> {
    let path = absolute_path(path);
    let disks = Disks::new_with_refreshed_list();
    disks
        .iter()
        .filter(|disk| is_on_disk(&path, disk.mount_point()))
        .max_by_key(|disk| disk.mount_point().as_os_str().len())
        .map(|disk| disk.available_space())
}

fn absolute_path(path: &Path) -> std::path::PathBuf {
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
