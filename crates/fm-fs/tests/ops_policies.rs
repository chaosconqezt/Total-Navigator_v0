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
fn copy_reports_nested_files_in_a_directory() {
    let temp = TempDir::new("copy-nested-progress");
    let boundary = temp.boundary();
    let source = temp.path().join("tree");
    fs::create_dir_all(source.join("sub")).expect("source tree");
    fs::write(source.join("a.txt"), b"aaa").expect("write a");
    fs::write(source.join("sub").join("b.txt"), b"bb").expect("write b");
    let target = temp.path().join("dst");
    fs::create_dir(&target).expect("target");

    let cancel = CancelToken::new();
    let mut reports = Vec::new();
    let mut report = |progress: JobProgress| reports.push(progress);
    let mut context = OpContext::new(&cancel, &mut report);
    ops::copy_with(
        &boundary,
        std::slice::from_ref(&source),
        &target,
        ConflictPolicy::Rename,
        &mut context,
    )
    .expect("copy");

    let last = reports.last().expect("progress");
    assert_eq!(last.items_total, Some(2));
    assert_eq!(last.items_done, 2);
    assert_eq!(last.bytes_total, Some(5));
    assert_eq!(last.bytes_done, 5);
    assert!(reports.iter().any(|progress| {
        progress
            .current
            .as_deref()
            .is_some_and(|path| path.ends_with("b.txt"))
    }));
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
fn rename_can_change_only_the_case_of_a_name() {
    let temp = TempDir::new("rename-case");
    let boundary = temp.boundary();
    let source = temp.path().join("readme.txt");
    fs::write(&source, b"data").expect("write");
    let target = temp.path().join("README.txt");

    ops::rename(&boundary, &source, &target).expect("rename");

    assert_eq!(fs::read(&target).expect("read"), b"data");
    let names: Vec<_> = fs::read_dir(temp.path())
        .expect("dir")
        .flatten()
        .map(|entry| entry.file_name())
        .collect();
    assert_eq!(names.len(), 1, "case rename must not leave a second entry");
}

#[test]
fn rename_moves_a_link_without_touching_its_target() {
    let temp = TempDir::new("rename-link");
    let boundary = temp.boundary();
    let target = temp.path().join("target.txt");
    fs::write(&target, b"data").expect("write target");
    let link = temp.path().join("link.txt");
    if !support::link_file(&link, &target) {
        return;
    }

    let renamed = temp.path().join("renamed.txt");
    ops::rename(&boundary, &link, &renamed).expect("rename link");

    let metadata = fs::symlink_metadata(&renamed).expect("link metadata");
    assert!(metadata.file_type().is_symlink());
    assert_eq!(fs::read(&target).expect("read target"), b"data");
}

#[test]
fn a_broken_link_can_be_renamed_and_inspected() {
    let temp = TempDir::new("rename-broken");
    let boundary = temp.boundary();
    let link = temp.path().join("broken.txt");
    if !support::link_file(&link, &temp.path().join("missing.txt")) {
        return;
    }

    let properties = fm_fs::read_properties(&boundary, &link).expect("properties");
    assert!(properties.is_symlink());

    let renamed = temp.path().join("still-broken.txt");
    ops::rename(&boundary, &link, &renamed).expect("rename broken link");
    assert!(fs::symlink_metadata(&renamed).is_ok());
    assert!(std::fs::metadata(&renamed).is_err());
}

#[test]
fn copying_a_tree_with_a_link_to_its_ancestor_finishes() {
    let temp = TempDir::new("copy-loop");
    let boundary = temp.boundary();
    let source = temp.path().join("tree");
    fs::create_dir(&source).expect("source");
    fs::write(source.join("keep.txt"), b"keep").expect("file");
    if !support::link_dir(&source.join("loop"), &source) {
        return;
    }

    let target = temp.path().join("dst");
    fs::create_dir(&target).expect("target");
    let cancel = CancelToken::new();
    let outcome = ops::copy(
        &boundary,
        std::slice::from_ref(&source),
        &target,
        ConflictPolicy::Rename,
        &cancel,
    )
    .expect("copy");

    assert_eq!(outcome.files, 1);
    assert!(target.join("tree").join("keep.txt").exists());
}

#[test]
fn saving_keeps_the_read_only_attribute() {
    let temp = TempDir::new("write-readonly");
    let boundary = temp.boundary();
    let file = temp.path().join("protected.txt");
    fs::write(&file, b"old").expect("write");

    let mut permissions = fs::metadata(&file).expect("metadata").permissions();
    permissions.set_readonly(true);
    fs::set_permissions(&file, permissions).expect("set readonly");

    ops::write_text(&boundary, &file, "new").expect("write text");
    assert_eq!(fs::read_to_string(&file).expect("read"), "new");
    assert!(
        fs::metadata(&file)
            .expect("metadata")
            .permissions()
            .readonly()
    );

    let mut permissions = fs::metadata(&file).expect("metadata").permissions();
    #[allow(clippy::permissions_set_readonly_false)]
    permissions.set_readonly(false);
    fs::set_permissions(&file, permissions).expect("clear readonly");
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
fn rename_many_applies_the_whole_plan() {
    let temp = TempDir::new("rename-many");
    let boundary = temp.boundary();
    let file = temp.path().join("a.txt");
    let folder = temp.path().join("old");
    fs::write(&file, b"data").expect("write file");
    fs::create_dir(&folder).expect("create folder");

    let plan = [
        (file.clone(), temp.path().join("b.txt")),
        (folder.clone(), temp.path().join("new")),
    ];
    let cancel = CancelToken::new();
    let mut reports = Vec::new();
    let mut report = |progress: JobProgress| reports.push(progress);
    let mut context = OpContext::new(&cancel, &mut report);
    let outcome = ops::rename_many(&boundary, &plan, &mut context).expect("rename");

    assert_eq!(outcome.files, 1);
    assert_eq!(outcome.dirs, 1);
    assert!(!file.exists());
    assert!(!folder.exists());
    assert_eq!(fs::read(temp.path().join("b.txt")).expect("read"), b"data");
    assert!(temp.path().join("new").is_dir());
    assert_eq!(reports.last().expect("progress").items_done, 2);
}

#[test]
fn rename_many_stops_on_a_taken_name() {
    let temp = TempDir::new("rename-many-taken");
    let boundary = temp.boundary();
    let first = temp.path().join("first.txt");
    let second = temp.path().join("second.txt");
    fs::write(&first, b"1").expect("write first");
    fs::write(&second, b"2").expect("write second");
    fs::write(temp.path().join("taken.txt"), b"x").expect("write taken");

    let plan = [
        (first.clone(), temp.path().join("renamed.txt")),
        (second.clone(), temp.path().join("taken.txt")),
    ];
    let cancel = CancelToken::new();
    let mut report = |_| {};
    let mut context = OpContext::new(&cancel, &mut report);
    let result = ops::rename_many(&boundary, &plan, &mut context);

    assert!(result.is_err());
    // Первая пара уже применена, вторая остановила операцию.
    assert!(!first.exists());
    assert!(temp.path().join("renamed.txt").exists());
    assert!(second.exists());
    assert_eq!(fs::read(temp.path().join("taken.txt")).expect("read"), b"x");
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
fn copy_preserves_links_instead_of_escaping_the_sandbox() {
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
    let outcome = ops::copy(
        &boundary,
        std::slice::from_ref(&source),
        &target,
        ConflictPolicy::Overwrite,
        &cancel,
    )
    .expect("copy must not follow the link out of the sandbox");

    assert!(!existing.join("old.txt").exists());
    assert_eq!(
        fs::read(existing.join("new.txt")).expect("read new"),
        b"new"
    );
    // Ссылка либо пересоздана ссылкой, либо пропущена: в любом случае её
    // цель не скопирована как обычный каталог.
    assert!(!existing.join("escape").join("secret.txt").exists());
    assert_eq!(outcome.files + outcome.skipped, 2);
}

#[test]
fn copy_preserves_file_links_outside_the_sandbox() {
    let temp = TempDir::new("copy-link");
    let sandbox_root = temp.path().join("sandbox");
    let outside = temp.path().join("outside");
    fs::create_dir_all(&sandbox_root).expect("sandbox root");
    fs::create_dir_all(&outside).expect("outside");
    let secret = outside.join("secret.txt");
    fs::write(&secret, b"secret").expect("secret");
    let boundary = Boundary::Sandbox(Sandbox::new(&sandbox_root).expect("sandbox"));

    let source = sandbox_root.join("tree");
    fs::create_dir(&source).expect("source tree");
    fs::write(source.join("new.txt"), b"new").expect("new file");
    let link = source.join("secret.txt");
    if !support::link_file(&link, &secret) {
        // Создание симлинков в Windows требует режима разработчика.
        return;
    }

    let target = sandbox_root.join("dst");
    fs::create_dir(&target).expect("target");

    let cancel = CancelToken::new();
    let outcome = ops::copy(
        &boundary,
        std::slice::from_ref(&source),
        &target,
        ConflictPolicy::Rename,
        &cancel,
    )
    .expect("copy");

    let copied = target.join("tree").join("secret.txt");
    assert_eq!(outcome.skipped, 0);
    let metadata = fs::symlink_metadata(&copied).expect("copied link");
    assert!(metadata.file_type().is_symlink());
    assert_eq!(
        fs::read_link(&copied).expect("link target"),
        secret.canonicalize().expect("canonical secret")
    );
}

#[test]
fn copying_a_tree_with_a_broken_link_finishes() {
    let temp = TempDir::new("copy-broken-link");
    let boundary = temp.boundary();
    let source = temp.path().join("tree");
    fs::create_dir(&source).expect("source tree");
    fs::write(source.join("keep.txt"), b"keep").expect("keep");
    if !support::link_file(&source.join("broken.txt"), &temp.path().join("missing.txt")) {
        return;
    }

    let target = temp.path().join("dst");
    fs::create_dir(&target).expect("target");
    let cancel = CancelToken::new();
    let outcome = ops::copy(
        &boundary,
        std::slice::from_ref(&source),
        &target,
        ConflictPolicy::Rename,
        &cancel,
    )
    .expect("a broken link must not abort the tree copy");

    assert!(target.join("tree").join("keep.txt").exists());
    // Обмер и копия видят два элемента: файл и ссылку. Ссылка либо
    // пересоздана, либо пропущена, но операция дошла до конца.
    assert_eq!(outcome.files + outcome.skipped, 2);
    let copied = target.join("tree").join("broken.txt");
    if fs::symlink_metadata(&copied).is_ok() {
        assert!(fs::metadata(&copied).is_err());
        assert_eq!(outcome.skipped, 0);
    } else {
        assert_eq!(outcome.skipped, 1);
    }
}

#[test]
fn linked_diamond_is_not_expanded_and_progress_stays_consistent() {
    let temp = TempDir::new("copy-diamond");
    let boundary = temp.boundary();
    let source = temp.path().join("tree");
    fs::create_dir_all(source.join("data")).expect("source tree");
    fs::write(source.join("data").join("real.txt"), b"data").expect("real");
    if !support::link_dir(&source.join("a"), &source.join("data"))
        || !support::link_dir(&source.join("b"), &source.join("a"))
    {
        return;
    }

    let target = temp.path().join("dst");
    fs::create_dir(&target).expect("target");
    let cancel = CancelToken::new();
    let mut reports = Vec::new();
    let mut report = |progress: JobProgress| reports.push(progress);
    let mut context = OpContext::new(&cancel, &mut report);
    let outcome = ops::copy_with(
        &boundary,
        std::slice::from_ref(&source),
        &target,
        ConflictPolicy::Rename,
        &mut context,
    )
    .expect("copy");

    assert_eq!(outcome.files, 1, "only the real file is copied");
    assert!(target.join("tree").join("data").join("real.txt").exists());
    let last = reports.last().expect("progress");
    assert!(last.items_done <= last.items_total.expect("total"));
}
