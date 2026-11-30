//! Пакетная запись атрибутов и дат.
//!
//! Операция синхронная и рассчитана на фоновый исполнитель GPUI; отмена и
//! прогресс идут через общий [`OpContext`]. Ошибка одного элемента не
//! останавливает пачку: он попадает в `skipped`, как в copy/move.

use std::path::{Path, PathBuf};

use fm_core::attributes::AttributePatch;

use crate::boundary::Boundary;
use crate::error::FsError;
use crate::ops::{OpContext, OpOutcome};
use crate::properties::attributes;

/// Записывает атрибуты и даты для каждого пути.
pub fn apply_attributes(
    boundary: &Boundary,
    paths: &[PathBuf],
    patch: &AttributePatch,
    context: &mut OpContext<'_>,
) -> Result<OpOutcome, FsError> {
    context.set_total(paths.len());
    let mut outcome = OpOutcome::default();

    for path in paths {
        context.check()?;
        context.begin_item(path);
        match apply_one(boundary, path, patch) {
            Ok(is_dir) => {
                if is_dir {
                    outcome.dirs += 1;
                } else {
                    outcome.files += 1;
                }
            }
            Err(error @ FsError::Canceled) => return Err(error),
            Err(error @ FsError::OutsideSandbox { .. }) => return Err(error),
            Err(_) => outcome.skipped += 1,
        }
        context.advance(1, 0);
    }

    Ok(outcome)
}

fn apply_one(boundary: &Boundary, path: &Path, patch: &AttributePatch) -> Result<bool, FsError> {
    let path = boundary.entry(path)?;
    let metadata = std::fs::symlink_metadata(&path).map_err(|error| FsError::io(&path, &error))?;
    let is_dir = metadata.is_dir();

    // Путь-ориентированный `SetFileAttributesW` может уйти по ссылке за
    // границу песочницы. Ссылки и junction не трогаем: это отдельная задача
    // с дескриптором, открытым через `FILE_FLAG_OPEN_REPARSE_POINT`.
    if crate::platform::is_link(&metadata) {
        return Err(FsError::Io {
            path: path.to_path_buf(),
            message: "attributes of links are skipped".to_string(),
        });
    }

    // Сначала времена: установленный read-only может закрыть доступ к
    // дескриптору с FILE_WRITE_ATTRIBUTES на некоторых носителях.
    if patch.created.is_some() || patch.modified.is_some() {
        crate::platform::set_file_times(&path, patch.created, patch.modified)?;
    }

    if patch.set_mask != 0 || patch.clear_mask != 0 {
        let current = attributes(&metadata).unwrap_or(0);
        let next = patch.apply(current);
        if next != current {
            crate::platform::set_file_attributes(&path, next)?;
        }
    }

    Ok(is_dir)
}
