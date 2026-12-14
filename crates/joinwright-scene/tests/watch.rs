mod common;

use common::named_engine;
use joinwright_core::catalog::Catalog;
use joinwright_core::project::Project;
use joinwright_scene::watch::{DesignWatcher, MAX_DESIGN_BYTES, Poll, default_design_path};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering};

/// A fresh folder for one test, removed when the test ends.
struct Scratch(PathBuf);

impl Scratch {
    fn new() -> Self {
        static NEXT: AtomicU32 = AtomicU32::new(0);
        let dir = std::env::temp_dir().join(format!(
            "joinwright-watch-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        std::fs::create_dir_all(&dir).unwrap();
        Scratch(dir)
    }

    fn file(&self, name: &str) -> PathBuf {
        self.0.join(name)
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn watcher(path: &Path) -> DesignWatcher {
    DesignWatcher::new(path.to_path_buf(), Catalog::builtin())
}

fn empty_project() -> String {
    Project::new(&Catalog::builtin()).to_json()
}

/// A saved design holding one bookcase with this name.
fn project_named(name: &str) -> String {
    named_engine(&[(name.to_string(), 800)]).project().to_json()
}

fn expect_invalid(poll: Poll) -> String {
    match poll {
        Poll::Invalid(reason) => reason,
        other => panic!("expected Invalid, got {other:?}"),
    }
}

#[test]
fn a_missing_file_is_reported_once_and_then_quietly() {
    let scratch = Scratch::new();
    let mut watcher = watcher(&scratch.file("design.json"));
    assert!(matches!(watcher.poll(), Poll::Missing));
    assert!(matches!(watcher.poll(), Poll::Unchanged));
}

#[test]
fn a_new_file_gives_a_scene_and_the_same_file_gives_nothing() {
    let scratch = Scratch::new();
    let path = scratch.file("design.json");
    std::fs::write(&path, empty_project()).unwrap();
    let mut watcher = watcher(&path);
    match watcher.poll() {
        Poll::Changed(scene) => assert!(scene.groups.is_empty()),
        other => panic!("expected a scene, got {other:?}"),
    }
    assert!(matches!(watcher.poll(), Poll::Unchanged));
    // Rewriting the same bytes is not a change, even though the file was touched.
    std::fs::write(&path, empty_project()).unwrap();
    assert!(matches!(watcher.poll(), Poll::Unchanged));
}

#[test]
fn a_rewrite_of_the_same_length_right_away_is_still_seen() {
    let scratch = Scratch::new();
    let path = scratch.file("design.json");
    let (first, second) = (project_named("Shelf A"), project_named("Shelf B"));
    assert_eq!(first.len(), second.len());
    std::fs::write(&path, &first).unwrap();
    let mut watcher = watcher(&path);
    assert!(matches!(watcher.poll(), Poll::Changed(_)));
    // Same size, and likely the same modification time on a coarse clock.
    std::fs::write(&path, &second).unwrap();
    match watcher.poll() {
        Poll::Changed(scene) => assert_eq!(scene.groups[0].name, "Shelf B"),
        other => panic!("expected the renamed shelf, got {other:?}"),
    }
}

#[test]
fn a_broken_file_is_reported_once_with_the_reason() {
    let scratch = Scratch::new();
    let path = scratch.file("design.json");
    std::fs::write(&path, "{ not json").unwrap();
    let mut watcher = watcher(&path);
    let reason = expect_invalid(watcher.poll());
    assert!(reason.contains("design.json"), "{reason}");
    assert!(
        matches!(watcher.poll(), Poll::Unchanged),
        "the same broken file is reported once"
    );
    std::fs::write(&path, empty_project()).unwrap();
    assert!(matches!(watcher.poll(), Poll::Changed(_)));
}

#[test]
fn a_design_the_engine_refuses_is_invalid() {
    let scratch = Scratch::new();
    let path = scratch.file("design.json");
    let text = project_named("Bookcase").replace("melamine-white-18", "no-such-board");
    // The file itself is well formed; only building it fails.
    assert!(Project::from_json(&text).is_ok());
    std::fs::write(&path, text).unwrap();
    let reason = expect_invalid(watcher(&path).poll());
    assert!(reason.contains("design.json"), "{reason}");
}

#[test]
fn a_file_that_is_not_utf8_is_invalid() {
    let scratch = Scratch::new();
    let path = scratch.file("design.json");
    std::fs::write(&path, [0xff, 0xfe, 0x00, 0x7b]).unwrap();
    let reason = expect_invalid(watcher(&path).poll());
    assert!(reason.contains("UTF-8"), "{reason}");
}

#[test]
fn a_leading_byte_order_mark_is_accepted() {
    let scratch = Scratch::new();
    let path = scratch.file("design.json");
    std::fs::write(&path, format!("\u{feff}{}", empty_project())).unwrap();
    assert!(matches!(watcher(&path).poll(), Poll::Changed(_)));
}

#[test]
fn a_folder_is_invalid_and_reported_once() {
    let scratch = Scratch::new();
    let path = scratch.file("design.json");
    std::fs::create_dir(&path).unwrap();
    let mut watcher = watcher(&path);
    let reason = expect_invalid(watcher.poll());
    assert!(reason.contains("design.json"), "{reason}");
    assert!(matches!(watcher.poll(), Poll::Unchanged));
}

#[test]
fn a_file_over_the_limit_is_refused_without_reading_it() {
    let scratch = Scratch::new();
    let path = scratch.file("design.json");
    let file = std::fs::File::create(&path).unwrap();
    file.set_len(MAX_DESIGN_BYTES + 1).unwrap();
    drop(file);
    let reason = expect_invalid(watcher(&path).poll());
    assert!(reason.contains("limit"), "{reason}");
}

#[test]
fn a_file_that_disappears_and_comes_back_unchanged_is_not_redrawn() {
    let scratch = Scratch::new();
    let path = scratch.file("design.json");
    std::fs::write(&path, empty_project()).unwrap();
    let mut watcher = watcher(&path);
    assert!(matches!(watcher.poll(), Poll::Changed(_)));
    std::fs::remove_file(&path).unwrap();
    assert!(matches!(watcher.poll(), Poll::Missing));
    std::fs::write(&path, empty_project()).unwrap();
    assert!(matches!(watcher.poll(), Poll::Unchanged));
    std::fs::remove_file(&path).unwrap();
    assert!(matches!(watcher.poll(), Poll::Missing));
    std::fs::write(&path, project_named("Bookcase")).unwrap();
    assert!(matches!(watcher.poll(), Poll::Changed(_)));
}

#[test]
fn the_default_path_is_in_documents_unless_overridden() {
    let path = default_design_path(None, Some("C:/Users/someone".into())).unwrap();
    let expected = PathBuf::from("C:/Users/someone")
        .join("Documents")
        .join("Joinwright")
        .join("design.json");
    assert_eq!(path, expected);
    let path = default_design_path(
        Some("D:/jobs/kitchen.json".into()),
        Some("C:/Users/someone".into()),
    )
    .unwrap();
    assert_eq!(path, PathBuf::from("D:/jobs/kitchen.json"));
}

#[test]
fn without_a_home_folder_the_default_path_is_an_error() {
    let error = default_design_path(None, None).unwrap_err();
    assert!(error.contains("JOINWRIGHT_DESIGN"), "{error}");
    assert!(default_design_path(Some(" ".into()), Some(String::new())).is_err());
}
