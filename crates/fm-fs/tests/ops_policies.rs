mod support;

use std::fs;
use std::path::Path;

use fm_core::{CancelToken, JobProgress};
use fm_fs::FsError;
use fm_fs::ops::{self, ConflictPolicy, OpContext};
use fm_fs::{Boundary, Sandbox};
use support::TempDir;

#[test]
fn unique_path_uses_sequential_suffixes() {
    let temp = TempDir::new("unique");
    fs::write(temp.path().join("report.txt"), b"1").expect("write");
    fs::write(temp.path().join("report (2).txt"), b"2").expect("write");
    fs::create_dir(temp.path().join("folder")).expect("dir");
    fs::create_dir(temp.path().join("folder (2)")).expect("dir");

    assert_eq!(
        ops::unique_path(temp.path(), Path::new("C:/other/report.txt")).expect("path"),
        temp.path().join("report (3).txt")
    );
    assert_eq!(
        ops::unique_path(temp.path(), Path::new("C:/other/folder")).expect("path"),
        temp.path().join("folder (3)")
    );
    assert_eq!(
        ops::unique_path(temp.path(), Path::new("C:/other/free.txt")).expect("path"),
        temp.path().join("free.txt")
    );
}

#[test]
fn copy_reports_progress_for_each_source() {
    let temp = TempDir::new("copy-progress");
    let boundary = temp.boundary();
    let source_dir = temp.path().join("src");
    fs::create_dir(&source_dir).expect("source dir");
    let first = source_dir.join("a.txt");
    let second = source_dir.join("b.txt");
    fs::write(&first, b"aaa").expect("write first");
    fs::write(&second, b"bb").expect("write second");
    let target = temp.path().join("dst");
    fs::create_dir(&target).expect("target");

    let cancel = CancelToken::new();
    let mut reports = Vec::new();
    let mut report = |progress: JobProgress| reports.push(progress);
    let mut context = OpContext::new(&cancel, &mut report);
    let outcome = ops::copy_with(
        &boundary,
        &[first, second],
        &target,
        ConflictPolicy::Rename,
        &mut context,
    )
    .expect("copy");

    assert_eq!(outcome.files, 2);
    let last = reports.last().expect("progress");
    assert_eq!(last.items_total, Some(2));
    assert_eq!(last.items_done, 2);
    assert_eq!(last.bytes_done, 5);
    assert!(
        reports
            .windows(2)
            .all(|pair| pair[0].items_done <= pair[1].items_done)
    );
}

#[test]
fn copy_follows_conflict_policy() {
    let temp = TempDir::new("copy");
    let boundary = temp.boundary();
    let source_dir = temp.path().join("src");
    fs::create_dir(&source_dir).expect("source dir");
    let source = source_dir.join("report.txt");
    fs::write(&source, b"new").expect("write source");
    let target = temp.path().join("dst");
    fs::create_dir(&target).expect("target");
    let existing = target.join("report.txt");
    fs::write(&existing, b"old").expect("write existing");

    let conflicts =
        ops::find_conflicts(&boundary, std::slice::from_ref(&source), &target).expect("conflicts");
    assert_eq!(conflicts.len(), 1);
    assert_eq!(
        conflicts[0].canonicalize().expect("canonical"),
        source.canonicalize().expect("canonical")
    );

    let cancel = CancelToken::new();
    let outcome = ops::copy(
        &boundary,
        std::slice::from_ref(&source),
        &target,
        ConflictPolicy::Skip,
        &cancel,
    )
    .expect("copy skip");
    assert_eq!(outcome.skipped, 1);
    assert_eq!(fs::read(&existing).expect("read"), b"old");

    let outcome = ops::copy(
        &boundary,
        std::slice::from_ref(&source),
        &target,
        ConflictPolicy::Rename,
        &cancel,
    )
    .expect("copy rename");
    assert_eq!(outcome.files, 1);
    assert_eq!(
        fs::read(target.join("report (2).txt")).expect("read"),
        b"new"
    );
    assert_eq!(fs::read(&existing).expect("read"), b"old");

    let outcome = ops::copy(
        &boundary,
        std::slice::from_ref(&source),
        &target,
        ConflictPolicy::Overwrite,
        &cancel,
    )
    .expect("copy overwrite");
    assert_eq!(outcome.files, 1);
    assert_eq!(fs::read(&existing).expect("read"), b"new");
}

