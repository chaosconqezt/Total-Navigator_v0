//! Чтение и запись текста с определением кодировки и концов строк.
//!
//! Редактор не должен молча портить файл: кодировка определяется по BOM,
//! валидному UTF-8 или статистике `chardetng`, а запись идёт обратно в той
//! же кодировке. Переводы строк внутри буфера всегда `\n`, целевой EOL
//! восстанавливается при сохранении.

use std::io::Read;
use std::path::Path;
use std::time::SystemTime;

use encoding_rs::Encoding;

use crate::boundary::Boundary;
use crate::error::FsError;

/// Поддерживаемые кодировки: BOM-варианты UTF и распространённые однобайтовые
/// наборы. Список же служит ручным переопределением в редакторе.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum TextEncoding {
    Utf8,
    Utf8Bom,
    Utf16Le,
    Utf16Be,
    Windows1251,
    Windows1252,
    Ibm866,
    Koi8R,
    Iso8859_5,
    ShiftJis,
    Gbk,
    Big5,
    EucKr,
}

impl TextEncoding {
    /// Все варианты в порядке показа в выпадающем списке.
    pub const ALL: [Self; 13] = [
        Self::Utf8,
        Self::Utf8Bom,
        Self::Utf16Le,
        Self::Utf16Be,
        Self::Windows1251,
        Self::Windows1252,
        Self::Ibm866,
        Self::Koi8R,
        Self::Iso8859_5,
        Self::ShiftJis,
        Self::Gbk,
        Self::Big5,
        Self::EucKr,
    ];

    /// Стабильное техническое имя кодировки.
    pub fn label(self) -> &'static str {
        match self {
            Self::Utf8 => "UTF-8",
            Self::Utf8Bom => "UTF-8 BOM",
            Self::Utf16Le => "UTF-16 LE",
            Self::Utf16Be => "UTF-16 BE",
            Self::Windows1251 => "Windows-1251",
            Self::Windows1252 => "Windows-1252",
            Self::Ibm866 => "IBM866",
            Self::Koi8R => "KOI8-R",
            Self::Iso8859_5 => "ISO-8859-5",
            Self::ShiftJis => "Shift_JIS",
            Self::Gbk => "GBK",
            Self::Big5 => "Big5",
            Self::EucKr => "EUC-KR",
        }
    }

    /// Кодировка по имени из выпадающего списка.
    pub fn from_label(label: &str) -> Option<Self> {
        Self::ALL
            .into_iter()
            .find(|encoding| encoding.label() == label)
    }

    /// UTF-16 хранит перевод строки двумя байтами.
    pub(crate) fn is_utf16(self) -> bool {
        matches!(self, Self::Utf16Le | Self::Utf16Be)
    }

    fn codec(self) -> Option<&'static Encoding> {
        match self {
            Self::Utf8 | Self::Utf8Bom | Self::Utf16Le | Self::Utf16Be => None,
            Self::Windows1251 => Some(encoding_rs::WINDOWS_1251),
            Self::Windows1252 => Some(encoding_rs::WINDOWS_1252),
            Self::Ibm866 => Some(encoding_rs::IBM866),
            Self::Koi8R => Some(encoding_rs::KOI8_R),
            Self::Iso8859_5 => Some(encoding_rs::ISO_8859_5),
            Self::ShiftJis => Some(encoding_rs::SHIFT_JIS),
            Self::Gbk => Some(encoding_rs::GBK),
            Self::Big5 => Some(encoding_rs::BIG5),
            Self::EucKr => Some(encoding_rs::EUC_KR),
        }
    }
}

/// Концы строк файла.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LineEnding {
    Lf,
    Crlf,
}

impl LineEnding {
    pub const ALL: [Self; 2] = [Self::Lf, Self::Crlf];

    /// Подпись для выпадающего списка.
    pub fn label(self) -> &'static str {
        match self {
            Self::Lf => "LF",
            Self::Crlf => "CRLF",
        }
    }

    /// EOL по подписи.
    pub fn from_label(label: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|ending| ending.label() == label)
    }

    /// Преобладающий EOL в уже декодированном тексте.
    pub fn detect(text: &str) -> Self {
        let crlf = text.matches("\r\n").count();
        let lf = text.matches('\n').count();
        if crlf > 0 && crlf >= lf.saturating_sub(crlf) {
            Self::Crlf
        } else {
            Self::Lf
        }
    }

    /// Приводит `\n` буфера к выбранному EOL.
    pub fn apply(self, text: &str) -> String {
        let normalized = normalize_newlines(text);
        match self {
            Self::Lf => normalized,
            Self::Crlf => normalized.replace('\n', "\r\n"),
        }
    }
}

/// Снимок метаданных файла для обнаружения внешних изменений.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FileStamp {
    pub len: u64,
    pub modified: Option<SystemTime>,
}

