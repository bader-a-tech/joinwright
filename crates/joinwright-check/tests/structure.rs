mod common;

use common::{bookcase, codes, compiled};
use joinwright_check::{Code, Severity, validate};
use joinwright_core::catalog::Catalog;
use joinwright_core::connection::ConnectionId;
use joinwright_core::feature::{Feature, Groove, Hole, HoleKind};
use joinwright_core::geometry::{Aabb, Axis, Direction, Vec3};
use joinwright_core::material::{EdgeBandId, MaterialId};
use joinwright_core::part::PartId;
use joinwright_core::units::Length;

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

    // A side with no thickness is also the wrong thickness for its board.
    let mut piece = compiled(bookcase());
    piece.parts[0].bounds.max.x = piece.parts[0].bounds.min.x;
    assert_eq!(
        codes(&validate(&[piece], &catalog)),
        vec![Code::PartSize, Code::ThicknessMismatch]
    );

    // The right side loses its own id, so its connections point at nothing.
    let mut piece = compiled(bookcase());
    piece.parts[1].id = PartId(0);
    let report = validate(&[piece], &catalog);
    assert_eq!(codes(&report), vec![Code::DuplicateId, Code::MissingPart]);
    let duplicate = report
        .issues
        .iter()
        .find(|issue| issue.code == Code::DuplicateId)
        .unwrap();
    assert_eq!(duplicate.parts, vec!["A".to_string(), "B".to_string()]);

    let mut piece = compiled(bookcase());
    piece.connections[0].guest = PartId(99);
    assert_eq!(
        codes(&validate(&[piece], &catalog)),
        vec![Code::MissingPart]
    );

    let mut piece = compiled(bookcase());
    piece.connections[0].guest = piece.connections[0].host;
    assert_eq!(
        codes(&validate(&[piece], &catalog)),
        vec![Code::SelfConnection]
    );
}

#[test]
fn reports_banding_thickness_and_grain_problems() {
    let catalog = Catalog::builtin();

    let mut piece = compiled(bookcase());
    piece.parts[0]
        .edge_banding
        .insert(Direction::PosX, EdgeBandId::new("pvc-2"));
    assert_eq!(codes(&validate(&[piece], &catalog)), vec![Code::BandOnFace]);

    let mut piece = compiled(bookcase());
    piece.parts[0].material = MaterialId::new("hdf-3");
    assert_eq!(
        codes(&validate(&[piece], &catalog)),
        vec![Code::ThicknessMismatch]
    );

    let mut piece = compiled(bookcase());
    piece.parts[0].material = MaterialId::new("oak-40");
    assert_eq!(
        codes(&validate(&[piece], &catalog)),
        vec![Code::UnknownMaterial]
    );

    // Turning the side's thickness to its depth also puts its front banding on a
    // face and makes it as thick as it is deep.
    let mut piece = compiled(bookcase());
    piece.parts[0].thickness_axis = Axis::Y;
    assert_eq!(
        codes(&validate(&[piece], &catalog)),
        vec![
            Code::BandOnFace,
            Code::ThicknessMismatch,
            Code::ThicknessAxis
        ]
    );

    let mut piece = compiled(bookcase());
    piece.parts[0].grain_axis = Some(Axis::X);
    assert_eq!(codes(&validate(&[piece], &catalog)), vec![Code::GrainAxis]);
}

/// A corner `um` micrometers from the origin on every axis.
fn corner(um: i64) -> Vec3 {
    let l = Length::from_um(um);
    Vec3::new(l, l, l)
}

#[test]
fn hostile_coordinates_are_reported_without_panicking() {
    let catalog = Catalog::builtin();

    // Corners at both ends of the range: the part is far out and immeasurably thick.
    let mut piece = compiled(bookcase());
    piece.parts[0].bounds.min = corner(i64::MIN / 2);
    piece.parts[0].bounds.max = corner(i64::MAX / 2);
    assert_eq!(
        codes(&validate(&[piece], &catalog)),
        vec![Code::PartSize, Code::ThicknessMismatch]
    );

    // A part of the right size moved far from the origin.
    let mut piece = compiled(bookcase());
    let far = corner(i64::MAX / 2);
    piece.parts[0].bounds.min = piece.parts[0].bounds.min + far;
    piece.parts[0].bounds.max = piece.parts[0].bounds.max + far;
    assert_eq!(codes(&validate(&[piece], &catalog)), vec![Code::PartSize]);
}

fn hostile_hole(entry: Vec3, depth: Length, diameter: Length) -> Feature {
    Feature::Hole(Hole {
        connection: ConnectionId(0),
        kind: HoleKind::DowelFace,
        entry,
        direction: Direction::PosX,
        diameter,
        depth,
        through: false,
    })
}

