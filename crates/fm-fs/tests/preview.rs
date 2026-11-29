mod support;

use std::fs;

use fm_core::CancelToken;
use fm_fs::{PreviewFile, open_preview};
use support::TempDir;

#[test]
fn image_is_detected_by_content_not_extension() {
    let temp = TempDir::new("preview-image");
    let path = temp.path().join("actually-a-text-name.txt");
    let png = b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR";
    fs::write(&path, png).expect("write png");

    let preview =
        open_preview(&temp.boundary(), &path, fm_fs::PREVIEW_LIMIT).expect("read preview");
    assert!(matches!(preview.content, PreviewFile::Image));
    assert_eq!(preview.size, png.len() as u64);
}

#[test]
fn small_text_is_buffered_with_exact_lines() {
    let temp = TempDir::new("preview-text");
    let path = temp.path().join("notes.txt");
    let text = "Первая строка\nВторая строка\n";
    fs::write(&path, text).expect("write text");

    let preview =
        open_preview(&temp.boundary(), &path, fm_fs::PREVIEW_LIMIT).expect("read preview");
    let PreviewFile::Buffered(buffered) = preview.content else {
        panic!("expected buffered text");
    };
    assert_eq!(buffered.lines.len(), 2);
    assert_eq!(buffered.lines[0], "Первая строка");
    assert!(!preview.binary);
    assert_eq!(preview.encoding, Some(fm_fs::TextEncoding::Utf8));
}

#[test]
fn large_text_is_paged_and_indexed_in_background() {
    let temp = TempDir::new("preview-paged");
    let path = temp.path().join("big.txt");
    let text = "Первая строка\nВторая строка\nТретья строка";
    fs::write(&path, text).expect("write text");

    let preview = open_preview(&temp.boundary(), &path, 10).expect("read preview");
    let PreviewFile::Paged(paged) = preview.content else {
        panic!("expected paged text");
    };
    assert_eq!(paged.known_line_count(), None);
    paged
        .build_index(&CancelToken::new(), |_| {})
        .expect("index");
    assert_eq!(paged.known_line_count(), Some(3));
    assert_eq!(
        paged.read_lines(0, 3).expect("lines"),
        vec!["Первая строка", "Вторая строка", "Третья строка"]
    );
}

#[test]
fn binary_file_is_marked_instead_of_rejected() {
    let temp = TempDir::new("preview-binary");
    let path = temp.path().join("data.bin");
    fs::write(&path, b"header\0tail").expect("write binary");

    let preview =
        open_preview(&temp.boundary(), &path, fm_fs::PREVIEW_LIMIT).expect("read preview");
    assert!(preview.binary);
    assert!(matches!(preview.content, PreviewFile::Buffered(_)));
}
