mod common;

use common::{bookcase, codes, compiled};
use joinwright_check::{Code, Severity, validate};
use joinwright_core::catalog::Catalog;
use joinwright_core::geometry::{Axis, Direction};
use joinwright_core::material::{EdgeBandId, MaterialId};
use joinwright_core::part::PartId;

#[test]
fn the_reference_bookcase_has_no_issues() {
    let report = validate(&[compiled(bookcase())], &Catalog::builtin());
    assert_eq!(report.issues, vec![]);
    assert!(!report.has_errors());
}

#[test]
fn issues_name_the_piece_and_parts() {
    let mut piece = compiled(bookcase());
    piece.parts[1].label = "A".to_string();
    let report = validate(&[piece], &Catalog::builtin());
    let issue = &report.issues[0];
    assert_eq!(
        (issue.code, issue.severity),
        (Code::DuplicateLabel, Severity::Error)
    );
    assert_eq!(issue.piece, "Bookcase");
    assert_eq!(issue.parts, vec!["A".to_string()]);
    assert!(report.has_errors());
}

#[test]
fn reports_bad_sizes_ids_and_references() {
    let catalog = Catalog::builtin();

    let mut piece = compiled(bookcase());
    piece.parts[0].bounds.max.x = piece.parts[0].bounds.min.x;
    assert!(codes(&validate(&[piece], &catalog)).contains(&Code::PartSize));

    let mut piece = compiled(bookcase());
    piece.parts[1].id = PartId(0);
    assert!(codes(&validate(&[piece], &catalog)).contains(&Code::DuplicateId));

    let mut piece = compiled(bookcase());
    piece.connections[0].guest = PartId(99);
    assert!(codes(&validate(&[piece], &catalog)).contains(&Code::MissingPart));

    let mut piece = compiled(bookcase());
    piece.connections[0].guest = piece.connections[0].host;
    assert!(codes(&validate(&[piece], &catalog)).contains(&Code::SelfConnection));
}

#[test]
fn reports_banding_thickness_and_grain_problems() {
    let catalog = Catalog::builtin();

    let mut piece = compiled(bookcase());
    piece.parts[0]
        .edge_banding
        .insert(Direction::PosX, EdgeBandId::new("pvc-2"));
    assert!(codes(&validate(&[piece], &catalog)).contains(&Code::BandOnFace));

    let mut piece = compiled(bookcase());
    piece.parts[0].material = MaterialId::new("hdf-3");
    assert!(codes(&validate(&[piece], &catalog)).contains(&Code::ThicknessMismatch));

    let mut piece = compiled(bookcase());
    piece.parts[0].material = MaterialId::new("oak-40");
    assert!(codes(&validate(&[piece], &catalog)).contains(&Code::UnknownMaterial));

    let mut piece = compiled(bookcase());
    piece.parts[0].thickness_axis = Axis::Y;
    assert!(codes(&validate(&[piece], &catalog)).contains(&Code::ThicknessAxis));

    let mut piece = compiled(bookcase());
    piece.parts[0].grain_axis = Some(Axis::X);
    assert!(codes(&validate(&[piece], &catalog)).contains(&Code::GrainAxis));
}

#[test]
fn reports_serialize_with_stable_codes() {
    let mut piece = compiled(bookcase());
    piece.parts[1].label = "A".to_string();
    let json = serde_json::to_value(validate(&[piece], &Catalog::builtin())).unwrap();
    assert_eq!(json["issues"][0]["code"], "DUPLICATE_LABEL");
    assert_eq!(json["issues"][0]["severity"], "error");
}