#[test]
fn hostile_features_are_reported_without_panicking() {
    let catalog = Catalog::builtin();
    let huge = Length::from_um(i64::MAX / 2);

    let mut piece = compiled(bookcase());
    piece.parts[0]
        .features
        .push(hostile_hole(corner(i64::MAX / 2), huge, Length::mm(8)));
    let report = validate(&[piece], &catalog);
    assert_eq!(codes(&report), vec![Code::FeatureOutOfRange]);
    assert_eq!(report.issues.len(), 1);
    assert_eq!(report.issues[0].parts, vec!["A".to_string()]);

    // Each of these starts in range, but would overflow or leave the range when
    // measured: a depth running off the end, a diameter too wide, no depth, no width,
    // and a groove with a corner far away.
    let near = Vec3::mm(9, 100, 100);
    let mut piece = compiled(bookcase());
    let features = &mut piece.parts[0].features;
    features.push(hostile_hole(near, Length::from_um(i64::MAX), Length::mm(8)));
    features.push(hostile_hole(near, Length::mm(8), Length::from_um(i64::MAX)));
    features.push(hostile_hole(near, Length::ZERO, Length::mm(8)));
    features.push(hostile_hole(near, Length::mm(8), Length::from_um(-8000)));
    features.push(Feature::Groove(Groove {
        connection: ConnectionId(0),
        region: Aabb::from_corners(near, corner(i64::MIN / 2)),
    }));
    let report = validate(&[piece], &catalog);
    assert_eq!(codes(&report), vec![Code::FeatureOutOfRange]);
    assert_eq!(report.issues.len(), 5, "{report:?}");
}

#[test]
fn an_out_of_range_part_still_gets_every_other_check() {
    let mut piece = compiled(bookcase());
    let part = &mut piece.parts[0];
    part.bounds.min = corner(i64::MIN / 2);
    part.bounds.max = corner(i64::MAX / 2);
    part.edge_banding
        .insert(Direction::PosX, EdgeBandId::new("pvc-2"));
    part.material = MaterialId::new("oak-40");
    part.grain_axis = Some(Axis::X);
    assert_eq!(
        codes(&validate(&[piece], &Catalog::builtin())),
        vec![
            Code::PartSize,
            Code::BandOnFace,
            Code::UnknownMaterial,
            Code::GrainAxis
        ]
    );
}

#[test]
fn a_part_longer_than_ten_meters_is_reported() {
    let mut piece = compiled(bookcase());
    piece.parts[0].bounds.max.z = piece.parts[0].bounds.min.z + Length::mm(10_001);
    let report = validate(&[piece], &Catalog::builtin());
    assert_eq!(codes(&report), vec![Code::PartSize]);
    assert!(report.issues[0].message.contains("is longer than 10000 mm"));
}

#[test]
fn inverted_bounds_are_reported() {
    let mut piece = compiled(bookcase());
    piece.parts[0].bounds.max.x = piece.parts[0].bounds.min.x - Length::mm(18);
    let report = validate(&[piece], &Catalog::builtin());
    assert_eq!(
        codes(&report),
        vec![Code::PartSize, Code::ThicknessMismatch]
    );
    let size = report
        .issues
        .iter()
        .find(|issue| issue.code == Code::PartSize)
        .unwrap();
    assert!(size.message.contains("is empty or inverted"));
}

#[test]
fn reports_serialize_with_stable_codes() {
    let mut piece = compiled(bookcase());
    piece.parts[1].label = "A".to_string();
    let json = serde_json::to_value(validate(&[piece], &Catalog::builtin())).unwrap();
    assert_eq!(json["issues"][0]["code"], "DUPLICATE_LABEL");
    assert_eq!(json["issues"][0]["severity"], "error");
}

#[test]
fn a_handle_or_leg_joins_a_part_to_itself_and_nothing_else() {
    use joinwright_core::connection::{Connection, Joint};
    use joinwright_core::hardware::HardwareId;

    let catalog = Catalog::builtin();
    let fitting = |id: u32, host: u32, guest: u32, joint: Joint| Connection {
        id: ConnectionId(id),
        host: PartId(host),
        guest: PartId(guest),
        joint,
    };
    let handle = Joint::Handle {
        handle: HardwareId::new("handle-bar-128"),
        at: Default::default(),
    };
    let leg = Joint::Leg {
        leg: HardwareId::new("leg-adjustable-100"),
    };

    let mut piece = compiled(bookcase());
    let next = piece.connections.len() as u32;
    piece.connections.push(fitting(next, 2, 2, handle.clone()));
    piece.connections.push(fitting(next + 1, 2, 2, leg.clone()));
    assert_eq!(codes(&validate(&[piece], &catalog)), vec![]);

    let mut piece = compiled(bookcase());
    piece.connections.push(fitting(next, 0, 2, handle));
    let report = validate(&[piece], &catalog);
    assert_eq!(codes(&report), vec![Code::SinglePartJoint]);
    let issue = &report.issues[0];
    let json = serde_json::to_value(issue).unwrap();
    assert_eq!(json["code"], "SINGLE_PART_JOINT");
    assert_eq!(issue.parts, vec!["A".to_string(), "C".to_string()]);
    assert!(
        issue.message.contains("handle") && issue.message.contains("one part"),
        "{}",
        issue.message
    );

    let mut piece = compiled(bookcase());
    piece.connections.push(fitting(next, 1, 3, leg));
    assert_eq!(
        codes(&validate(&[piece], &catalog)),
        vec![Code::SinglePartJoint]
    );
}
