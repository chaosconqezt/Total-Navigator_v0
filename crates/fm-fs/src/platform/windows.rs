//! Windows-реализация платформенного слоя.

use std::os::windows::ffi::OsStrExt as _;
use std::os::windows::fs::OpenOptionsExt as _;
use std::os::windows::io::AsRawHandle as _;
use std::path::Path;
use std::time::SystemTime;

use windows_sys::Win32::Foundation::{FILETIME, HANDLE};
use windows_sys::Win32::Storage::FileSystem::{
    FILE_FLAG_BACKUP_SEMANTICS, FILE_FLAG_OPEN_REPARSE_POINT, FILE_WRITE_ATTRIBUTES,
    SetFileAttributesW, SetFileTime,
};

use crate::error::FsError;

/// Сто лет между 1601-01-01 и 1970-01-01 в секундах.
const WINDOWS_EPOCH_OFFSET_SECONDS: i128 = 11_644_473_600;
const TICKS_PER_SECOND: i128 = 10_000_000;

/// Атрибуты, которые Windows не даёт менять: каталог, ссылка, сжатие и т.п.
/// Передавать их в `SetFileAttributesW` нельзя, даже если они уже стоят.
const UNSETTABLE_ATTRIBUTES: u32 = 0x10 // DIRECTORY
    | 0x200 // SPARSE_FILE
    | 0x400 // REPARSE_POINT
    | 0x800 // COMPRESSED
    | 0x4000; // ENCRYPTED

/// Устанавливает полный набор атрибутов Windows.
pub fn set_file_attributes(path: &Path, attributes: u32) -> Result<(), FsError> {
    let wide = wide_path(path);
    let attributes = attributes & !UNSETTABLE_ATTRIBUTES;
    // SAFETY: `wide` — корректная NUL-терминированная строка, живёт до конца вызова.
    let ok = unsafe { SetFileAttributesW(wide.as_ptr(), attributes) };
    if ok == 0 {
        let error = std::io::Error::last_os_error();
        Err(FsError::io(path, &error))
    } else {
        Ok(())
    }
}

/// Меняет время создания и/или изменения, не трогая время доступа.
pub fn set_file_times(
    path: &Path,
    created: Option<SystemTime>,
    modified: Option<SystemTime>,
) -> Result<(), FsError> {
    let created = created
        .map(filetime)
        .transpose()
        .map_err(|message| FsError::Io {
            path: path.to_path_buf(),
            message,
        })?;
    let modified = modified
        .map(filetime)
        .transpose()
        .map_err(|message| FsError::Io {
            path: path.to_path_buf(),
            message,
        })?;

    let file = std::fs::OpenOptions::new()
        .access_mode(FILE_WRITE_ATTRIBUTES)
        .custom_flags(FILE_FLAG_BACKUP_SEMANTICS | FILE_FLAG_OPEN_REPARSE_POINT)
        .open(path)
        .map_err(|error| FsError::io(path, &error))?;
    let handle = file.as_raw_handle() as HANDLE;
    let created_ptr = created
        .as_ref()
        .map_or(std::ptr::null(), |value| value as *const FILETIME);
    let modified_ptr = modified
        .as_ref()
        .map_or(std::ptr::null(), |value| value as *const FILETIME);

    // SAFETY: handle получен из живого `File`, указатели либо null, либо
    // ссылаются на локальные `FILETIME`, которые живут до конца вызова.
    let ok = unsafe { SetFileTime(handle, created_ptr, std::ptr::null(), modified_ptr) };
    if ok == 0 {
        let error = std::io::Error::last_os_error();
        Err(FsError::io(path, &error))
    } else {
        Ok(())
    }
}

fn filetime(time: SystemTime) -> Result<FILETIME, String> {
    let ticks = match time.duration_since(SystemTime::UNIX_EPOCH) {
        Ok(duration) => {
            (duration.as_secs() as i128 + WINDOWS_EPOCH_OFFSET_SECONDS) * TICKS_PER_SECOND
                + (duration.subsec_nanos() as i128) / 100
        }
        Err(error) => {
            let duration = error.duration();
            (WINDOWS_EPOCH_OFFSET_SECONDS - duration.as_secs() as i128) * TICKS_PER_SECOND
                - (duration.subsec_nanos() as i128) / 100
        }
    };
    if !(0..=u64::MAX as i128).contains(&ticks) {
        return Err("time is outside the Windows file-time range".to_string());
    }
    let ticks = ticks as u64;
    Ok(FILETIME {
        dwLowDateTime: ticks as u32,
        dwHighDateTime: (ticks >> 32) as u32,
    })
}

/// `\\?\`-путь, чтобы длинные имена не упирались в MAX_PATH.
fn wide_path(path: &Path) -> Vec<u16> {
    let mut wide: Vec<u16> = path.as_os_str().encode_wide().collect();
    let verbatim = wide.starts_with(&[b'\\' as u16, b'\\' as u16, b'?' as u16, b'\\' as u16]);
    if path.is_absolute() && !verbatim {
        let mut prefixed: Vec<u16> = if wide.starts_with(&[b'\\' as u16, b'\\' as u16]) {
            r"\\?\UNC\".encode_utf16().collect()
        } else {
            r"\\?\".encode_utf16().collect()
        };
        if wide.starts_with(&[b'\\' as u16, b'\\' as u16]) {
            prefixed.extend_from_slice(&wide[2..]);
        } else {
            prefixed.extend_from_slice(&wide);
        }
        wide = prefixed;
    }
    wide.push(0);
    wide
}

/// Открывает файл или каталог приложением по умолчанию.
///
/// `explorer.exe` вызывается без оболочки, поэтому имя файла не может
/// превратиться в команду.
pub fn open_path(path: &Path) -> Result<(), FsError> {
    std::process::Command::new("explorer.exe")
        .arg(path)
        .spawn()
        .map(|_| ())
        .map_err(|error| FsError::io(path, &error))
}

/// Reparse point: символическая ссылка, junction или другая перенаправляющая
/// запись. `file_type().is_symlink()` видит только `IO_REPARSE_TAG_SYMLINK`,
/// поэтому junction приходится проверять по атрибуту.
pub fn is_reparse_point(metadata: &std::fs::Metadata) -> bool {
    use std::os::windows::fs::MetadataExt;
    const FILE_ATTRIBUTE_REPARSE_POINT: u32 = 0x400;
    metadata.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0
}

/// Путь для показа пользователю: без служебного verbatim-префикса `\\?\`.
pub fn display_path(path: &Path) -> String {
    let text = path.display().to_string();
    if let Some(rest) = text.strip_prefix(r"\\?\UNC\") {
        return format!(r"\\{rest}");
    }
    text.strip_prefix(r"\\?\").unwrap_or(&text).to_string()
}
