mod support;

use std::fs;
use std::io::Write as _;

use fm_core::CancelToken;
use fm_fs::{IndexUpdate, MAX_LINE_BYTES, PagedFile, TextEncoding};
use support::TempDir;

fn paged(path: &std::path::Path, encoding: TextEncoding) -> PagedFile {
    let size = fs::metadata(path).expect("metadata").len();
    PagedFile::new(path, size, encoding)
}

#[test]
fn crlf_lines_are_split_without_carriage_returns() {
    let temp = TempDir::new("paged-crlf");
    let path = temp.path().join("notes.txt");
    fs::write(&path, b"one\r\ntwo\r\nthree").expect("write");
    let file = paged(&path, TextEncoding::Utf8);
    file.build_index(&CancelToken::new(), |_| {})
        .expect("index");

    assert_eq!(file.known_line_count(), Some(3));
    assert_eq!(
        file.read_lines(0, 3).expect("lines"),
        vec!["one", "two", "three"]
    );
}

#[test]
fn utf16_lines_are_split_by_code_unit() {
    let temp = TempDir::new("paged-utf16");
    let path = temp.path().join("notes.txt");
    let text = "one\r\ntwo\r\nthree";
    let mut bytes = vec![0xFF, 0xFE];
    for unit in text.encode_utf16() {
        bytes.extend_from_slice(&unit.to_le_bytes());
    }
    fs::write(&path, bytes).expect("write");
    let file = paged(&path, TextEncoding::Utf16Le);
    file.build_index(&CancelToken::new(), |_| {})
        .expect("index");

    assert_eq!(file.known_line_count(), Some(3));
    assert_eq!(
        file.read_lines(0, 3).expect("lines"),
        vec!["one", "two", "three"]
    );
}

#[test]
fn checkpoints_allow_reading_far_from_the_start() {
    let temp = TempDir::new("paged-checkpoints");
    let path = temp.path().join("many.txt");
    let mut text = String::new();
    for line in 0..2000 {
        text.push_str(&format!("line{line:04}\n"));
    }
    fs::write(&path, text).expect("write");
    let file = paged(&path, TextEncoding::Utf8);
    file.build_index(&CancelToken::new(), |_| {})
        .expect("index");

    assert_eq!(file.known_line_count(), Some(2000));
    assert_eq!(
        file.read_lines(1023, 3).expect("lines"),
        vec!["line1023", "line1024", "line1025"]
    );
}

#[test]
fn a_file_without_a_trailing_newline_keeps_the_last_line() {
    let temp = TempDir::new("paged-no-eol");
    let path = temp.path().join("notes.txt");
    fs::write(&path, b"one\ntwo\nthree").expect("write");
    let file = paged(&path, TextEncoding::Utf8);
    file.build_index(&CancelToken::new(), |_| {})
        .expect("index");

    assert_eq!(file.known_line_count(), Some(3));
    assert_eq!(file.read_lines(2, 1).expect("lines"), vec!["three"]);
    assert!(file.read_lines(3, 1).expect("lines").is_empty());
}

#[test]
fn oversized_line_is_truncated_but_kept_as_one_line() {
    let temp = TempDir::new("paged-long-line");
    let path = temp.path().join("long.txt");
    let mut text = vec![b'a'; MAX_LINE_BYTES + 100];
    text.extend_from_slice(b"\nsecond\n");
    fs::write(&path, text).expect("write");
    let file = paged(&path, TextEncoding::Utf8);
    file.build_index(&CancelToken::new(), |_| {})
        .expect("index");

    assert_eq!(file.known_line_count(), Some(2));
    let lines = file.read_lines(0, 1).expect("lines");
    assert_eq!(lines.len(), 1);
    assert!(lines[0].starts_with("aaa"));
    assert!(lines[0].ends_with('…'));
    assert_eq!(file.read_lines(1, 1).expect("lines"), vec!["second"]);
}

#[test]
fn cancel_stops_indexing_and_keeps_the_index_partial() {
    let temp = TempDir::new("paged-cancel");
    let path = temp.path().join("many.txt");
    let mut text = String::new();
    for line in 0..10000 {
        text.push_str(&format!("line{line}\n"));
    }
    fs::write(&path, text).expect("write");
    let file = paged(&path, TextEncoding::Utf8);
    let cancel = CancelToken::new();
    cancel.cancel();

    assert!(matches!(
        file.build_index(&cancel, |_| {}),
        Err(fm_fs::FsError::Canceled)
    ));
    assert_eq!(file.known_line_count(), None);
}

