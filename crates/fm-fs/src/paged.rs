//! Постраничное чтение больших текстовых файлов.
//!
//! Файл не поднимается в память целиком. В фоне строится индекс: смещения
//! каждой N-й строки, поэтому любой странице достаточно дочитать не больше
//! `INDEX_STRIDE` строк от ближайшей контрольной точки. Пока индекс не готов,
//! `known_line_count()` возвращает `None`, а `partial_line_count()` — уже
//! проиндексированный префикс.
//!
//! Индекс принадлежит этому модулю вместе со снимком метаданных файла.
//! Дописывание в конец продолжает индекс без повторного чтения префикса;
//! подмена файла сбрасывает индекс, и читатель получает [`FsError::Changed`].

use std::fs::File;
use std::io::{BufRead, BufReader, Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, PoisonError, RwLock, RwLockReadGuard, RwLockWriteGuard};

use fm_core::CancelToken;

use crate::error::FsError;
use crate::textfile::{FileStamp, TextEncoding, decode_file_bytes, stamp_of};

/// Сколько строк в одной странице превью.
pub const PREVIEW_PAGE_LINES: usize = 256;

/// Через сколько строк ставится контрольная точка индекса.
pub const INDEX_STRIDE: usize = 512;

/// Верхний предел одной строки, которую показываем. Более длинная строка
/// обрезается многоточием, но остаётся одной логической строкой.
pub const MAX_LINE_BYTES: usize = 1024 * 1024;

/// Буфер последовательного чтения при построении индекса.
const READ_BUFFER_BYTES: usize = 256 * 1024;

/// Публикуем частичный индекс не чаще, чем раз в столько строк.
const PUBLISH_LINES: usize = 4096;

/// Прогресс построения индекса.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct IndexProgress {
    pub lines: usize,
    pub complete: bool,
}

/// Что случилось с индексом при сверке с файлом.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum IndexUpdate {
    /// Файл не менялся.
    Unchanged,
    /// Файл вырос, индекс дополнен хвостом.
    Appended,
    /// Файл подменён или сокращён: индекс очищен, нужен новый проход.
    Reset,
}

#[derive(Clone, Copy, Debug)]
struct Checkpoint {
    line: usize,
    offset: u64,
}

/// Индекс начала строк. Хранится в `RwLock`: воркер дописывает, читатели
/// забирают контрольные точки и читают файл независимо.
#[derive(Clone, Debug)]
struct LineIndex {
    checkpoints: Vec<Checkpoint>,
    lines: usize,
    complete: bool,
    /// Сколько байт файла уже покрыто индексом.
    size: u64,
    /// Последняя проиндексированная строка завершилась переводом строки.
    ends_with_newline: bool,
}

impl Default for LineIndex {
    fn default() -> Self {
        Self {
            checkpoints: vec![Checkpoint { line: 0, offset: 0 }],
            lines: 0,
            complete: false,
            size: 0,
            ends_with_newline: true,
        }
    }
}

impl LineIndex {
    fn checkpoint_for(&self, line: usize) -> Checkpoint {
        let position = self
            .checkpoints
            .partition_point(|checkpoint| checkpoint.line <= line);
        self.checkpoints[position.saturating_sub(1)]
    }
}

/// Открытый большой файл с общим индексом строк.
#[derive(Clone, Debug)]
pub struct PagedFile {
    path: PathBuf,
    size: Arc<AtomicU64>,
    encoding: TextEncoding,
    index: Arc<RwLock<LineIndex>>,
    /// Снимок файла, которому соответствует индекс. `None` — файл ещё не
    /// сверялся; такой индекс нельзя считать актуальным.
    stamp: Arc<RwLock<Option<FileStamp>>>,
    /// Идентичность записи: rename поверх файла меняет её, дописывание — нет.
    identity: Arc<RwLock<Option<u64>>>,
    /// Хвост уже проиндексированного префикса: ловит подмену, которую
    /// `rename` сохранил с тем же временем создания.
    tail: Arc<RwLock<Option<TailSignature>>>,
}

