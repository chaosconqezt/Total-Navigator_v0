use std::path::{Path, PathBuf};

use fm_core::{Activation, EntryKind, FileEntry, PaneSource, PaneTab, SortKey, row_is_marked};

fn file(name: &str, size: u64) -> FileEntry {
    FileEntry::new(
        name,
        format!("C:/sandbox/work/{name}"),
        EntryKind::File,
        size,
        None,
    )
}

fn dir(name: &str) -> FileEntry {
    FileEntry::new(
        name,
        format!("C:/sandbox/{name}"),
        EntryKind::Directory,
        0,
        None,
    )
}

fn range_pane() -> PaneTab {
    let mut pane = PaneTab::new("C:/sandbox/work", "C:/sandbox");
    pane.set_entries(vec![
        file("alpha.txt", 50),
        file("bravo.txt", 40),
        file("charlie.txt", 30),
        file("delta.txt", 20),
        file("echo.txt", 10),
    ]);
    pane
}

#[test]
fn history_back_forward_truncates_forward_branch() {
    let mut pane = PaneTab::new("C:/sandbox/work", "C:/sandbox");
    pane.enter("C:/sandbox/work/a");
    pane.enter("C:/sandbox/work/b");

    assert_eq!(
        pane.go_back(),
        Some(PaneSource::Directory(PathBuf::from("C:/sandbox/work/a")))
    );
    assert!(pane.can_go_forward());

    pane.enter("C:/sandbox/work/c");
    assert_eq!(pane.path(), Some(Path::new("C:/sandbox/work/c")));
    assert!(!pane.can_go_forward());
    assert_eq!(pane.go_forward(), None);
    assert_eq!(
        pane.go_back(),
        Some(PaneSource::Directory(PathBuf::from("C:/sandbox/work/a")))
    );
}

#[test]
fn filter_and_sort_keep_cursor_and_marks() {
    let mut pane = PaneTab::new("C:/sandbox/work", "C:/sandbox");
    pane.set_entries(vec![
        file("alpha.txt", 10),
        file("notes.md", 20),
        file("report.txt", 50),
        file("zeta.txt", 30),
    ]);

    let report = PathBuf::from("C:/sandbox/work/report.txt");
    let index = pane
        .rows()
        .iter()
        .position(|entry| entry.path() == report)
        .expect("report row");
    pane.set_cursor(index, false);
    assert!(pane.toggle_mark_at(index));

    pane.set_filter("rep");
    assert_eq!(pane.current().map(FileEntry::path), Some(report.as_path()));
    assert!(pane.is_marked(&report));

    pane.clear_filter();
    assert_eq!(pane.current().map(FileEntry::path), Some(report.as_path()));
    assert!(pane.is_marked(&report));

    pane.toggle_sort(SortKey::Size);
    assert_eq!(pane.current().map(FileEntry::path), Some(report.as_path()));
    assert!(pane.is_marked(&report));
}

#[test]
fn hiding_files_keeps_the_cursor_on_a_visible_row() {
    let mut pane = PaneTab::new("C:/sandbox/work", "C:/sandbox");
    pane.set_entries(vec![
        file("alpha.txt", 10),
        file("secret.txt", 20).with_hidden(true),
        file("zeta.txt", 30),
    ]);

    let secret = PathBuf::from("C:/sandbox/work/secret.txt");
    let index = pane
        .rows()
        .iter()
        .position(|entry| entry.path() == secret)
        .expect("hidden row");
    pane.set_cursor(index, false);

    pane.set_show_hidden(false);
    assert!(
        pane.rows()
            .iter()
            .all(|entry| entry.path() != secret.as_path()),
        "скрытый файл остался в видимых строках"
    );
    assert!(pane.current().is_some(), "курсор ушёл за пределы списка");
    assert!(pane.cursor() < pane.len());

    pane.set_show_hidden(true);
    assert!(
        pane.rows()
            .iter()
            .any(|entry| entry.path() == secret.as_path()),
        "скрытый файл не вернулся в список"
    );
}

