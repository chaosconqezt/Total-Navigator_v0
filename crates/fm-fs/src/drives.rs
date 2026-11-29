//! Смонтированные тома для выбора диска (`Alt+F1`/`Alt+F2`).

use std::path::{Path, PathBuf};

use sysinfo::Disks;

/// Один доступный для навигации том.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Drive {
    /// Точка монтирования: `C:\` на Windows, `/` или `/mnt/data` на Unix.
    pub mount: PathBuf,
    /// Метка тома; пустая, если система её не сообщила.
    pub label: String,
    pub total: u64,
    pub available: u64,
    pub removable: bool,
}

/// Перечисляет тома, доступные пользователю.
///
/// Список сортируется по точке монтирования, повторы схлопываются. На Windows
/// пропускаются `A:`/`B:`: обращение к пустому флоппи-приводу подвешивает
/// открытие списка, а работать с ним в файловом менеджере всё равно нельзя.
pub fn drives() -> Vec<Drive> {
    let disks = Disks::new_with_refreshed_list();
    let mut drives: Vec<Drive> = disks.iter().filter_map(drive_from_disk).collect();
    drives.sort_by(|left, right| left.mount.cmp(&right.mount));
    drives.dedup_by(|left, right| left.mount == right.mount);
    drives
}

fn drive_from_disk(disk: &sysinfo::Disk) -> Option<Drive> {
    let mount = disk.mount_point().to_path_buf();
    if skip_mount(&mount) {
        return None;
    }
    // Пустой оптический диск и псевдо-ФС нечего открывать.
    let total = disk.total_space();
    if total == 0 {
        return None;
    }
    Some(Drive {
        mount,
        label: disk.name().to_string_lossy().trim().to_string(),
        total,
        available: disk.available_space(),
        removable: disk.is_removable(),
    })
}

#[cfg(target_os = "windows")]
fn skip_mount(path: &Path) -> bool {
    let text = path.to_string_lossy();
    let mut chars = text.chars();
    matches!(
        (chars.next(), chars.next()),
        (Some(letter), Some(':'))
            if letter.eq_ignore_ascii_case(&'A') || letter.eq_ignore_ascii_case(&'B')
    )
}

#[cfg(not(target_os = "windows"))]
fn skip_mount(_path: &Path) -> bool {
    false
}

#[cfg(all(test, target_os = "windows"))]
mod tests {
    use super::*;

    #[test]
    fn floppy_letters_are_skipped() {
        assert!(skip_mount(Path::new(r"A:\")));
        assert!(skip_mount(Path::new(r"b:\")));
        assert!(!skip_mount(Path::new(r"C:\")));
    }
}
