use joinwright_core::catalog::Catalog;
use joinwright_core::geometry::Vec3;
use joinwright_core::hardware::HardwareId;
use joinwright_core::material::{EdgeBandId, MaterialId};
use joinwright_core::piece::PieceId;
use joinwright_core::template::{
    BackStyle, CarcassParams, Connector, Template, TemplateError, TopBottomStyle,
};
use joinwright_core::units::Length;
use joinwright_engine::{ChangeKind, Command, Engine, Rejection};

fn bookcase() -> CarcassParams {
    CarcassParams {
        width: Length::mm(800),
        height: Length::mm(2000),
        depth: Length::mm(300),
        material: MaterialId::new("melamine-white-18"),
        top_bottom: TopBottomStyle::BetweenSides,
        back: BackStyle::Grooved {
            material: MaterialId::new("hdf-3"),
        },
        connector: Connector::CamDowel {
            cam: HardwareId::new("cam-15"),
            dowel: HardwareId::new("dowel-8x30"),
        },
        front_edge_band: Some(EdgeBandId::new("pvc-2")),
        fixed_shelves: vec![Length::mm(1000)],
        adjustable_shelves: vec![Length::mm(400), Length::mm(1500)],
        shelf_pin: HardwareId::new("shelf-pin-5"),
    }
}

fn add(params: CarcassParams) -> Command {
    Command::AddPiece {
        name: "Bookcase".to_string(),
        template: Template::Carcass(params),
    }
}

fn update(params: CarcassParams) -> Command {
    Command::UpdatePiece {
        piece: PieceId(0),
        template: Template::Carcass(params),
    }
}

fn with_bookcase() -> Engine {
    let mut engine = Engine::new(Catalog::builtin());
    engine.apply(add(bookcase())).unwrap();
    engine
}

#[test]
fn adding_a_piece_builds_compiles_and_reports_every_part() {
    let mut engine = Engine::new(Catalog::builtin());
    let applied = engine.apply(add(bookcase())).unwrap();
    assert_eq!((applied.revision, applied.added), (1, Some(PieceId(0))));
    let labels: Vec<&str> = applied.changes.iter().map(|c| c.label.as_str()).collect();
    assert_eq!(labels, ["A", "B", "C", "D", "E", "F", "G", "H"]);
    assert!(
        applied
            .changes
            .iter()
            .all(|c| c.kind == ChangeKind::Added && c.piece == PieceId(0))
    );
    assert!(applied.warnings.is_empty());
    assert!(
        !engine.pieces()[0]
            .part_by_label("A")
            .unwrap()
            .features
            .is_empty(),
        "pieces are compiled"
    );
}

#[test]
fn moving_a_shelf_reports_only_that_shelf() {
    let mut engine = with_bookcase();
    let mut params = bookcase();
    params.fixed_shelves = vec![Length::mm(1064)];
    let applied = engine.apply(update(params)).unwrap();
    assert_eq!(applied.changes.len(), 1);
    assert_eq!(applied.changes[0].label, "F");
    assert_eq!(
        applied.changes[0].kind,
        ChangeKind::Moved {
            by: Vec3::mm(0, 0, 64)
        }
    );
}

#[test]
fn widening_moves_the_right_side_and_resizes_the_panels() {
    let mut engine = with_bookcase();
    let mut params = bookcase();
    params.width = Length::mm(900);
    let applied = engine.apply(update(params)).unwrap();
    assert_eq!(applied.changes.len(), 7);
    let change = |label: &str| {
        applied
            .changes
            .iter()
            .find(|c| c.label == label)
            .unwrap()
            .kind
            .clone()
    };
    assert_eq!(
        change("B"),
        ChangeKind::Moved {
            by: Vec3::mm(100, 0, 0)
        }
    );
    assert_eq!(
        change("C"),
        ChangeKind::Resized {
            from: Vec3::mm(764, 300, 18),
            to: Vec3::mm(864, 300, 18)
        }
    );
}

#[test]
fn a_rejected_change_leaves_everything_untouched() {
    let mut engine = with_bookcase();
    let project = engine.project().clone();
    let pieces = engine.pieces().to_vec();

    // Shelves this close would collide, and the template refuses them before
    // validation ever sees them. A design the template accepts but validation
    // rejects is covered by the engine's own unit tests.
    let mut overlapping = bookcase();
    overlapping.fixed_shelves = vec![Length::mm(1000), Length::mm(1005)];
    match engine.apply(update(overlapping)) {
        Err(Rejection::Template {
            source: TemplateError::ShelvesTooClose { .. },
            ..
        }) => {}
        other => panic!("expected the shelves to be too close, got {other:?}"),
    }

    let mut narrow = bookcase();
    narrow.width = Length::mm(100);
    assert!(matches!(
        engine.apply(update(narrow)),
        Err(Rejection::Template { .. })
    ));

    assert_eq!(
        engine.apply(Command::RemovePiece { piece: PieceId(7) }),
        Err(Rejection::UnknownPiece(PieceId(7)))
    );

    assert_eq!(engine.revision(), 1);
    assert_eq!(engine.project(), &project);
    assert_eq!(engine.pieces(), pieces.as_slice());
}

#[test]
fn renaming_and_removing() {
    let mut engine = with_bookcase();
    let applied = engine
        .apply(Command::RenamePiece {
            piece: PieceId(0),
            name: "Hall".to_string(),
        })
        .unwrap();
    assert!(applied.changes.is_empty());
    assert_eq!(engine.pieces()[0].name, "Hall");

    let applied = engine
        .apply(Command::RemovePiece { piece: PieceId(0) })
        .unwrap();
    assert_eq!(applied.changes.len(), 8);
    assert!(
        applied
            .changes
            .iter()
            .all(|c| c.kind == ChangeKind::Removed)
    );
    assert!(engine.pieces().is_empty());
}

#[test]
fn new_pieces_get_fresh_ids() {
    let mut engine = with_bookcase();
    let applied = engine.apply(add(bookcase())).unwrap();
    assert_eq!(applied.added, Some(PieceId(1)));
}