#[test]
fn navigation_keeps_marks_but_clears_the_quick_filter() {
    let mut pane = PaneTab::new("C:/sandbox/work", "C:/sandbox");
    pane.set_entries(vec![file("alpha.txt", 10), file("report.txt", 20)]);
    let report = PathBuf::from("C:/sandbox/work/report.txt");
    assert!(pane.toggle_mark_at(2));
    pane.set_filter("rep");
    assert!(pane.is_filtered());

    pane.enter("C:/sandbox/work/nested");
    assert!(!pane.is_filtered());
    pane.go_back();

    assert!(pane.is_marked(&report));
}

#[test]
fn marks_from_another_directory_do_not_block_operations() {
    let mut pane = PaneTab::new("C:/sandbox/a", "C:/sandbox");
    pane.set_entries(vec![file("alpha.txt", 10)]);
    assert!(pane.toggle_mark_at(1));
    assert!(pane.has_visible_marks());

    pane.enter("C:/sandbox/b");
    pane.set_entries(vec![FileEntry::new(
        "beta.txt",
        "C:/sandbox/b/beta.txt",
        EntryKind::File,
        20,
        None,
    )]);

    assert_eq!(pane.marked_stats().0, 0);
    assert!(!pane.has_visible_marks());
    pane.set_cursor(1, false);
    assert_eq!(pane.targets(), vec![PathBuf::from("C:/sandbox/b/beta.txt")]);
}

#[test]
fn mask_selection_and_extension_marks_only_matching_rows() {
    let mut pane = PaneTab::new("C:/sandbox/work", "C:/sandbox");
    pane.set_entries(vec![
        file("alpha.txt", 10),
        file("report.txt", 20),
        file("notes.md", 30),
        file("photo.PNG", 40),
        file("readme", 50),
    ]);

    assert_eq!(pane.mark_by_mask("*.txt"), 2);
    assert!(pane.is_marked(Path::new("C:/sandbox/work/alpha.txt")));
    assert!(pane.is_marked(Path::new("C:/sandbox/work/report.txt")));
    assert!(!pane.is_marked(Path::new("C:/sandbox/work/notes.md")));

    assert_eq!(pane.unmark_by_mask("report.*"), 1);
    assert!(!pane.is_marked(Path::new("C:/sandbox/work/report.txt")));
    assert!(pane.is_marked(Path::new("C:/sandbox/work/alpha.txt")));

    pane.clear_marks();
    let photo = PathBuf::from("C:/sandbox/work/photo.PNG");
    let index = pane
        .rows()
        .iter()
        .position(|entry| entry.path() == photo)
        .expect("photo row");
    pane.set_cursor(index, false);
    assert_eq!(pane.mark_same_extension(), 1);
    assert!(pane.is_marked(&photo));
    assert!(!pane.is_marked(Path::new("C:/sandbox/work/alpha.txt")));
}

#[test]
fn targets_follow_marks_and_never_include_parent() {
    let mut pane = PaneTab::new("C:/sandbox/work", "C:/sandbox");
    pane.set_entries(vec![file("a.txt", 1), file("b.txt", 2)]);

    pane.move_first(false);
    assert!(pane.current().is_some_and(FileEntry::is_parent));
    assert!(pane.targets().is_empty());

    let a = PathBuf::from("C:/sandbox/work/a.txt");
    let b = PathBuf::from("C:/sandbox/work/b.txt");
    pane.set_cursor(1, false);
    assert_eq!(pane.targets(), vec![a.clone()]);

    assert!(pane.toggle_mark_at(1));
    assert!(pane.toggle_mark_at(2));
    assert_eq!(pane.targets(), vec![a, b]);
}