/// Короткий отпечаток конца проиндексированного префикса.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct TailSignature {
    len: usize,
    hash: u64,
}

/// Сколько байт хвоста сверяем перед дописыванием.
const TAIL_BYTES: u64 = 4096;

impl PagedFile {
    pub fn new(path: impl Into<PathBuf>, size: u64, encoding: TextEncoding) -> Self {
        let path = path.into();
        let metadata = std::fs::metadata(&path).ok();
        let stamp = metadata.as_ref().map(stamp_of);
        let identity = metadata.as_ref().and_then(file_identity);
        let current_size = stamp.map_or(size, |stamp| stamp.len);
        Self {
            path,
            size: Arc::new(AtomicU64::new(current_size)),
            encoding,
            index: Arc::new(RwLock::new(LineIndex::default())),
            stamp: Arc::new(RwLock::new(stamp)),
            identity: Arc::new(RwLock::new(identity)),
            tail: Arc::new(RwLock::new(None)),
        }
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    pub fn size(&self) -> u64 {
        self.size.load(Ordering::Relaxed)
    }

    pub fn encoding(&self) -> TextEncoding {
        self.encoding
    }

    /// Точное число строк известно только после завершения индексации.
    pub fn known_line_count(&self) -> Option<usize> {
        let index = read_index(&self.index);
        index.complete.then_some(index.lines)
    }

    /// Сколько строк уже проиндексировано.
    pub fn partial_line_count(&self) -> usize {
        read_index(&self.index).lines
    }

    pub fn is_indexed(&self) -> bool {
        read_index(&self.index).complete
    }

    /// Сверяет индекс с файлом. Дописывание продолжает индекс, подмена или
    /// сокращение очищают его: `read_lines` после этого вернёт `Changed`.
    pub fn refresh(&self) -> Result<IndexUpdate, FsError> {
        let metadata =
            std::fs::metadata(&self.path).map_err(|error| FsError::io(&self.path, &error))?;
        let current = stamp_of(&metadata);
        let current_identity = file_identity(&metadata);
        let stored = *read_stamp(&self.stamp);
        if stored == Some(current) {
            return Ok(IndexUpdate::Unchanged);
        }

        let (old_size, old_lines, old_ends) = {
            let index = read_index(&self.index);
            (index.size, index.lines, index.ends_with_newline)
        };
        let replaced = matches!(
            (*read_identity(&self.identity), current_identity),
            (Some(stored), Some(current)) if stored != current
        );
        let replaced = replaced
            || (old_size > 0
                && !match (*read_tail(&self.tail), self.read_tail(old_size)?) {
                    (Some(stored), Some(current)) => stored == current,
                    _ => true,
                });

        // Дописывать можно и неполный индекс: хвост уже проиндексированного
        // префикса проверен, поэтому продолжение не требует перечитывания.
        if !replaced && current.len > old_size {
            self.extend_index(old_size, old_lines, old_ends, current)?;
            return Ok(IndexUpdate::Appended);
        }

        {
            let mut index = write_index(&self.index);
            *index = LineIndex::default();
        }
        *write_stamp(&self.stamp) = Some(current);
        *write_identity(&self.identity) = current_identity;
        *write_tail(&self.tail) = None;
        self.size.store(current.len, Ordering::Relaxed);
        Ok(IndexUpdate::Reset)
    }

    /// Строит индекс в фоне. Повторный вызов после завершения — no-op.
    pub fn build_index(
        &self,
        cancel: &CancelToken,
        mut report: impl FnMut(IndexProgress),
    ) -> Result<(), FsError> {
        let start_metadata =
            std::fs::metadata(&self.path).map_err(|error| FsError::io(&self.path, &error))?;
        let start_stamp = stamp_of(&start_metadata);
        let start_identity = file_identity(&start_metadata);
        if self.is_indexed() && *read_stamp(&self.stamp) == Some(start_stamp) {
            return Ok(());
        }
        *write_identity(&self.identity) = start_identity;
        let size = self.size();
        if size == 0 {
            {
                let mut index = write_index(&self.index);
                *index = LineIndex {
                    checkpoints: Vec::new(),
                    lines: 0,
                    complete: true,
                    size: 0,
                    ends_with_newline: true,
                };
            }
            *write_stamp(&self.stamp) = Some(start_stamp);
            *write_tail(&self.tail) = None;
            report(IndexProgress {
                lines: 0,
                complete: true,
            });
            return Ok(());
        }

        let file = File::open(&self.path).map_err(|error| FsError::io(&self.path, &error))?;
        let mut reader = BufReader::with_capacity(READ_BUFFER_BYTES, file);
        let mut line_buffer = Vec::new();
        let mut local = LineIndex {
            lines: 1,
            ..LineIndex::default()
        };
        let mut offset = 0u64;
        let mut line = 0usize;
        let mut since_publish = 0usize;

        loop {
            if cancel.is_cancelled() {
                self.publish(&local);
                // Даже частичный индекс обязан помнить хвост: иначе
                // `refresh` не отличит дописывание от подмены файла, когда
                // идентичность записи недоступна.
                *write_tail(&self.tail) = self.read_tail(local.size)?;
                return Err(FsError::Canceled);
            }

            let Some(read) = read_line(&mut reader, self.encoding, &mut line_buffer, 0)
                .map_err(|error| FsError::io(&self.path, &error))?
            else {
                break;
            };

            let end = offset + read.consumed as u64;
            offset = end;
            line += 1;
            if read.newline {
                local.ends_with_newline = true;
                if end < size {
                    local.lines = line + 1;
                    if line.is_multiple_of(INDEX_STRIDE) {
                        local.checkpoints.push(Checkpoint { line, offset: end });
                    }
                } else {
                    // Последняя строка завершилась переводом строки: новой
                    // строки после неё нет, `str::lines()` тоже не даёт хвоста.
                    local.lines = line;
                }
            } else {
                local.ends_with_newline = false;
                local.lines = line;
            }
            local.size = offset;

            since_publish += 1;
            if since_publish >= PUBLISH_LINES {
                since_publish = 0;
                self.publish(&local);
                report(IndexProgress {
                    lines: local.lines,
                    complete: false,
                });
            }
        }

        if local.lines == 0 && size > 0 {
            local.lines = 1;
        }
        // Файл мог вырасти, пока мы индексировали префикс. Тогда оставляем
        // индекс неполным: следующий `refresh` допишет хвост без перечитывания.
        let stable = self
            .current_snapshot()
            .is_ok_and(|(stamp, identity)| stamp == start_stamp && identity == start_identity);
        local.complete = stable;
        if stable {
            *write_stamp(&self.stamp) = Some(start_stamp);
        }
        self.publish(&local);
        *write_tail(&self.tail) = self.read_tail(local.size)?;
        report(IndexProgress {
            lines: local.lines,
            complete: local.complete,
        });
        Ok(())
    }

    /// Публикует прогресс индексации.
    ///
    /// `local` только дописывает контрольные точки, поэтому копируем лишь
    /// хвост: на гигабайтных логах полная копия вектора на каждые 4096 строк
    /// съедала бы заметное время.
    fn publish(&self, local: &LineIndex) {
        let mut index = write_index(&self.index);
        if index.checkpoints.len() <= local.checkpoints.len() {
            let published = index.checkpoints.len();
            index
                .checkpoints
                .extend_from_slice(&local.checkpoints[published..]);
        } else {
            index.checkpoints.clone_from(&local.checkpoints);
        }
        index.lines = local.lines;
        index.complete = local.complete;
        index.size = local.size;
        index.ends_with_newline = local.ends_with_newline;
    }

    /// Дописывает в индекс только хвост выросшего файла.
    fn extend_index(
        &self,
        old_size: u64,
        old_lines: usize,
        old_ends_with_newline: bool,
        current: FileStamp,
    ) -> Result<(), FsError> {
        let file = File::open(&self.path).map_err(|error| FsError::io(&self.path, &error))?;
        let mut reader = BufReader::with_capacity(READ_BUFFER_BYTES, file);
        reader
            .seek(SeekFrom::Start(old_size))
            .map_err(|error| FsError::io(&self.path, &error))?;

        let mut local = read_index(&self.index).clone();
        local.complete = false;
        let mut line_buffer = Vec::new();
        // Если старый файл кончался переводом строки, хвост начинает новую
        // строку. Иначе он продолжает последнюю — её номер уже посчитан.
        let mut line = if old_ends_with_newline {
            old_lines
        } else {
            old_lines.saturating_sub(1)
        };
        let mut offset = old_size;

        while let Some(read) = read_line(&mut reader, self.encoding, &mut line_buffer, 0)
            .map_err(|error| FsError::io(&self.path, &error))?
        {
            let end = offset + read.consumed as u64;
            offset = end;
            line += 1;
            if read.newline {
                local.ends_with_newline = true;
                if end < current.len {
                    local.lines = line + 1;
                    if line.is_multiple_of(INDEX_STRIDE) {
                        local.checkpoints.push(Checkpoint { line, offset: end });
                    }
                } else {
                    local.lines = line;
                }
            } else {
                local.ends_with_newline = false;
                local.lines = line;
            }
            local.size = offset;
        }

        let stable = self.current_snapshot().is_ok_and(|(stamp, identity)| {
            stamp == current && identity == *read_identity(&self.identity)
        });
        local.complete = stable;
        if stable {
            *write_stamp(&self.stamp) = Some(current);
        }
        self.publish(&local);
        *write_tail(&self.tail) = self.read_tail(local.size)?;
        self.size.store(current.len, Ordering::Relaxed);
        Ok(())
    }

    /// Читает строки `start..start + count`. Возвращает меньше строк, если
    /// дальше конец файла или индекс ещё не дошёл до запрошенного места.
    ///
    /// Перед чтением индекс сверяется с файлом. Подмена файла возвращает
    /// `Changed`: вьюха перечитывает файл, а не показывает строки старой версии.
    pub fn read_lines(&self, start: usize, count: usize) -> Result<Vec<String>, FsError> {
        if count == 0 {
            return Ok(Vec::new());
        }
        if self.refresh()? == IndexUpdate::Reset {
            return Err(FsError::Changed(self.path.clone()));
        }
        if self.size() == 0 {
            return Ok(Vec::new());
        }

        let (checkpoint, known) = {
            let index = read_index(&self.index);
            if start >= index.lines {
                return Ok(Vec::new());
            }
            (index.checkpoint_for(start), index.lines)
        };

        let skip = start - checkpoint.line;
        if skip > INDEX_STRIDE.saturating_mul(2) {
            // Индекс обещает не больше `INDEX_STRIDE` строк до контрольной
            // точки; расхождение означает повреждённый или устаревший индекс.
            return Ok(Vec::new());
        }

        let file = File::open(&self.path).map_err(|error| FsError::io(&self.path, &error))?;
        let mut reader = BufReader::with_capacity(READ_BUFFER_BYTES, file);
        reader
            .seek(SeekFrom::Start(checkpoint.offset))
            .map_err(|error| FsError::io(&self.path, &error))?;

        let mut line_buffer = Vec::new();
        for _ in 0..skip {
            if read_line(&mut reader, self.encoding, &mut line_buffer, 0)
                .map_err(|error| FsError::io(&self.path, &error))?
                .is_none()
            {
                return Ok(Vec::new());
            }
        }

        let mut lines = Vec::with_capacity(count.min(known.saturating_sub(start)));
        for _ in 0..count {
            let Some(read) =
                read_line(&mut reader, self.encoding, &mut line_buffer, MAX_LINE_BYTES)
                    .map_err(|error| FsError::io(&self.path, &error))?
            else {
                break;
            };

            let newline_len = if read.newline {
                newline_len(self.encoding)
            } else {
                0
            };
            let content_len = read.consumed.saturating_sub(newline_len);
            let truncated = content_len > line_buffer.len();
            let mut text = decode_line(&line_buffer, self.encoding);
            if truncated {
                text.push('…');
            }
            lines.push(text);
        }
        Ok(lines)
    }

    /// Читает диапазон байт для HEX-режима.
    pub fn read_bytes(&self, offset: u64, len: usize) -> Result<Vec<u8>, FsError> {
        if self.refresh()? == IndexUpdate::Reset {
            return Err(FsError::Changed(self.path.clone()));
        }
        let size = self.size();
        let offset = offset.min(size);
        let available = size - offset;
        let len = len.min(available.min(usize::MAX as u64) as usize);
        if len == 0 {
            return Ok(Vec::new());
        }

        let mut file = File::open(&self.path).map_err(|error| FsError::io(&self.path, &error))?;
        file.seek(SeekFrom::Start(offset))
            .map_err(|error| FsError::io(&self.path, &error))?;
        let mut bytes = vec![0u8; len];
        file.read_exact(&mut bytes)
            .map_err(|error| FsError::io(&self.path, &error))?;
        Ok(bytes)
    }

    fn current_snapshot(&self) -> Result<(FileStamp, Option<u64>), FsError> {
        let metadata =
            std::fs::metadata(&self.path).map_err(|error| FsError::io(&self.path, &error))?;
        Ok((stamp_of(&metadata), file_identity(&metadata)))
    }

    /// Отпечаток последних байт проиндексированного префикса.
    fn read_tail(&self, size: u64) -> Result<Option<TailSignature>, FsError> {
        if size == 0 {
            return Ok(None);
        }
        let len = size.min(TAIL_BYTES) as usize;
        let start = size - len as u64;
        let mut file = File::open(&self.path).map_err(|error| FsError::io(&self.path, &error))?;
        file.seek(SeekFrom::Start(start))
            .map_err(|error| FsError::io(&self.path, &error))?;
        let mut bytes = vec![0u8; len];
        file.read_exact(&mut bytes)
            .map_err(|error| FsError::io(&self.path, &error))?;
        Ok(Some(TailSignature {
            len,
            hash: hash_bytes(&bytes),
        }))
    }
}

#[derive(Clone, Copy, Debug)]
struct LineRead {
    consumed: usize,
    newline: bool,
}

/// Читает одну строку, включая перевод строки в `consumed`, но не в `buf`
/// сверх `cap`. `cap == 0` означает «прочитать и выбросить»: так индекс
/// пропускает строки, не собирая их содержимое.
fn read_line<R: BufRead>(
    reader: &mut R,
    encoding: TextEncoding,
    buf: &mut Vec<u8>,
    cap: usize,
) -> std::io::Result<Option<LineRead>> {
    buf.clear();

    if encoding.is_utf16() {
        return read_utf16_line(reader, encoding, buf, cap);
    }

    let mut consumed = 0usize;
    loop {
        let available = reader.fill_buf()?;
        if available.is_empty() {
            return Ok((consumed > 0).then_some(LineRead {
                consumed,
                newline: false,
            }));
        }

        if let Some(position) = available.iter().position(|byte| *byte == b'\n') {
            let take = position + 1;
            append_capped(buf, &available[..take], cap);
            reader.consume(take);
            consumed += take;
            return Ok(Some(LineRead {
                consumed,
                newline: true,
            }));
        }

        let take = available.len();
        append_capped(buf, available, cap);
        reader.consume(take);
        consumed += take;
    }
}

fn read_utf16_line<R: BufRead>(
    reader: &mut R,
    encoding: TextEncoding,
    buf: &mut Vec<u8>,
    cap: usize,
) -> std::io::Result<Option<LineRead>> {
    let mut consumed = 0usize;
    let mut pair = [0u8; 2];
    loop {
        match reader.read_exact(&mut pair) {
            Ok(()) => {}
            Err(error) if error.kind() == std::io::ErrorKind::UnexpectedEof => {
                return Ok((consumed > 0).then_some(LineRead {
                    consumed,
                    newline: false,
                }));
            }
            Err(error) => return Err(error),
        }

        consumed += 2;
        let unit = if encoding == TextEncoding::Utf16Le {
            u16::from_le_bytes(pair)
        } else {
            u16::from_be_bytes(pair)
        };
        if unit == 0x000A {
            append_capped(buf, &pair, cap);
            return Ok(Some(LineRead {
                consumed,
                newline: true,
            }));
        }
        append_capped(buf, &pair, cap);
    }
}

fn append_capped(buf: &mut Vec<u8>, bytes: &[u8], cap: usize) {
    let free = cap.saturating_sub(buf.len());
    if free == 0 {
        return;
    }
    let take = bytes.len().min(free);
    buf.extend_from_slice(&bytes[..take]);
}

fn newline_len(encoding: TextEncoding) -> usize {
    if encoding.is_utf16() { 2 } else { 1 }
}

fn decode_line(bytes: &[u8], encoding: TextEncoding) -> String {
    decode_file_bytes(strip_newline(bytes, encoding), encoding)
}

fn strip_newline(bytes: &[u8], encoding: TextEncoding) -> &[u8] {
    match encoding {
        TextEncoding::Utf16Le => match bytes.strip_suffix(&[0x0A, 0x00]) {
            Some(line) => line.strip_suffix(&[0x0D, 0x00]).unwrap_or(line),
            None => bytes,
        },
        TextEncoding::Utf16Be => match bytes.strip_suffix(&[0x00, 0x0A]) {
            Some(line) => line.strip_suffix(&[0x00, 0x0D]).unwrap_or(line),
            None => bytes,
        },
        _ => match bytes.strip_suffix(b"\n") {
            Some(line) => line.strip_suffix(b"\r").unwrap_or(line),
            None => bytes,
        },
    }
}

/// Идентичность записи, не зависящая от длины и mtime.
///
/// Сохранение через временный файл и `rename` создаёт новую запись, поэтому
/// индекс нельзя дописывать: это не рост лога, а подмена содержимого.
/// `None` означает, что платформа не даёт дешёвой идентичности.
fn file_identity(metadata: &std::fs::Metadata) -> Option<u64> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt as _;
        Some(metadata.ino())
    }

    #[cfg(windows)]
    {
        let created = metadata.created().ok()?;
        let elapsed = created.duration_since(std::time::UNIX_EPOCH).ok()?;
        Some(elapsed.as_nanos() as u64)
    }

    #[cfg(not(any(unix, windows)))]
    {
        let _ = metadata;
        None
    }
}