/// Файл, прочитанный для редактора.
#[derive(Debug)]
pub struct TextFile {
    /// Текст с `\n` в качестве перевода строки.
    pub text: String,
    /// Определённая или выбранная кодировка.
    pub encoding: TextEncoding,
    /// EOL, который будет восстановлен при сохранении.
    pub line_ending: LineEnding,
    /// Исходные байты целиком: повторное декодирование при смене кодировки.
    pub bytes: Vec<u8>,
    pub stamp: FileStamp,
    /// Хэш прочитанных байтов: ловит правку того же размера в пределах тика mtime.
    pub hash: u64,
    pub size: u64,
    pub truncated: bool,
}

/// Результат успешной записи.
#[derive(Debug)]
pub struct WrittenText {
    pub stamp: FileStamp,
    /// Хэш записанных байтов.
    pub hash: u64,
    pub bytes: Vec<u8>,
}

/// Читает текстовый файл и определяет его кодировку.
pub fn read_text_file(
    boundary: &Boundary,
    path: impl AsRef<Path>,
    limit: u64,
) -> Result<TextFile, FsError> {
    let path = boundary.existing(path)?;
    let metadata = std::fs::metadata(&path).map_err(|error| FsError::io(&path, &error))?;
    if metadata.is_dir() {
        return Err(FsError::NotADirectory(path));
    }

    let file = std::fs::File::open(&path).map_err(|error| FsError::io(&path, &error))?;
    let mut bytes = Vec::new();
    file.take(limit)
        .read_to_end(&mut bytes)
        .map_err(|error| FsError::io(&path, &error))?;

    let truncated = metadata.len() > limit;
    let encoding = detect_encoding(&bytes);
    if is_binary(&bytes, encoding) {
        return Err(FsError::NotText(path));
    }

    let decoded = decode_bytes(&bytes, encoding);
    Ok(TextFile {
        text: normalize_newlines(&decoded),
        encoding,
        line_ending: LineEnding::detect(&decoded),
        hash: hash_bytes(&bytes),
        bytes,
        stamp: stamp_of(&metadata),
        size: metadata.len(),
        truncated,
    })
}

/// Записывает текст в существующий файл атомарно.
pub fn write_text_file(
    boundary: &Boundary,
    path: impl AsRef<Path>,
    text: &str,
    encoding: TextEncoding,
    line_ending: LineEnding,
) -> Result<WrittenText, FsError> {
    let path = boundary.existing(path)?;
    let bytes = encode_text(text, encoding, line_ending).ok_or_else(|| FsError::Io {
        path: path.clone(),
        message: format!("cannot encode text as {}", encoding.label()),
    })?;

    crate::ops::write_bytes_at(&path, &bytes)?;

    let metadata = std::fs::metadata(&path).map_err(|error| FsError::io(&path, &error))?;
    Ok(WrittenText {
        stamp: stamp_of(&metadata),
        hash: hash_bytes(&bytes),
        bytes,
    })
}

/// Хэш текущего содержимого файла для сверки перед перезаписью.
///
/// `FileStamp` состоит из длины и mtime, а на FAT32 и части сетевых ФС
/// гранулярность mtime — секунды. Правка того же размера внутри такого тика
/// даёт равный stamp, поэтому перед записью дополнительно сверяется хэш.
/// Читать файл целиком имеет смысл только после совпадения метаданных:
/// при другой длине конфликт уже виден без чтения.
pub fn file_content_hash(boundary: &Boundary, path: impl AsRef<Path>) -> Result<u64, FsError> {
    let path = boundary.existing(path)?;
    let metadata = std::fs::metadata(&path).map_err(|error| FsError::io(&path, &error))?;
    if metadata.is_dir() {
        return Err(FsError::NotADirectory(path));
    }
    let bytes = std::fs::read(&path).map_err(|error| FsError::io(&path, &error))?;
    Ok(hash_bytes(&bytes))
}

/// Метаданные файла для проверки перед перезаписью.
pub fn file_stamp(boundary: &Boundary, path: impl AsRef<Path>) -> Result<FileStamp, FsError> {
    let path = boundary.existing(path)?;
    let metadata = std::fs::metadata(&path).map_err(|error| FsError::io(&path, &error))?;
    if metadata.is_dir() {
        return Err(FsError::NotADirectory(path));
    }
    Ok(stamp_of(&metadata))
}

/// Декодирует байты выбранной кодировкой и нормализует EOL.
pub fn decode_file_bytes(bytes: &[u8], encoding: TextEncoding) -> String {
    normalize_newlines(&decode_bytes(bytes, encoding))
}

