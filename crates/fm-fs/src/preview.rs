//! Чтение файла для просмотрщика: текст, изображения и большие файлы.
//!
//! Просмотр не угадывает формат по расширению и не поднимает гигабайты в
//! память. Сначала читается сигнатура: изображение отдаётся в `img()` путём,
//! а текст до `PREVIEW_LIMIT` держится буфером. Всё, что больше, открывается
//! как [`PagedFile`] и читается страницами.

use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use crate::boundary::Boundary;
use crate::error::FsError;
use crate::paged::PagedFile;
use crate::textfile::{TextEncoding, decode_file_bytes, detect_encoding};

/// Порог, до которого текст держим в памяти целиком.
pub const PREVIEW_LIMIT: u64 = 2 * 1024 * 1024;

/// Предел для редактора: 8 МиБ.
pub const EDIT_LIMIT: u64 = 8 * 1024 * 1024;

/// Сколько байт достаточно, чтобы определить формат по сигнатуре.
const IMAGE_HEADER_LIMIT: usize = 4096;

/// Сколько байт читаем у большого файла для определения кодировки.
const PROBE_BYTES: u64 = 256 * 1024;

/// Текст, который целиком помещается в буфер.
#[derive(Clone, Debug)]
pub struct BufferedText {
    pub lines: Arc<Vec<String>>,
}

/// Как именно открыт файл.
#[derive(Clone, Debug)]
pub enum PreviewFile {
    /// Изображение; путь уже канонизирован и проверен границей.
    Image,
    Buffered(BufferedText),
    Paged(PagedFile),
}

/// Файл, подготовленный для просмотрщика.
#[derive(Clone, Debug)]
pub struct OpenedPreview {
    pub path: PathBuf,
    pub size: u64,
    pub encoding: Option<TextEncoding>,
    /// В файле есть NUL-байты: показываем текст, но UI помечает файл двоичным.
    pub binary: bool,
    pub content: PreviewFile,
}

/// Открывает файл для F3.
///
/// Путь канонизируется через [`Boundary`]: симлинк внутри песочницы не должен
/// открывать файл за её пределами. Сигнатура изображения проверяется по первым
/// байтам, поэтому картинка с неверным расширением всё равно откроется как
/// картинка, а текстовый файл с именем `.png` — как текст.
pub fn open_preview(
    boundary: &Boundary,
    path: impl AsRef<Path>,
    limit: u64,
) -> Result<OpenedPreview, FsError> {
    let path = boundary.existing(path)?;
    let metadata = std::fs::metadata(&path).map_err(|error| FsError::io(&path, &error))?;
    if metadata.is_dir() {
        return Err(FsError::NotADirectory(path));
    }

    let size = metadata.len();
    let mut file = std::fs::File::open(&path).map_err(|error| FsError::io(&path, &error))?;
    let probe_limit = if size <= limit {
        size
    } else {
        PROBE_BYTES.min(size)
    };

    let mut header = Vec::with_capacity(probe_limit.min(IMAGE_HEADER_LIMIT as u64) as usize);
    std::io::Read::by_ref(&mut file)
        .take(probe_limit)
        .read_to_end(&mut header)
        .map_err(|error| FsError::io(&path, &error))?;

    if is_image(&header) {
        return Ok(OpenedPreview {
            path,
            size,
            encoding: None,
            binary: false,
            content: PreviewFile::Image,
        });
    }

    // Проба большого UTF-8 файла может оборваться на середине символа.
    // Для определения кодировки отбрасываем неполный хвост, иначе валидный
    // UTF-8 будет ошибочно принят за legacy-кодировку.
    let encoding_probe = utf8_probe(&header);
    let encoding = detect_encoding(encoding_probe);
    let binary = is_binary(&header, encoding);

    if size <= limit {
        let text = decode_file_bytes(&header, encoding);
        let lines: Vec<String> = text.lines().map(str::to_string).collect();
        return Ok(OpenedPreview {
            path,
            size,
            encoding: Some(encoding),
            binary,
            content: PreviewFile::Buffered(BufferedText {
                lines: Arc::new(lines),
            }),
        });
    }

    Ok(OpenedPreview {
        path: path.clone(),
        size,
        encoding: Some(encoding),
        binary,
        content: PreviewFile::Paged(PagedFile::new(path, size, encoding)),
    })
}

/// Проверяет сигнатуру изображения, не читая файл целиком.
///
/// Синхронная операция для фоновых задач: в UI-потоке не вызывать.
pub fn probe_image(path: impl AsRef<Path>) -> bool {
    let Ok(file) = std::fs::File::open(path) else {
        return false;
    };
    let mut reader = std::io::Read::take(file, IMAGE_HEADER_LIMIT as u64);
    let mut header = Vec::with_capacity(IMAGE_HEADER_LIMIT);
    reader.read_to_end(&mut header).is_ok() && is_image(&header)
}