#[test]
fn link_to_directory_navigates_instead_of_opening_externally() {
    let mut pane = PaneTab::new("C:/sandbox/work", "C:/sandbox");
    let link = FileEntry::new(
        "linked",
        "C:/sandbox/work/linked",
        EntryKind::Symlink,
        0,
        None,
    )
    .with_dir_target(true);
    pane.set_entries(vec![link]);

    let index = pane
        .rows()
        .iter()
        .position(|entry| entry.name() == "linked")
        .expect("link row");
    pane.set_cursor(index, false);

    assert_eq!(
        pane.activate_current(),
        Some(Activation::Enter(PaneSource::Directory(PathBuf::from(
            "C:/sandbox/work/linked"
        ))))
    );
}

#[test]
fn closing_a_tab_keeps_the_next_tab_active() {
    use fm_core::Pane;

    let mut pane = Pane::new("C:/sandbox/one", "C:/sandbox");
    pane.open_tab("C:/sandbox/two", "C:/sandbox");
    pane.open_tab("C:/sandbox/three", "C:/sandbox");
    pane.open_tab("C:/sandbox/four", "C:/sandbox");
    pane.activate_tab(1);

    assert!(pane.close_tab(1));
    assert_eq!(pane.active_ix(), 1);
    assert_eq!(pane.tab().path(), Some(Path::new("C:/sandbox/three")));

    pane.activate_tab(2);
    assert!(pane.close_tab(2));
    assert_eq!(pane.active_ix(), 1);
    assert_eq!(pane.tab().path(), Some(Path::new("C:/sandbox/three")));
}

#[test]
fn boundary_root_has_no_parent_and_go_up_stops() {
    let mut pane = PaneTab::new("C:/sandbox", "C:/sandbox");
    pane.set_entries(vec![file("a.txt", 1)]);
    assert!(!pane.rows()[0].is_parent());
    assert!(!pane.can_go_up());
    assert_eq!(pane.go_up(), None);

    let mut nested = PaneTab::new("C:/sandbox/a", "C:/sandbox");
    assert_eq!(
        nested.go_up(),
        Some(PaneSource::Directory(PathBuf::from("C:/sandbox")))
    );
    assert_eq!(nested.go_up(), None);
}

#[test]
fn shift_up_shrinks_the_range() {
    let mut pane = range_pane();
    pane.set_cursor(1, false);

    // Диапазон включает якорь и не включает строку под курсором: сдвиг вниз
    // отмечает пройденный файл, а не тот, на который курсор только что встал.
    pane.move_cursor(1, true);
    assert_eq!(pane.marked().len(), 1);
    pane.move_cursor(1, true);
    assert_eq!(pane.marked().len(), 2);
    pane.move_cursor(1, true);
    assert_eq!(pane.marked().len(), 3);

    pane.move_cursor(-1, true);
    assert_eq!(pane.marked().len(), 2);
    pane.move_cursor(-1, true);
    assert_eq!(pane.marked().len(), 1);
    pane.move_cursor(-1, true);

    // Возврат к якорю снимает весь диапазон целиком.
    assert_eq!(pane.marked().len(), 0);
    for name in [
        "alpha.txt",
        "bravo.txt",
        "charlie.txt",
        "delta.txt",
        "echo.txt",
    ] {
        assert!(!pane.is_marked(&PathBuf::from(format!("C:/sandbox/work/{name}"))));
    }
}

#[test]
fn shift_range_keeps_earlier_marks() {
    let mut pane = range_pane();
    assert!(pane.toggle_mark_at(1));
    pane.set_cursor(2, false);

    pane.move_cursor(1, true);
    pane.move_cursor(1, true);

    for name in ["alpha.txt", "bravo.txt", "charlie.txt"] {
        assert!(
            pane.is_marked(&PathBuf::from(format!("C:/sandbox/work/{name}"))),
            "{name} потерялась"
        );
    }
    for name in ["delta.txt", "echo.txt"] {
        assert!(
            !pane.is_marked(&PathBuf::from(format!("C:/sandbox/work/{name}"))),
            "{name} отмечена лишний раз"
        );
    }
}

