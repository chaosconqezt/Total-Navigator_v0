//! Чтение текста для просмотрщика.

use std::io::Read;
use std::path::Path;

use crate::boundary::Boundary;
use crate::error::FsError;

/// Предел чтения по умолчанию: 2 МиБ.
pub const PREVIEW_LIMIT: u64 = 2 * 1024 * 1024;

/// Предел для редактора: 8 МиБ.
pub const EDIT_LIMIT: u64 = 8 * 1024 * 1024;

/// Текст, прочитанный для просмотра.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TextPreview {
    pub text: String,
    pub truncated: bool,
    pub size: u64,
}

/// Читает начало файла как текст; не-UTF-8 байты заменяются.
///
/// Просмотр не должен тянуть гигабайты в память, поэтому читается не больше
/// `limit` байт, а `truncated` говорит UI, что файл показан не целиком.
///
/// Путь канонизируется через [`Boundary`]: симлинк внутри песочницы не должен
/// открывать файл за её пределами.
pub fn read_text_preview(
    boundary: &Boundary,
    path: impl AsRef<Path>,
    limit: u64,
) -> Result<TextPreview, FsError> {
    let path = boundary.existing(path)?;
    let metadata = std::fs::metadata(&path).map_err(|error| FsError::io(&path, &error))?;
    if metadata.is_dir() {
        return Err(FsError::NotADirectory(path));
    }

    let file = std::fs::File::open(&path).map_err(|error| FsError::io(&path, &error))?;
    let mut buffer = Vec::new();
    file.take(limit)
        .read_to_end(&mut buffer)
        .map_err(|error| FsError::io(&path, &error))?;

    Ok(TextPreview {
        text: String::from_utf8_lossy(&buffer).into_owned(),
        truncated: metadata.len() > limit,
        size: metadata.len(),
    })
}