#[test]
fn move_follows_conflict_policy() {
    let temp = TempDir::new("move");
    let boundary = temp.boundary();
    let source_dir = temp.path().join("src");
    fs::create_dir(&source_dir).expect("source dir");
    let cancel = CancelToken::new();

    for (name, target_name) in [
        ("skip.txt", "dst_skip"),
        ("rename.txt", "dst_rename"),
        ("overwrite.txt", "dst_overwrite"),
    ] {
        let source = source_dir.join(name);
        fs::write(&source, b"new").expect("write source");
        let target = temp.path().join(target_name);
        fs::create_dir(&target).expect("target");
        fs::write(target.join(name), b"old").expect("write existing");
    }

    let skip_source = source_dir.join("skip.txt");
    let skip_target = temp.path().join("dst_skip");
    let outcome = ops::move_entries(
        &boundary,
        std::slice::from_ref(&skip_source),
        &skip_target,
        ConflictPolicy::Skip,
        &cancel,
    )
    .expect("move skip");
    assert_eq!(outcome.skipped, 1);
    assert!(skip_source.exists());
    assert_eq!(
        fs::read(skip_target.join("skip.txt")).expect("read"),
        b"old"
    );

    let rename_source = source_dir.join("rename.txt");
    let rename_target = temp.path().join("dst_rename");
    let outcome = ops::move_entries(
        &boundary,
        std::slice::from_ref(&rename_source),
        &rename_target,
        ConflictPolicy::Rename,
        &cancel,
    )
    .expect("move rename");
    assert_eq!(outcome.files, 1);
    assert!(!rename_source.exists());
    assert_eq!(
        fs::read(rename_target.join("rename (2).txt")).expect("read"),
        b"new"
    );
    assert_eq!(
        fs::read(rename_target.join("rename.txt")).expect("read"),
        b"old"
    );

    let overwrite_source = source_dir.join("overwrite.txt");
    let overwrite_target = temp.path().join("dst_overwrite");
    let outcome = ops::move_entries(
        &boundary,
        std::slice::from_ref(&overwrite_source),
        &overwrite_target,
        ConflictPolicy::Overwrite,
        &cancel,
    )
    .expect("move overwrite");
    assert_eq!(outcome.files, 1);
    assert!(!overwrite_source.exists());
    assert_eq!(
        fs::read(overwrite_target.join("overwrite.txt")).expect("read"),
        b"new"
    );
}

#[test]
fn recursive_copy_overwrites_a_non_empty_directory() {
    let temp = TempDir::new("recursive");
    let boundary = temp.boundary();
    let source = temp.path().join("tree");
    fs::create_dir_all(source.join("nested")).expect("source tree");
    fs::write(source.join("a.txt"), b"new-a").expect("write");
    fs::write(source.join("nested/b.txt"), b"new-b").expect("write");

    let target = temp.path().join("dst");
    let existing = target.join("tree");
    fs::create_dir_all(existing.join("nested")).expect("existing tree");
    fs::write(existing.join("old.txt"), b"old").expect("write");
    fs::write(existing.join("nested/old.txt"), b"old").expect("write");

    let cancel = CancelToken::new();
    let outcome = ops::copy(
        &boundary,
        std::slice::from_ref(&source),
        &target,
        ConflictPolicy::Overwrite,
        &cancel,
    )
    .expect("copy");

    assert_eq!(outcome.files, 2);
    assert_eq!(outcome.dirs, 2);
    assert!(!existing.join("old.txt").exists());
    assert!(!existing.join("nested/old.txt").exists());
    assert_eq!(fs::read(existing.join("a.txt")).expect("read"), b"new-a");
    assert_eq!(
        fs::read(existing.join("nested/b.txt")).expect("read"),
        b"new-b"
    );
}

#[test]
fn directory_cannot_be_copied_or_moved_into_itself() {
    let temp = TempDir::new("self");
    let boundary = temp.boundary();
    let source = temp.path().join("src");
    fs::create_dir_all(source.join("inner")).expect("source tree");
    fs::write(source.join("keep.txt"), b"keep").expect("write source");
    let cancel = CancelToken::new();

    let result = ops::copy(
        &boundary,
        std::slice::from_ref(&source),
        &source,
        ConflictPolicy::Rename,
        &cancel,
    );
    assert!(matches!(result, Err(FsError::Io { .. })));
    assert!(source.join("keep.txt").exists());
    assert!(!source.join("src").exists());

    let result = ops::copy(
        &boundary,
        std::slice::from_ref(&source),
        source.join("inner"),
        ConflictPolicy::Overwrite,
        &cancel,
    );
    assert!(matches!(result, Err(FsError::Io { .. })));
    assert!(!source.join("inner").join("src").exists());

    let result = ops::move_entries(
        &boundary,
        std::slice::from_ref(&source),
        source.join("inner"),
        ConflictPolicy::Rename,
        &cancel,
    );
    assert!(matches!(result, Err(FsError::Io { .. })));
    assert!(source.join("keep.txt").exists());
}