/// FNV-1a: тот же дешёвый хэш, что у редактора, но локальный для хвоста.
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

fn read_index(index: &RwLock<LineIndex>) -> RwLockReadGuard<'_, LineIndex> {
    index.read().unwrap_or_else(PoisonError::into_inner)
}

fn write_index(index: &RwLock<LineIndex>) -> RwLockWriteGuard<'_, LineIndex> {
    index.write().unwrap_or_else(PoisonError::into_inner)
}

fn read_stamp(stamp: &RwLock<Option<FileStamp>>) -> RwLockReadGuard<'_, Option<FileStamp>> {
    stamp.read().unwrap_or_else(PoisonError::into_inner)
}

fn write_stamp(stamp: &RwLock<Option<FileStamp>>) -> RwLockWriteGuard<'_, Option<FileStamp>> {
    stamp.write().unwrap_or_else(PoisonError::into_inner)
}

fn read_identity(identity: &RwLock<Option<u64>>) -> RwLockReadGuard<'_, Option<u64>> {
    identity.read().unwrap_or_else(PoisonError::into_inner)
}

fn write_identity(identity: &RwLock<Option<u64>>) -> RwLockWriteGuard<'_, Option<u64>> {
    identity.write().unwrap_or_else(PoisonError::into_inner)
}

fn read_tail(tail: &RwLock<Option<TailSignature>>) -> RwLockReadGuard<'_, Option<TailSignature>> {
    tail.read().unwrap_or_else(PoisonError::into_inner)
}

fn write_tail(tail: &RwLock<Option<TailSignature>>) -> RwLockWriteGuard<'_, Option<TailSignature>> {
    tail.write().unwrap_or_else(PoisonError::into_inner)
}
