//! Чтение директорий.

use std::path::Path;
use std::time::SystemTime;

use fm_core::entry::{EntryKind, FileEntry};

use crate::error::FsError;

/// Результат чтения каталога.
#[derive(Clone, Debug, Default)]
pub struct ScanResult {
    pub entries: Vec<FileEntry>,
    /// Элементы, которые не удалось прочитать и которые пропущены.
    pub skipped: usize,
}

/// Читает один каталог без рекурсии.
///
/// Каталог обязан существовать; отдельные элементы, на которых споткнулись
/// права или удаление во время чтения, пропускаются и считаются в `skipped`.
pub fn scan_dir(path: impl AsRef<Path>) -> Result<ScanResult, FsError> {
    let path = path.as_ref();
    if !path.is_dir() {
        return Err(FsError::NotADirectory(path.to_path_buf()));
    }

    let reader = std::fs::read_dir(path).map_err(|error| FsError::io(path, &error))?;
    let mut result = ScanResult::default();

    for entry in reader {
        let Ok(entry) = entry else {
            result.skipped += 1;
            continue;
        };
        let entry_path = entry.path();
        let name = entry.file_name().to_string_lossy().into_owned();
        let metadata = match std::fs::symlink_metadata(&entry_path) {
            Ok(metadata) => metadata,
            Err(_) => {
                result.skipped += 1;
                continue;
            }
        };

        let file_type = metadata.file_type();
        let kind = if file_type.is_symlink() {
            EntryKind::Symlink
        } else if file_type.is_dir() {
            EntryKind::Directory
        } else {
            EntryKind::File
        };
        // Ссылка или junction на каталог должна вести себя как каталог:
        // Enter навигирует в неё, а F3/F4 не пытаются открыть её как файл.
        let is_link = file_type.is_symlink() || is_reparse_point(&metadata);
        let dir_target = kind != EntryKind::Directory
            && is_link
            && std::fs::metadata(&entry_path)
                .map(|target| target.is_dir())
                .unwrap_or(false);
        let size = if kind == EntryKind::Directory || dir_target {
            0
        } else {
            metadata.len()
        };

        result.entries.push(
            FileEntry::new(name.clone(), entry_path, kind, size, modified(&metadata))
                .with_dir_target(dir_target)
                .with_hidden(is_hidden(&name, &metadata))
                .with_readonly(metadata.permissions().readonly()),
        );
    }

    Ok(result)
}

fn modified(metadata: &std::fs::Metadata) -> Option<SystemTime> {
    metadata.modified().ok()
}

#[cfg(target_os = "windows")]
fn is_reparse_point(metadata: &std::fs::Metadata) -> bool {
    use std::os::windows::fs::MetadataExt;
    const FILE_ATTRIBUTE_REPARSE_POINT: u32 = 0x400;
    metadata.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0
}

#[cfg(not(target_os = "windows"))]
fn is_reparse_point(_metadata: &std::fs::Metadata) -> bool {
    false
}

#[cfg(target_os = "windows")]
fn is_hidden(name: &str, metadata: &std::fs::Metadata) -> bool {
    use std::os::windows::fs::MetadataExt;
    const FILE_ATTRIBUTE_HIDDEN: u32 = 0x2;
    name.starts_with('.') || metadata.file_attributes() & FILE_ATTRIBUTE_HIDDEN != 0
}

#[cfg(not(target_os = "windows"))]
fn is_hidden(name: &str, _metadata: &std::fs::Metadata) -> bool {
    name.starts_with('.')
}

#[cfg(test)]
mod tests {
    use super::*;
    use fm_core::entry::EntryKind;
    use std::fs;

    struct TempDir {
        path: std::path::PathBuf,
    }

    impl TempDir {
        fn new(name: &str) -> Self {
            let unique = format!(
                "fm-scan-{}-{}-{:?}",
                name,
                std::process::id(),
                std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .map(|duration| duration.as_nanos())
                    .unwrap_or_default()
            );
            let path = std::env::temp_dir().join(unique);
            fs::create_dir_all(&path).expect("create temp dir");
            Self { path }
        }
    }

    impl Drop for TempDir {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.path);
        }
    }

    #[test]
    fn lists_directories_and_files_with_metadata() {
        let temp = TempDir::new("list");
        fs::create_dir(temp.path.join("folder")).expect("dir");
        fs::write(temp.path.join("notes.txt"), b"hello").expect("file");
        fs::write(temp.path.join(".secret"), b"x").expect("hidden");

        let result = scan_dir(&temp.path).expect("scan");
        assert_eq!(result.skipped, 0);

        let mut names: Vec<(String, EntryKind)> = result
            .entries
            .iter()
            .map(|entry| (entry.name().to_string(), entry.kind()))
            .collect();
        names.sort_by(|a, b| a.0.cmp(&b.0));
        assert_eq!(
            names,
            vec![
                (".secret".to_string(), EntryKind::File),
                ("folder".to_string(), EntryKind::Directory),
                ("notes.txt".to_string(), EntryKind::File),
            ]
        );

        let notes = result
            .entries
            .iter()
            .find(|entry| entry.name() == "notes.txt")
            .expect("notes");
        assert_eq!(notes.size(), 5);
        assert!(notes.modified().is_some());

        let secret = result
            .entries
            .iter()
            .find(|entry| entry.name() == ".secret")
            .expect("secret");
        assert!(secret.is_hidden());

        let folder = result
            .entries
            .iter()
            .find(|entry| entry.name() == "folder")
            .expect("folder");
        assert!(folder.is_dir());
        assert_eq!(folder.size(), 0);
    }

    #[test]
    fn rejects_a_missing_directory() {
        let temp = TempDir::new("missing");
        let result = scan_dir(temp.path.join("nope"));
        assert!(matches!(result, Err(FsError::NotADirectory(_))));
    }

    #[test]
    fn rejects_a_file() {
        let temp = TempDir::new("file");
        let file = temp.path.join("file.txt");
        fs::write(&file, b"x").expect("file");
        assert!(matches!(scan_dir(&file), Err(FsError::NotADirectory(_))));
    }
}
