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
        // На Windows `DirEntry::metadata` отдаёт данные, уже полученные
        // `FindFirstFile`, — отдельный `symlink_metadata` по пути был бы
        // лишним обращением к ФС на каждую запись.
        let metadata = match entry.metadata() {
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
        let is_link = file_type.is_symlink() || crate::platform::is_reparse_point(&metadata);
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

/// Глубина рекурсии Branch View: защита от патологических деревьев.
const MAX_BRANCH_DEPTH: usize = 128;

/// Читает дерево вложенных каталогов плоским списком файлов.
///
/// Возвращаются только файлы: каталоги — это контейнеры, а не строки списка.
/// `FileEntry::name` содержит путь относительно корня, чтобы одинаковые имена
/// из разных подпапок различались и правильно сортировались. Симлинки и
/// junction на каталоги не раскрываются, поэтому обход не зацикливается и не
/// выходит за пределы дерева.
pub fn scan_branch(path: impl AsRef<Path>) -> Result<ScanResult, FsError> {
    let path = path.as_ref();
    if !path.is_dir() {
        return Err(FsError::NotADirectory(path.to_path_buf()));
    }

    let mut result = ScanResult::default();
    walk_branch(path, Path::new(""), 0, &mut result);
    Ok(result)
}

fn walk_branch(dir: &Path, relative: &Path, depth: usize, result: &mut ScanResult) {
    if depth > MAX_BRANCH_DEPTH {
        result.skipped += 1;
        return;
    }
    let Ok(reader) = std::fs::read_dir(dir) else {
        result.skipped += 1;
        return;
    };

    for entry in reader {
        let Ok(entry) = entry else {
            result.skipped += 1;
            continue;
        };
        let name = entry.file_name().to_string_lossy().into_owned();
        let entry_path = entry.path();
        let Ok(metadata) = entry.metadata() else {
            result.skipped += 1;
            continue;
        };
        let file_type = metadata.file_type();
        let kind = if file_type.is_symlink() {
            EntryKind::Symlink
        } else if file_type.is_dir() {
            EntryKind::Directory
        } else {
            EntryKind::File
        };
        let is_link = file_type.is_symlink() || crate::platform::is_reparse_point(&metadata);
        let dir_target = kind != EntryKind::Directory
            && is_link
            && std::fs::metadata(&entry_path)
                .map(|target| target.is_dir())
                .unwrap_or(false);
        let child_relative = relative.join(&name);

        // Каталоги — только контейнеры; ссылки на каталоги не раскрываем,
        // чтобы обход не зацикливался и не выходил за дерево.
        if kind == EntryKind::Directory || dir_target {
            if !is_link {
                walk_branch(&entry_path, &child_relative, depth + 1, result);
            }
            continue;
        }

        let display = child_relative.to_string_lossy().into_owned();
        result.entries.push(
            FileEntry::new(
                display,
                entry_path,
                kind,
                metadata.len(),
                modified(&metadata),
            )
            .with_relative(child_relative)
            .with_hidden(is_hidden(&name, &metadata))
            .with_readonly(metadata.permissions().readonly()),
        );
    }
}

fn modified(metadata: &std::fs::Metadata) -> Option<SystemTime> {
    metadata.modified().ok()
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
    fn branch_scan_lists_nested_files_with_relative_names() {
        let temp = TempDir::new("branch");
        fs::create_dir_all(temp.path.join("sub").join("deep")).expect("tree");
        fs::write(temp.path.join("root.txt"), b"root").expect("root file");
        fs::write(temp.path.join("sub").join("child.txt"), b"child").expect("child file");
        fs::write(temp.path.join("sub").join("deep").join("leaf.txt"), b"leaf").expect("leaf");

        let result = scan_branch(&temp.path).expect("scan");
        let mut names: Vec<String> = result
            .entries
            .iter()
            .map(|entry| entry.name().to_string())
            .collect();
        names.sort();
        let mut expected = vec![
            "root.txt".to_string(),
            Path::new("sub")
                .join("child.txt")
                .to_string_lossy()
                .into_owned(),
            Path::new("sub")
                .join("deep")
                .join("leaf.txt")
                .to_string_lossy()
                .into_owned(),
        ];
        expected.sort();
        assert_eq!(names, expected);
        assert!(result.entries.iter().all(|entry| !entry.is_dir()));
        assert!(
            result
                .entries
                .iter()
                .all(|entry| entry.relative().is_some())
        );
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
