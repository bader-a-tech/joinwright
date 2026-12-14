use joinwright_core::catalog::Catalog;
use joinwright_core::geometry::Vec3;
use joinwright_core::hardware::HardwareId;
use joinwright_core::material::{EdgeBandId, MaterialId};
use joinwright_core::piece::PieceId;
use joinwright_core::project::{PieceSpec, Project, SCHEMA_VERSION};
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

#[test]
fn undo_and_redo_walk_the_history() {
    let mut engine = with_bookcase();
    let mut params = bookcase();
    params.width = Length::mm(900);
    engine.apply(update(params)).unwrap();
    let wide = engine.pieces().to_vec();

    let undone = engine.undo().unwrap();
    assert_eq!(undone.revision, 3);
    assert_eq!(undone.changes.len(), 7, "undo reports what it changed back");
    assert_eq!(
        engine.pieces()[0].part_by_label("C").unwrap().bounds.size(),
        Vec3::mm(764, 300, 18)
    );

    engine.undo().unwrap();
    assert!(engine.pieces().is_empty());
    assert_eq!(engine.undo(), Err(Rejection::NothingToUndo));

    engine.redo().unwrap();
    engine.redo().unwrap();
    assert_eq!(engine.pieces(), wide.as_slice());
    assert_eq!(engine.redo(), Err(Rejection::NothingToRedo));
}

#[test]
fn a_new_change_clears_redo_and_a_rejection_keeps_it() {
    let mut engine = with_bookcase();
    engine.undo().unwrap();

    let mut narrow = bookcase();
    narrow.width = Length::mm(100);
    assert!(engine.apply(add(narrow)).is_err());
    assert!(engine.redo().is_ok(), "a rejected change leaves redo alone");

    engine.undo().unwrap();
    engine.apply(add(bookcase())).unwrap();
    assert_eq!(engine.redo(), Err(Rejection::NothingToRedo));
}

#[test]
fn loading_a_project_evaluates_it_and_starts_a_fresh_history() {
    let engine = with_bookcase();
    let json = engine.project().to_json();

    let mut loaded = Engine::new(Catalog::builtin());
    let applied = loaded.load(Project::from_json(&json).unwrap()).unwrap();
    assert_eq!(applied.changes.len(), 8);
    assert_eq!(loaded.pieces(), engine.pieces());
    assert_eq!(loaded.undo(), Err(Rejection::NothingToUndo));

    let applied = loaded.apply(add(bookcase())).unwrap();
    assert_eq!(
        applied.added,
        Some(PieceId(1)),
        "ids continue from the loaded pieces"
    );
}

#[test]
fn loading_rejects_an_invalid_or_mismatched_project() {
    let mut engine = with_bookcase();
    let mut params = bookcase();
    params.width = Length::mm(900);
    engine.apply(update(params)).unwrap();
    engine.undo().unwrap();
    let project = engine.project().clone();
    let pieces = engine.pieces().to_vec();
    let revision = engine.revision();

    // Shelves this close are refused by the template before validation sees them.
    let mut overlapping = Project::new(&Catalog::builtin());
    let mut params = bookcase();
    params.fixed_shelves = vec![Length::mm(1000), Length::mm(1005)];
    overlapping.pieces.push(PieceSpec {
        id: PieceId(0),
        name: "Bookcase".to_string(),
        template: Template::Carcass(params),
    });
    match engine.load(overlapping) {
        Err(Rejection::Template {
            source: TemplateError::ShelvesTooClose { .. },
            ..
        }) => {}
        other => panic!("expected the shelves to be too close, got {other:?}"),
    }

    let mut other = engine.project().clone();
    other.catalog_version = "1999.1.0".to_string();
    assert!(matches!(
        engine.load(other),
        Err(Rejection::CatalogMismatch { .. })
    ));

    let mut twice = engine.project().clone();
    twice.pieces.push(twice.pieces[0].clone());
    assert_eq!(
        engine.load(twice),
        Err(Rejection::DuplicatePieceId(PieceId(0)))
    );

    for found in [0, SCHEMA_VERSION + 1] {
        let mut unsupported = engine.project().clone();
        unsupported.schema_version = found;
        assert_eq!(
            engine.load(unsupported),
            Err(Rejection::UnsupportedSchema {
                found,
                supported: SCHEMA_VERSION
            })
        );
    }

    assert_eq!(engine.project(), &project);
    assert_eq!(engine.pieces(), pieces.as_slice());
    assert_eq!(engine.revision(), revision);
    engine.redo().unwrap();
    engine.undo().unwrap();
    engine.undo().unwrap();
    assert_eq!(
        engine.undo(),
        Err(Rejection::NothingToUndo),
        "the history survives a rejected load"
    );
}

#[test]
fn outputs_come_from_the_compiled_pieces() {
    let engine = with_bookcase();
    let cuts = engine.cut_list().unwrap();
    assert_eq!(cuts.len(), 8);
    let hardware = engine.hardware_list().unwrap();
    let count = |id: &str| {
        hardware
            .iter()
            .find(|row| row.hardware.0 == id)
            .map(|row| row.quantity)
    };
    assert!(count("cam-15").is_some_and(|n| n > 0));
    assert!(count("shelf-pin-5").is_some_and(|n| n > 0));
}