#[test]
fn read_bytes_clamps_to_the_file_size() {
    let temp = TempDir::new("paged-bytes");
    let path = temp.path().join("bytes.bin");
    fs::write(&path, b"0123456789").expect("write");
    let file = paged(&path, TextEncoding::Utf8);

    assert_eq!(file.read_bytes(2, 4).expect("bytes"), b"2345");
    assert_eq!(file.read_bytes(8, 100).expect("bytes"), b"89");
    assert!(file.read_bytes(100, 10).expect("bytes").is_empty());
}

#[test]
fn empty_file_has_no_lines() {
    let temp = TempDir::new("paged-empty");
    let path = temp.path().join("empty.txt");
    fs::write(&path, b"").expect("write");
    let file = paged(&path, TextEncoding::Utf8);
    file.build_index(&CancelToken::new(), |_| {})
        .expect("index");

    assert_eq!(file.known_line_count(), Some(0));
    assert!(file.read_lines(0, 1).expect("lines").is_empty());
}

#[test]
fn appending_extends_the_index_without_rebuilding_it() {
    let temp = TempDir::new("paged-append");
    let path = temp.path().join("growing.log");
    fs::write(&path, b"one\ntwo\n").expect("write");
    let file = paged(&path, TextEncoding::Utf8);
    file.build_index(&CancelToken::new(), |_| {})
        .expect("index");
    assert_eq!(file.known_line_count(), Some(2));

    let mut handle = fs::OpenOptions::new()
        .append(true)
        .open(&path)
        .expect("open for append");
    handle.write_all(b"three\n").expect("append");
    drop(handle);

    assert_eq!(file.refresh().expect("refresh"), IndexUpdate::Appended);
    assert_eq!(file.known_line_count(), Some(3));
    assert_eq!(
        file.read_lines(0, 3).expect("lines"),
        vec!["one", "two", "three"]
    );
}

#[test]
fn appending_to_an_unterminated_line_keeps_it_one_line() {
    let temp = TempDir::new("paged-append-partial");
    let path = temp.path().join("growing.log");
    fs::write(&path, b"one\ntwo").expect("write");
    let file = paged(&path, TextEncoding::Utf8);
    file.build_index(&CancelToken::new(), |_| {})
        .expect("index");
    assert_eq!(file.known_line_count(), Some(2));

    let mut handle = fs::OpenOptions::new()
        .append(true)
        .open(&path)
        .expect("open for append");
    handle.write_all(b" cont\nthree\n").expect("append");
    drop(handle);

    assert_eq!(file.refresh().expect("refresh"), IndexUpdate::Appended);
    assert_eq!(file.known_line_count(), Some(3));
    assert_eq!(
        file.read_lines(0, 3).expect("lines"),
        vec!["one", "two cont", "three"]
    );
}

#[test]
fn replacing_the_file_resets_the_index() {
    let temp = TempDir::new("paged-replace");
    let path = temp.path().join("notes.txt");
    fs::write(&path, b"one\ntwo\n").expect("write");
    let file = paged(&path, TextEncoding::Utf8);
    file.build_index(&CancelToken::new(), |_| {})
        .expect("index");
    assert_eq!(file.known_line_count(), Some(2));

    let replacement = temp.path().join("replacement.tmp");
    fs::write(&replacement, b"alpha\nbeta\ngamma\n").expect("write replacement");
    fs::rename(&replacement, &path).expect("replace by rename");
    assert_eq!(file.refresh().expect("refresh"), IndexUpdate::Reset);
    assert_eq!(file.known_line_count(), None);

    file.build_index(&CancelToken::new(), |_| {})
        .expect("index");
    assert_eq!(
        file.read_lines(0, 3).expect("lines"),
        vec!["alpha", "beta", "gamma"]
    );
}

#[test]
fn replaced_file_is_flagged_on_read() {
    let temp = TempDir::new("paged-replace-read");
    let path = temp.path().join("notes.txt");
    fs::write(&path, b"one\ntwo\n").expect("write");
    let file = paged(&path, TextEncoding::Utf8);
    file.build_index(&CancelToken::new(), |_| {})
        .expect("index");

    let replacement = temp.path().join("replacement.tmp");
    fs::write(&replacement, b"different\ncontent\n").expect("write replacement");
    fs::rename(&replacement, &path).expect("replace by rename");

    assert!(matches!(
        file.read_lines(0, 1),
        Err(fm_fs::FsError::Changed(_))
    ));
}
