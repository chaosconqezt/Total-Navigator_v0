mod support;

use std::fs;
use std::path::PathBuf;

use fm_fs::{Boundary, FsError, Sandbox, filesystem_root};
use support::TempDir;

fn assert_outside(result: Result<PathBuf, FsError>) {
    assert!(
        matches!(result, Err(FsError::OutsideSandbox { .. })),
        "expected OutsideSandbox, got {result:?}"
    );
}

#[test]
fn rejects_parent_and_absolute_escapes() {
    let temp = TempDir::new("escape");
    let sandbox_root = temp.path().join("sandbox");
    fs::create_dir_all(sandbox_root.join("a").join("b")).expect("nested dirs");
    let sandbox = Sandbox::new(&sandbox_root).expect("sandbox");

    assert_outside(sandbox.resolve(sandbox_root.join("..")));
    assert_outside(sandbox.resolve(temp.path().join("outside.txt")));
    assert_outside(
        sandbox.resolve(
            sandbox_root
                .join("missing")
                .join("../../..")
                .join("outside.txt"),
        ),
    );
    assert_outside(
        sandbox.resolve(
            sandbox_root
                .join("a")
                .join("b")
                .join("../../..")
                .join("outside.txt"),
        ),
    );

    assert!(
        sandbox
            .resolve(
                sandbox_root
                    .join("missing")
                    .join("inner")
                    .join("..")
                    .join("file.txt")
            )
            .is_ok()
    );
}

#[test]
fn rejects_links_that_escape_the_root() {
    let temp = TempDir::new("links");
    let sandbox_root = temp.path().join("sandbox");
    let outside = temp.path().join("outside");
    fs::create_dir_all(&sandbox_root).expect("sandbox root");
    fs::create_dir_all(&outside).expect("outside");
    fs::write(outside.join("secret.txt"), b"secret").expect("secret");

    let link = sandbox_root.join("escape");
    assert!(
        support::link_dir(&link, &outside),
        "failed to create a directory link"
    );

    let sandbox = Sandbox::new(&sandbox_root).expect("sandbox");
    assert_outside(sandbox.resolve(&link));
    assert_outside(sandbox.resolve(link.join("secret.txt")));
}

#[cfg(windows)]
#[test]
fn rejects_windows_symlinks_that_escape_the_root() {
    let temp = TempDir::new("symlink");
    let sandbox_root = temp.path().join("sandbox");
    let outside = temp.path().join("outside");
    fs::create_dir_all(&sandbox_root).expect("sandbox root");
    fs::create_dir_all(&outside).expect("outside");

    let link = sandbox_root.join("escape");
    if std::os::windows::fs::symlink_dir(&outside, &link).is_err() {
        // Создание симлинков в Windows требует режима разработчика.
        return;
    }

    let sandbox = Sandbox::new(&sandbox_root).expect("sandbox");
    assert_outside(sandbox.resolve(&link));
}

#[cfg(windows)]
#[test]
fn handles_verbatim_paths_and_case_insensitive_roots() {
    let temp = TempDir::new("verbatim");
    let canonical = temp.path().canonicalize().expect("canonical temp path");
    let sandbox = Sandbox::new(&canonical).expect("sandbox");

    let verbatim = if canonical.to_string_lossy().starts_with(r"\\?\") {
        canonical.clone()
    } else {
        PathBuf::from(format!(r"\\?\{}", canonical.display()))
    };
    assert!(sandbox.resolve(&verbatim).is_ok());
    assert_outside(sandbox.resolve(verbatim.join("..")));

    let uppercase = PathBuf::from(verbatim.to_string_lossy().to_ascii_uppercase());
    assert!(sandbox.resolve(&uppercase).is_ok());
    assert!(sandbox.resolve(uppercase.join("new-file.txt")).is_ok());
}

#[test]
fn unrestricted_stops_at_the_filesystem_root() {
    let root = filesystem_root(&std::env::temp_dir());
    assert!(root.parent().is_none());
    assert_eq!(filesystem_root(&root), root);

    let boundary = Boundary::Unrestricted;
    assert!(boundary.directory(&root).expect("root dir").is_dir());

    let missing = root.join("fm-definitely-missing");
    assert!(boundary.resolve(&missing).is_ok());
    assert!(matches!(
        boundary.existing(&missing),
        Err(FsError::NotFound(_))
    ));
}

#[test]
fn boundary_requires_an_existing_directory() {
    let temp = TempDir::new("directory");
    let boundary = temp.boundary();
    let file = temp.path().join("file.txt");
    fs::write(&file, b"x").expect("write");

    assert!(matches!(
        boundary.directory(&file),
        Err(FsError::NotADirectory(_))
    ));
    assert!(matches!(
        boundary.existing(temp.path().join("missing.txt")),
        Err(FsError::NotFound(_))
    ));
}