#[test]
fn rename_refuses_to_overwrite_existing_target() {
    let temp = TempDir::new("rename");
    let boundary = temp.boundary();
    let source = temp.path().join("from.txt");
    let existing = temp.path().join("to.txt");
    fs::write(&source, b"source").expect("write source");
    fs::write(&existing, b"existing").expect("write target");

    let error = ops::rename(&boundary, &source, &existing).expect_err("rename must fail");
    match error {
        FsError::Io { message, .. } => assert!(message.contains("already exists")),
        other => panic!("unexpected error: {other:?}"),
    }
    assert_eq!(fs::read(&source).expect("read"), b"source");
    assert_eq!(fs::read(&existing).expect("read"), b"existing");
}

#[test]
fn operations_reject_paths_outside_the_sandbox() {
    let temp = TempDir::new("outside");
    let boundary = temp.boundary();
    let outside = temp.path().join("..").join("escape");

    assert!(matches!(
        ops::create_dir(&boundary, &outside),
        Err(FsError::OutsideSandbox { .. })
    ));
    assert!(matches!(
        ops::create_file(&boundary, &outside),
        Err(FsError::OutsideSandbox { .. })
    ));
    assert!(matches!(
        ops::write_text(&boundary, outside, "x"),
        Err(FsError::OutsideSandbox { .. })
    ));
}

#[test]
fn overwrite_preserves_destination_when_source_tree_escapes() {
    let temp = TempDir::new("overwrite-escape");
    let sandbox_root = temp.path().join("sandbox");
    let outside = temp.path().join("outside");
    fs::create_dir_all(&sandbox_root).expect("sandbox root");
    fs::create_dir_all(&outside).expect("outside");
    fs::write(outside.join("secret.txt"), b"secret").expect("secret");
    let boundary = Boundary::Sandbox(Sandbox::new(&sandbox_root).expect("sandbox"));

    let source = sandbox_root.join("tree");
    fs::create_dir(&source).expect("source tree");
    fs::write(source.join("new.txt"), b"new").expect("new file");
    if !support::link_dir(&source.join("escape"), &outside) {
        // Создание junction/симлинка недоступно в этом окружении.
        return;
    }

    let target = sandbox_root.join("dst");
    let existing = target.join("tree");
    fs::create_dir_all(&existing).expect("existing tree");
    fs::write(existing.join("old.txt"), b"old").expect("old file");

    let cancel = CancelToken::new();
    let result = ops::copy(
        &boundary,
        std::slice::from_ref(&source),
        &target,
        ConflictPolicy::Overwrite,
        &cancel,
    );

    assert!(matches!(result, Err(FsError::OutsideSandbox { .. })));
    assert_eq!(
        fs::read(existing.join("old.txt")).expect("read old"),
        b"old"
    );
    assert!(!existing.join("new.txt").exists());
}

#[test]
fn copy_does_not_follow_file_links_outside_the_sandbox() {
    let temp = TempDir::new("copy-link");
    let sandbox_root = temp.path().join("sandbox");
    let outside = temp.path().join("outside");
    fs::create_dir_all(&sandbox_root).expect("sandbox root");
    fs::create_dir_all(&outside).expect("outside");
    fs::write(outside.join("secret.txt"), b"secret").expect("secret");
    let boundary = Boundary::Sandbox(Sandbox::new(&sandbox_root).expect("sandbox"));

    let source = sandbox_root.join("tree");
    fs::create_dir(&source).expect("source tree");
    fs::write(source.join("new.txt"), b"new").expect("new file");
    if !support::link_file(&source.join("secret.txt"), &outside.join("secret.txt")) {
        // Создание симлинков в Windows требует режима разработчика.
        return;
    }

    let target = sandbox_root.join("dst");
    fs::create_dir(&target).expect("target");

    let cancel = CancelToken::new();
    let result = ops::copy(
        &boundary,
        std::slice::from_ref(&source),
        &target,
        ConflictPolicy::Rename,
        &cancel,
    );

    assert!(matches!(result, Err(FsError::OutsideSandbox { .. })));
    assert!(!target.join("tree").exists());
}