/// Формат изображения по сигнатуре. Не полагаемся на расширение файла.
pub fn is_image(bytes: &[u8]) -> bool {
    const PNG: &[u8] = b"\x89PNG\r\n\x1a\n";

    if bytes.starts_with(PNG)
        || bytes.starts_with(&[0xFF, 0xD8, 0xFF])
        || bytes.starts_with(b"GIF87a")
        || bytes.starts_with(b"GIF89a")
        || bytes.starts_with(b"II*\0")
        || bytes.starts_with(b"MM\0*")
        || bytes.starts_with(b"qoif")
        || bytes.starts_with(b"8BPS")
        || bytes.starts_with(b"DDS ")
        || bytes.starts_with(&[0x00, 0x00, 0x01, 0x00])
        || bytes.starts_with(&[0x00, 0x00, 0x02, 0x00])
    {
        return true;
    }

    if bytes.len() >= 12 && bytes.starts_with(b"RIFF") && &bytes[8..12] == b"WEBP" {
        return true;
    }

    // BMP: одной сигнатуры `BM` мало — под неё подходит любой текст,
    // начинающийся с этих букв. Проверяем зарезервированные нули и смещение
    // пиксельных данных из заголовка.
    if bytes.len() >= 14 && bytes.starts_with(b"BM") {
        let reserved_zero = bytes[6..10].iter().all(|byte| *byte == 0);
        let data_offset = u32::from_le_bytes([bytes[10], bytes[11], bytes[12], bytes[13]]);
        return reserved_zero && data_offset >= 14;
    }

    is_svg(bytes)
}

fn is_svg(bytes: &[u8]) -> bool {
    let text = String::from_utf8_lossy(bytes);
    let mut text = text.trim_start_matches('\u{feff}').trim_start();

    // Пропускаем пролог XML, комментарии и DOCTYPE: корневым элементом
    // должен быть `<svg>`, а не любой XML, внутри которого он встретился.
    loop {
        if text.starts_with("<?") {
            let Some(end) = text.find("?>") else {
                return false;
            };
            text = text[end + 2..].trim_start();
        } else if text.starts_with("<!--") {
            let Some(end) = text.find("-->") else {
                return false;
            };
            text = text[end + 3..].trim_start();
        } else if text.starts_with("<!DOCTYPE") {
            let Some(end) = text.find('>') else {
                return false;
            };
            text = text[end + 1..].trim_start();
        } else {
            break;
        }
    }

    text.starts_with("<svg")
}

fn is_binary(bytes: &[u8], encoding: TextEncoding) -> bool {
    if encoding.is_utf16() {
        return false;
    }
    bytes.iter().take(64 * 1024).any(|byte| *byte == 0)
}

/// Отбрасывает неполный UTF-8 хвост пробы, если всё предыдущее — валидный
/// UTF-8. Для настоящих legacy-байтов возвращает пробу целиком.
fn utf8_probe(bytes: &[u8]) -> &[u8] {
    match std::str::from_utf8(bytes) {
        Ok(_) => bytes,
        Err(error) if error.error_len().is_none() => &bytes[..error.valid_up_to()],
        Err(_) => bytes,
    }
}

#[cfg(test)]
mod tests {
    use super::{is_image, utf8_probe};

    #[test]
    fn utf8_probe_truncates_only_an_incomplete_tail() {
        let mut bytes = vec![b'a'; 10];
        bytes.extend_from_slice(&[0xD0]);
        assert_eq!(utf8_probe(&bytes), &bytes[..10]);

        assert_eq!(utf8_probe(b"plain text"), b"plain text");
        assert_eq!(utf8_probe(&[0xFF, 0xFE, 0x00]), &[0xFF, 0xFE, 0x00]);
    }

    #[test]
    fn detects_common_image_signatures() {
        assert!(is_image(b"\x89PNG\r\n\x1a\nrest"));
        assert!(is_image(b"\xFF\xD8\xFFrest"));
        assert!(is_image(b"GIF89arest"));
        assert!(is_image(b"RIFF\0\0\0\0WEBPrest"));
        assert!(is_image(b"II*\0rest"));
        assert!(is_image(b"MM\0*rest"));
        assert!(is_image(b"\0\0\x01\0rest"));
        assert!(is_image(b"qoifrest"));
        assert!(is_image(b"BM\x0e\0\0\0\0\0\0\0\x0e\0\0\0"));
        assert!(is_image(
            b"  <svg xmlns=\"http://www.w3.org/2000/svg\"></svg>"
        ));
        assert!(is_image(b"<?xml version=\"1.0\"?><svg></svg>"));
    }

    #[test]
    fn does_not_mistake_text_for_an_image() {
        assert!(!is_image(b"plain text"));
        assert!(!is_image(b"BM plain text that is not a bitmap"));
        assert!(!is_image(b"<?xml version=\"1.0\"?><root></root>"));
        assert!(!is_image(b""));
    }
}
