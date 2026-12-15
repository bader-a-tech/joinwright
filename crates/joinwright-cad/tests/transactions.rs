//! Transactions when FreeCAD itself fails to commit or roll back.

use joinwright_cad::fake::FakeCad;
use joinwright_cad::{Cad, CadError, CadErrorKind, CadExt, ShapeSpec};
use std::panic::{AssertUnwindSafe, catch_unwind};

const BOX: ShapeSpec = ShapeSpec::Box {
    length: 10.0,
    width: 10.0,
    height: 10.0,
};

fn fake() -> FakeCad {
    let mut cad = FakeCad::new();
    cad.new_document("Doc").unwrap();
    cad
}

fn count(cad: &mut FakeCad) -> usize {
    cad.objects("Doc").unwrap().len()
}

#[test]
fn a_commit_that_fails_is_rolled_back_and_says_so() {
    let mut cad = fake();
    cad.fail_commits(true);
    let error = cad
        .transaction("Doc", "Box", |cad| {
            cad.create_shape("Doc", &BOX, None, None)
        })
        .unwrap_err();
    assert_eq!(error.kind, CadErrorKind::Failed);
    assert!(error.message.contains("commit"), "{error}");
    assert!(error.message.contains("rolled back"), "{error}");
    assert_eq!(count(&mut cad), 0);
    // Nothing was left open: the next change works.
    cad.fail_commits(false);
    cad.transaction("Doc", "Box", |cad| {
        cad.create_shape("Doc", &BOX, None, None)
    })
    .unwrap();
    assert_eq!(count(&mut cad), 1);
}

#[test]
fn a_rollback_that_fails_tells_the_agent_to_check_and_undo() {
    let mut cad = fake();
    cad.fail_aborts(true);
    let error = cad
        .transaction("Doc", "Half done", |cad| -> Result<(), CadError> {
            cad.create_shape("Doc", &BOX, None, None)?;
            Err(CadError::not_possible("the second step can't be done"))
        })
        .unwrap_err();
    assert_eq!(error.kind, CadErrorKind::Failed);
    assert!(
        error.message.contains("the second step can't be done"),
        "{error}"
    );
    assert!(
        error
            .message
            .contains("couldn't roll back the change; check the document and use undo"),
        "{error}"
    );
}

#[test]
fn a_failed_commit_and_a_failed_rollback_are_both_reported() {
    let mut cad = fake();
    cad.fail_commits(true);
    cad.fail_aborts(true);
    let error = cad
        .transaction("Doc", "Box", |cad| {
            cad.create_shape("Doc", &BOX, None, None)
        })
        .unwrap_err();
    assert_eq!(error.kind, CadErrorKind::Failed);
    assert!(error.message.contains("commit"), "{error}");
    assert!(error.message.contains("couldn't roll back"), "{error}");
}

#[test]
fn a_panic_keeps_a_failed_rollback_in_its_message() {
    let mut cad = fake();
    cad.fail_aborts(true);
    let panic = catch_unwind(AssertUnwindSafe(|| {
        let _ = cad.transaction("Doc", "Panics", |cad| -> Result<(), CadError> {
            cad.create_shape("Doc", &BOX, None, None)?;
            panic!("boom")
        });
    }))
    .unwrap_err();
    let message = panic
        .downcast_ref::<String>()
        .cloned()
        .expect("a message the job queue can show");
    assert!(message.contains("boom"), "{message}");
    assert!(message.contains("couldn't roll back"), "{message}");
}

#[test]
fn a_panic_with_a_good_rollback_keeps_its_own_payload() {
    let mut cad = fake();
    let panic = catch_unwind(AssertUnwindSafe(|| {
        let _ = cad.transaction("Doc", "Panics", |cad| -> Result<(), CadError> {
            cad.create_shape("Doc", &BOX, None, None)?;
            panic!("boom")
        });
    }))
    .unwrap_err();
    assert_eq!(panic.downcast_ref::<&str>(), Some(&"boom"));
    assert_eq!(count(&mut cad), 0);
}
