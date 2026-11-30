mod support;

use std::fs;

use fm_fs::textfile::{self, LineEnding, TextEncoding};
use support::TempDir;

#[test]
fn utf16_crlf_roundtrip_keeps_bom_and_line_endings() {
    let temp = TempDir::new("utf16");
    let path = temp.path().join("notes.txt");
    let text = "Первая строка\r\nВторая строка\r\n";
    let mut bytes = vec![0xFF, 0xFE];
    for unit in text.encode_utf16() {
        bytes.extend_from_slice(&unit.to_le_bytes());
    }
    fs::write(&path, &bytes).expect("write");

    let file = textfile::read_text_file(&temp.boundary(), &path, fm_fs::EDIT_LIMIT).expect("read");
    assert_eq!(file.encoding, TextEncoding::Utf16Le);
    assert_eq!(file.line_ending, LineEnding::Crlf);
    assert_eq!(file.text, "Первая строка\nВторая строка\n");

    let written = textfile::write_text_file(
        &temp.boundary(),
        &path,
        &file.text,
        file.encoding,
        file.line_ending,
    )
    .expect("write back");
    assert_eq!(written.bytes, bytes);
}

#[test]
fn cp1251_is_detected_and_written_without_loss() {
    let temp = TempDir::new("cp1251");
    let path = temp.path().join("legacy.txt");
    let text = "Съешь же ещё этих мягких французских булок, да выпей чаю. \
                Широкая электрификация южных губерний даст мощный толчок подъёму \
                сельского хозяйства. Проверка кодировки Windows-1251.";
    let (bytes, _, had_errors) = encoding_rs::WINDOWS_1251.encode(text);
    assert!(!had_errors);
    fs::write(&path, bytes.as_ref()).expect("write");

    let file =
        textfile::read_text_file(&temp.boundary(), &path, fm_fs::EDIT_LIMIT).expect("read file");
    assert_eq!(file.encoding, TextEncoding::Windows1251);
    assert_eq!(file.text, text);

    let written = textfile::write_text_file(
        &temp.boundary(),
        &path,
        &file.text,
        file.encoding,
        file.line_ending,
    )
    .expect("write back");
    assert_eq!(written.bytes, bytes.as_ref());
}

#[test]
fn utf8_bom_and_binary_detection() {
    let temp = TempDir::new("utf8-bom");
    let path = temp.path().join("bom.txt");
    fs::write(&path, b"\xEF\xBB\xBFhello").expect("write bom");
    let file =
        textfile::read_text_file(&temp.boundary(), &path, fm_fs::EDIT_LIMIT).expect("read bom");
    assert_eq!(file.encoding, TextEncoding::Utf8Bom);
    assert_eq!(file.text, "hello");

    let binary = temp.path().join("image.bin");
    fs::write(&binary, b"PNG\x00\x01\x02").expect("write binary");
    assert!(matches!(
        textfile::read_text_file(&temp.boundary(), &binary, fm_fs::EDIT_LIMIT),
        Err(fm_fs::FsError::NotText(_))
    ));
}

#[test]
fn content_hash_detects_a_same_length_edit() {
    let temp = TempDir::new("hash");
    let path = temp.path().join("same.txt");
    fs::write(&path, b"abc\n").expect("write");
    let file = textfile::read_text_file(&temp.boundary(), &path, fm_fs::EDIT_LIMIT).expect("read");

    fs::write(&path, b"abd\n").expect("overwrite with the same length");
    let current = textfile::file_content_hash(&temp.boundary(), &path).expect("hash");

    assert_ne!(file.hash, current);
}