/// Определяет кодировку по BOM, валидному UTF-8 или статистике.
pub fn detect_encoding(bytes: &[u8]) -> TextEncoding {
    if bytes.starts_with(&[0xEF, 0xBB, 0xBF]) {
        return TextEncoding::Utf8Bom;
    }
    if bytes.starts_with(&[0xFF, 0xFE]) {
        return TextEncoding::Utf16Le;
    }
    if bytes.starts_with(&[0xFE, 0xFF]) {
        return TextEncoding::Utf16Be;
    }
    if std::str::from_utf8(bytes).is_ok() {
        return TextEncoding::Utf8;
    }

    let mut detector = chardetng::EncodingDetector::new();
    detector.feed(bytes, true);
    let guessed = detector.guess(None, true);
    match guessed.name() {
        "UTF-8" => TextEncoding::Utf8,
        "windows-1251" => TextEncoding::Windows1251,
        "windows-1252" => TextEncoding::Windows1252,
        "IBM866" => TextEncoding::Ibm866,
        "KOI8-R" => TextEncoding::Koi8R,
        "ISO-8859-5" => TextEncoding::Iso8859_5,
        "Shift_JIS" => TextEncoding::ShiftJis,
        "GBK" => TextEncoding::Gbk,
        "Big5" => TextEncoding::Big5,
        "EUC-KR" => TextEncoding::EucKr,
        _ => TextEncoding::Windows1252,
    }
}

fn is_binary(bytes: &[u8], encoding: TextEncoding) -> bool {
    if matches!(encoding, TextEncoding::Utf16Le | TextEncoding::Utf16Be) {
        return false;
    }
    bytes.iter().take(64 * 1024).any(|byte| *byte == 0)
}

fn decode_bytes(bytes: &[u8], encoding: TextEncoding) -> String {
    match encoding {
        TextEncoding::Utf8 => String::from_utf8_lossy(bytes).into_owned(),
        TextEncoding::Utf8Bom => {
            String::from_utf8_lossy(bytes.strip_prefix(&[0xEF, 0xBB, 0xBF]).unwrap_or(bytes))
                .into_owned()
        }
        TextEncoding::Utf16Le => decode_utf16(bytes, true),
        TextEncoding::Utf16Be => decode_utf16(bytes, false),
        other => other
            .codec()
            .map(|codec| codec.decode_without_bom_handling(bytes).0.into_owned())
            .unwrap_or_default(),
    }
}

fn decode_utf16(bytes: &[u8], little_endian: bool) -> String {
    let (chunks, _) = bytes.as_chunks::<2>();
    let mut units: Vec<u16> = chunks
        .iter()
        .map(|chunk| {
            if little_endian {
                u16::from_le_bytes([chunk[0], chunk[1]])
            } else {
                u16::from_be_bytes([chunk[0], chunk[1]])
            }
        })
        .collect();
    if units.first() == Some(&0xFEFF) {
        units.remove(0);
    }
    String::from_utf16_lossy(&units)
}

fn encode_text(text: &str, encoding: TextEncoding, line_ending: LineEnding) -> Option<Vec<u8>> {
    let text = line_ending.apply(text);
    match encoding {
        TextEncoding::Utf8 => Some(text.into_bytes()),
        TextEncoding::Utf8Bom => {
            let mut bytes = Vec::with_capacity(3 + text.len());
            bytes.extend_from_slice(&[0xEF, 0xBB, 0xBF]);
            bytes.extend_from_slice(text.as_bytes());
            Some(bytes)
        }
        TextEncoding::Utf16Le | TextEncoding::Utf16Be => {
            let little_endian = encoding == TextEncoding::Utf16Le;
            let mut bytes = Vec::with_capacity(2 + text.len() * 2);
            bytes.extend_from_slice(if little_endian {
                &[0xFF, 0xFE]
            } else {
                &[0xFE, 0xFF]
            });
            for unit in text.encode_utf16() {
                let encoded = if little_endian {
                    unit.to_le_bytes()
                } else {
                    unit.to_be_bytes()
                };
                bytes.extend_from_slice(&encoded);
            }
            Some(bytes)
        }
        other => {
            let codec = other.codec()?;
            let (encoded, _, had_errors) = codec.encode(&text);
            (!had_errors).then(|| encoded.into_owned())
        }
    }
}

fn normalize_newlines(text: &str) -> String {
    if !text.contains('\r') {
        return text.to_string();
    }
    text.replace("\r\n", "\n").replace('\r', "\n")
}

pub(crate) fn stamp_of(metadata: &std::fs::Metadata) -> FileStamp {
    FileStamp {
        len: metadata.len(),
        modified: metadata.modified().ok(),
    }
}

/// FNV-1a: быстрый хэш содержимого для обнаружения правки того же размера.
/// Криптостойкость здесь не нужна; важно лишь увидеть разные байты.
fn hash_bytes(bytes: &[u8]) -> u64 {
    const OFFSET: u64 = 0xcbf2_9ce4_8422_2325;
    const PRIME: u64 = 0x0000_0100_0000_01b3;
    let mut hash = OFFSET;
    for byte in bytes {
        hash ^= u64::from(*byte);
        hash = hash.wrapping_mul(PRIME);
    }
    hash
}
