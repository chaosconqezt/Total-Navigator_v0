use std::path::{Path, PathBuf};

use fm_core::{Activation, EntryKind, FileEntry, PaneSource, PaneTab, SortKey};

fn file(name: &str, size: u64) -> FileEntry {
    FileEntry::new(
        name,
        format!("C:/sandbox/work/{name}"),
        EntryKind::File,
        size,
        None,
    )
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
