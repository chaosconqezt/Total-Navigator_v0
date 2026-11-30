//! Запись атрибутов и дат на Windows: проверки на временном каталоге.

#![cfg(target_os = "windows")]

use std::fs;
use std::os::windows::fs::MetadataExt as _;
use std::time::{Duration, SystemTime};

use fm_core::attributes::{AttributePatch, FILE_ATTRIBUTE_HIDDEN, FILE_ATTRIBUTE_READONLY};
use fm_core::{CancelToken, JobProgress};
use fm_fs::Boundary;
use fm_fs::attributes::apply_attributes;
use fm_fs::ops::{OpContext, OpOutcome};

fn apply(patch: AttributePatch, path: &std::path::Path) -> OpOutcome {
    let cancel = CancelToken::new();
    let mut report = |_: JobProgress| {};
    let mut context = OpContext::new(&cancel, &mut report);
    apply_attributes(
        &Boundary::Unrestricted,
        &[path.to_path_buf()],
        &patch,
        &mut context,
    )
    .expect("apply attributes")
}

#[test]
fn attributes_and_dates_are_written_and_cleared() {
    let dir =
        std::env::temp_dir().join(format!("total-navigator-attributes-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).expect("temp dir");
    let file = dir.join("sample.txt");
    fs::write(&file, b"hello").expect("write file");

    let target = SystemTime::UNIX_EPOCH + Duration::from_secs(1_600_000_000);
    let outcome = apply(
        AttributePatch {
            set_mask: FILE_ATTRIBUTE_HIDDEN,
            modified: Some(target),
            created: Some(target),
            ..AttributePatch::default()
        },
        &file,
    );
    assert_eq!(outcome.items(), 1);

    let metadata = fs::symlink_metadata(&file).expect("metadata");
    assert_ne!(metadata.file_attributes() & FILE_ATTRIBUTE_HIDDEN, 0);
    let modified = metadata.modified().expect("modified");
    let delta = modified
        .duration_since(target)
        .or_else(|error| Ok::<_, std::time::SystemTimeError>(error.duration()))
        .expect("duration");
    assert!(delta < Duration::from_secs(2), "modified = {modified:?}");
    let created = metadata.created().expect("created");
    let delta = created
        .duration_since(target)
        .or_else(|error| Ok::<_, std::time::SystemTimeError>(error.duration()))
        .expect("duration");
    assert!(delta < Duration::from_secs(2), "created = {created:?}");

    apply(
        AttributePatch {
            set_mask: FILE_ATTRIBUTE_READONLY,
            clear_mask: FILE_ATTRIBUTE_HIDDEN,
            ..AttributePatch::default()
        },
        &file,
    );
    let metadata = fs::symlink_metadata(&file).expect("metadata");
    assert_eq!(metadata.file_attributes() & FILE_ATTRIBUTE_HIDDEN, 0);
    assert_ne!(metadata.file_attributes() & FILE_ATTRIBUTE_READONLY, 0);
    assert!(metadata.permissions().readonly());

    apply(
        AttributePatch {
            clear_mask: FILE_ATTRIBUTE_READONLY,
            ..AttributePatch::default()
        },
        &file,
    );
    assert!(
        !fs::symlink_metadata(&file)
            .expect("metadata")
            .permissions()
            .readonly()
    );

    let nested = dir.join("nested");
    fs::create_dir(&nested).expect("nested dir");
    apply(
        AttributePatch {
            set_mask: FILE_ATTRIBUTE_HIDDEN,
            ..AttributePatch::default()
        },
        &nested,
    );
    assert_ne!(
        fs::symlink_metadata(&nested)
            .expect("metadata")
            .file_attributes()
            & FILE_ATTRIBUTE_HIDDEN,
        0
    );
    apply(
        AttributePatch {
            clear_mask: FILE_ATTRIBUTE_HIDDEN,
            ..AttributePatch::default()
        },
        &nested,
    );

    fs::remove_dir_all(&dir).expect("cleanup");
}
