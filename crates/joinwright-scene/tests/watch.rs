use joinwright_core::catalog::Catalog;
use joinwright_core::project::Project;
use joinwright_scene::watch::{DesignWatcher, Poll, default_design_path};
use std::path::PathBuf;
use std::sync::atomic::{AtomicU32, Ordering};

fn scratch(name: &str) -> PathBuf {
    static NEXT: AtomicU32 = AtomicU32::new(0);
    let dir = std::env::temp_dir().join(format!(
        "joinwright-watch-{}-{}",
        std::process::id(),
        NEXT.fetch_add(1, Ordering::Relaxed)
    ));
    std::fs::create_dir_all(&dir).unwrap();
    dir.join(name)
}

fn empty_project() -> String {
    Project::new(&Catalog::builtin()).to_json()
}

#[test]
fn a_missing_file_is_reported_once_and_then_quietly() {
    let mut watcher = DesignWatcher::new(scratch("design.json"), Catalog::builtin());
    assert!(matches!(watcher.poll(), Poll::Missing));
    assert!(matches!(watcher.poll(), Poll::Unchanged));
}

#[test]
fn a_new_file_gives_a_scene_and_the_same_file_gives_nothing() {
    let path = scratch("design.json");
    std::fs::write(&path, empty_project()).unwrap();
    let mut watcher = DesignWatcher::new(path.clone(), Catalog::builtin());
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
fn a_broken_file_is_reported_with_the_reason_and_the_last_scene_is_kept() {
    let path = scratch("design.json");
    std::fs::write(&path, "{ not json").unwrap();
    let mut watcher = DesignWatcher::new(path.clone(), Catalog::builtin());
    match watcher.poll() {
        Poll::Invalid(reason) => assert!(reason.contains("design.json"), "{reason}"),
        other => panic!("expected Invalid, got {other:?}"),
    }
    assert!(
        matches!(watcher.poll(), Poll::Unchanged),
        "the same broken file is reported once"
    );
    std::fs::write(&path, empty_project()).unwrap();
    assert!(matches!(watcher.poll(), Poll::Changed(_)));
}

#[test]
fn the_default_path_is_in_documents_unless_overridden() {
    let path = default_design_path(None, Some("C:/Users/someone".into()));
    let expected = PathBuf::from("C:/Users/someone")
        .join("Documents")
        .join("Joinwright")
        .join("design.json");
    assert_eq!(path, expected);
    let path = default_design_path(
        Some("D:/jobs/kitchen.json".into()),
        Some("C:/Users/someone".into()),
    );
    assert_eq!(path, PathBuf::from("D:/jobs/kitchen.json"));
}