#[test]
fn shift_click_includes_the_clicked_row() {
    let mut pane = range_pane();
    assert!(pane.toggle_mark_at(5));
    pane.set_cursor(2, false);

    pane.extend_cursor_to(4);

    for name in ["bravo.txt", "charlie.txt", "delta.txt", "echo.txt"] {
        assert!(
            pane.is_marked(&PathBuf::from(format!("C:/sandbox/work/{name}"))),
            "{name} не попала в диапазон клика"
        );
    }
    assert!(!pane.is_marked(Path::new("C:/sandbox/work/alpha.txt")));

    pane.extend_cursor_to(2);

    assert!(pane.is_marked(Path::new("C:/sandbox/work/bravo.txt")));
    assert!(pane.is_marked(Path::new("C:/sandbox/work/echo.txt")));
    for name in ["charlie.txt", "delta.txt"] {
        assert!(!pane.is_marked(&PathBuf::from(format!("C:/sandbox/work/{name}"))));
    }
}

#[test]
fn sort_mid_range_keeps_anchor_on_the_same_path() {
    let mut pane = range_pane();
    pane.set_cursor(1, false);
    pane.move_cursor(1, true);
    pane.move_cursor(1, true);

    pane.toggle_sort(SortKey::Size);

    // New size order: echo, delta, charlie, bravo, alpha. The anchor is still
    // alpha and the cursor is still charlie, so the range follows the paths:
    // bravo and alpha stay inside, charlie stays the cursor and is excluded.
    for name in ["alpha.txt", "bravo.txt"] {
        assert!(
            pane.is_marked(&PathBuf::from(format!("C:/sandbox/work/{name}"))),
            "{name} выпала из диапазона"
        );
    }
    for name in ["charlie.txt", "delta.txt", "echo.txt"] {
        assert!(
            !pane.is_marked(&PathBuf::from(format!("C:/sandbox/work/{name}"))),
            "{name} осталась сиротой"
        );
    }
}

#[test]
fn filter_hiding_the_anchor_drops_the_range() {
    let mut pane = range_pane();
    let echo = PathBuf::from("C:/sandbox/work/echo.txt");
    assert!(pane.toggle_mark_at(5));
    pane.set_cursor(1, false);
    pane.move_cursor(1, true);
    pane.move_cursor(1, true);

    pane.set_filter("charlie");

    assert_eq!(pane.marked().len(), 1);
    assert!(pane.is_marked(&echo));
    for name in ["alpha.txt", "bravo.txt", "charlie.txt"] {
        assert!(!pane.is_marked(&PathBuf::from(format!("C:/sandbox/work/{name}"))));
    }
}

#[test]
fn parent_row_is_never_marked() {
    let mut pane = PaneTab::new("C:/sandbox", "C:/sandbox");
    pane.set_entries(vec![dir("work")]);
    assert!(pane.toggle_mark_at(0));

    pane.enter("C:/sandbox/work");
    pane.enter("C:/sandbox/work/nested");
    pane.set_entries(Vec::new());

    let parent = &pane.rows()[0];
    assert!(parent.is_parent());
    assert_eq!(parent.path(), Path::new("C:/sandbox/work"));
    assert!(pane.marked().contains(parent.path()));
    assert!(!row_is_marked(pane.marked(), parent));
    assert_eq!(pane.marked_stats().0, 0);
    assert_eq!(pane.visible_mark_count(), 0);
    assert!(pane.targets().is_empty());
}

#[test]
fn virtual_sources_have_no_parent_up_or_watcher() {
    let mut pane = PaneTab::new("C:/sandbox", "C:/sandbox");
    pane.enter_source(PaneSource::Basket { id: 7 });
    pane.set_entries(vec![file("a.txt", 1)]);

    assert_eq!(pane.rows().len(), 1);
    assert!(!pane.rows()[0].is_parent());
    assert!(!pane.can_go_up());
    assert_eq!(pane.go_up(), None);
    assert!(pane.watch_target().is_none());
    assert_eq!(pane.path(), None);
    assert_eq!(
        pane.activate_current(),
        Some(Activation::Open(PathBuf::from("C:/sandbox/work/a.txt")))
    );
}
