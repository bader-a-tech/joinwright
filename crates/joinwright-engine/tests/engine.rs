use joinwright_core::catalog::Catalog;
use joinwright_core::geometry::Vec3;
use joinwright_core::hardware::HardwareId;
use joinwright_core::material::{EdgeBandId, MaterialId};
use joinwright_core::piece::{PieceId, Placement};
use joinwright_core::project::{PieceSpec, Project, SCHEMA_VERSION};
use joinwright_core::template::{
    BackStyle, CarcassParams, Connector, Template, TemplateError, TopBottomStyle,
};
use joinwright_core::units::Length;
use joinwright_engine::{
    Aspect, ChangeKind, Command, Engine, HISTORY_LIMIT, NAME_LIMIT, PIECE_LIMIT, Rejection,
};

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
        base: None,
        fronts: None,
    }
}

fn add(params: CarcassParams) -> Command {
    Command::AddPiece {
        name: "Bookcase".to_string(),
        template: Template::Carcass(params),
        placement: None,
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
fn moving_a_shelf_moves_it_and_redrills_the_sides() {
    let mut engine = with_bookcase();
    let mut params = bookcase();
    params.fixed_shelves = vec![Length::mm(1064)];
    let applied = engine.apply(update(params)).unwrap();
    let redrilled = modified(Aspect::Features);
    assert_eq!(
        summary(&applied.changes),
        [
            ("A", redrilled.clone()),
            ("B", redrilled),
            (
                "F",
                ChangeKind::Moved {
                    by: Vec3::mm(0, 0, 64)
                }
            ),
        ]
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
            to: Vec3::mm(864, 300, 18),
            moved_by: None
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
            error: TemplateError::ShelvesTooClose { .. },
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
    let applied = engine.apply(named("Second")).unwrap();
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

    let applied = loaded.apply(named("Second")).unwrap();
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
        placement: None,
        template: Template::Carcass(params),
    });
    match engine.load(overlapping) {
        Err(Rejection::Template {
            error: TemplateError::ShelvesTooClose { .. },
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

fn hardware(engine: &Engine) -> Vec<(String, u32)> {
    engine
        .hardware_list()
        .unwrap()
        .into_iter()
        .map(|row| (row.hardware.0, row.quantity))
        .collect()
}

type Cut = (String, Length, Length, Length, u32);

fn cuts(engine: &Engine) -> Vec<Cut> {
    engine
        .cut_list()
        .unwrap()
        .into_iter()
        .map(|row| {
            (
                row.label,
                row.length,
                row.width,
                row.thickness,
                row.quantity,
            )
        })
        .collect()
}

fn cut(label: &str, length: i64, width: i64, thickness: i64) -> Cut {
    (
        label.to_string(),
        Length::mm(length),
        Length::mm(width),
        Length::mm(thickness),
        1,
    )
}

#[test]
fn outputs_come_from_the_compiled_pieces() {
    let mut engine = with_bookcase();
    // Bottom, top and fixed shelf each meet both sides: six joints, two stations each
    // in a 300 mm deep box, one cam and one dowel per station. Two adjustable shelves
    // rest on four pins each.
    let reference = hardware(&engine);
    assert_eq!(
        reference,
        [
            ("cam-15".to_string(), 12),
            ("dowel-8x30".to_string(), 12),
            ("shelf-pin-5".to_string(), 8),
        ]
    );
    // Banded fronts are cut 2 mm short; the back sits 7 mm deep in each groove.
    let reference_cuts = cuts(&engine);
    assert_eq!(
        reference_cuts,
        [
            cut("A", 2000, 298, 18),
            cut("B", 2000, 298, 18),
            cut("C", 764, 298, 18),
            cut("D", 764, 298, 18),
            cut("E", 1978, 778, 3),
            cut("F", 764, 284, 18),
            cut("G", 762, 284, 18),
            cut("H", 762, 284, 18),
        ]
    );

    let mut params = bookcase();
    params.adjustable_shelves = vec![Length::mm(400)];
    params.width = Length::mm(900);
    engine.apply(update(params)).unwrap();
    assert_eq!(hardware(&engine)[2], ("shelf-pin-5".to_string(), 4));
    assert_ne!(cuts(&engine), reference_cuts);

    engine.undo().unwrap();
    assert_eq!(hardware(&engine), reference);
    assert_eq!(cuts(&engine), reference_cuts);
}

#[test]
fn ids_are_never_reused() {
    let mut engine = with_bookcase();
    engine
        .apply(Command::RemovePiece { piece: PieceId(0) })
        .unwrap();
    let applied = engine.apply(add(bookcase())).unwrap();
    assert_eq!(applied.added, Some(PieceId(1)), "after a removal");

    engine.undo().unwrap();
    let applied = engine.apply(add(bookcase())).unwrap();
    assert_eq!(applied.added, Some(PieceId(2)), "after an undo");
}

#[test]
fn a_project_with_the_last_id_cannot_grow() {
    let mut project = Project::new(&Catalog::builtin());
    project.pieces.push(PieceSpec {
        id: PieceId(u32::MAX),
        name: "Bookcase".to_string(),
        placement: None,
        template: Template::Carcass(bookcase()),
    });
    let mut engine = Engine::new(Catalog::builtin());
    engine.load(project).unwrap();
    let before = engine.project().clone();

    assert_eq!(engine.apply(named("Second")), Err(Rejection::TooManyPieces));
    assert_eq!(engine.project(), &before);
    assert_eq!(engine.revision(), 1);
}

fn named(name: &str) -> Command {
    Command::AddPiece {
        name: name.to_string(),
        template: Template::Carcass(bookcase()),
        placement: None,
    }
}

#[test]
fn names_must_be_present_short_and_unique() {
    let mut engine = with_bookcase();
    assert_eq!(engine.apply(named("")), Err(Rejection::EmptyName));
    assert_eq!(engine.apply(named("   ")), Err(Rejection::EmptyName));
    assert_eq!(
        engine.apply(named(&"x".repeat(NAME_LIMIT + 1))),
        Err(Rejection::NameTooLong {
            length: NAME_LIMIT + 1,
            limit: NAME_LIMIT
        })
    );
    assert!(engine.apply(named(&"é".repeat(NAME_LIMIT))).is_ok());
    assert_eq!(
        engine.apply(named("Bookcase")),
        Err(Rejection::NameTaken("Bookcase".to_string()))
    );
    assert_eq!(
        engine.apply(Command::RenamePiece {
            piece: PieceId(1),
            name: "Bookcase".to_string()
        }),
        Err(Rejection::NameTaken("Bookcase".to_string()))
    );
    assert_eq!(engine.revision(), 2);
}

#[test]
fn a_project_holds_a_limited_number_of_pieces() {
    let mut full = Project::new(&Catalog::builtin());
    for i in 0..=PIECE_LIMIT {
        full.pieces.push(PieceSpec {
            id: PieceId(i as u32),
            name: format!("Case {i}"),
            placement: None,
            template: Template::Carcass(bookcase()),
        });
    }
    let mut engine = with_bookcase();
    assert_eq!(
        engine.load(full.clone()),
        Err(Rejection::PieceLimit {
            count: PIECE_LIMIT + 1,
            limit: PIECE_LIMIT
        })
    );

    full.pieces.pop();
    engine.load(full).unwrap();
    assert_eq!(
        engine.apply(named("One more")),
        Err(Rejection::PieceLimit {
            count: PIECE_LIMIT + 1,
            limit: PIECE_LIMIT
        })
    );
}

#[test]
fn history_keeps_only_the_newest_changes() {
    let mut engine = with_bookcase();
    for i in 0..HISTORY_LIMIT {
        engine
            .apply(Command::RenamePiece {
                piece: PieceId(0),
                name: format!("Case {i}"),
            })
            .unwrap();
    }
    for _ in 0..HISTORY_LIMIT {
        engine.undo().unwrap();
    }
    assert_eq!(engine.undo(), Err(Rejection::NothingToUndo));
    assert_eq!(
        engine.pieces()[0].name,
        "Bookcase",
        "the add was dropped, the first rename undone"
    );
}

#[test]
fn a_change_that_changes_nothing_is_not_kept() {
    let mut engine = with_bookcase();
    let same = engine.apply(update(bookcase())).unwrap();
    assert_eq!((same.revision, same.changes.len()), (1, 0));
    let same = engine
        .apply(Command::RenamePiece {
            piece: PieceId(0),
            name: "Bookcase".to_string(),
        })
        .unwrap();
    assert_eq!((same.revision, same.added), (1, None));
    engine.undo().unwrap();
    assert_eq!(engine.undo(), Err(Rejection::NothingToUndo));
}

fn modified(aspect: Aspect) -> ChangeKind {
    ChangeKind::Modified {
        aspects: vec![aspect],
    }
}

fn summary(changes: &[joinwright_engine::Change]) -> Vec<(&str, ChangeKind)> {
    changes
        .iter()
        .map(|c| (c.label.as_str(), c.kind.clone()))
        .collect()
}

#[test]
fn a_new_connector_modifies_the_drilled_parts() {
    let mut engine = with_bookcase();
    let mut params = bookcase();
    params.connector = Connector::Confirmat {
        screw: HardwareId::new("confirmat-7x50"),
    };
    let applied = engine.apply(update(params)).unwrap();
    let features = modified(Aspect::Features);
    assert_eq!(
        summary(&applied.changes),
        [
            ("A", features.clone()),
            ("B", features.clone()),
            ("C", features.clone()),
            ("D", features.clone()),
            ("F", features),
        ]
    );
}

#[test]
fn dropping_the_edge_band_modifies_the_banded_parts() {
    let mut engine = with_bookcase();
    let mut params = bookcase();
    params.front_edge_band = None;
    let applied = engine.apply(update(params)).unwrap();
    let labels: Vec<&str> = applied.changes.iter().map(|c| c.label.as_str()).collect();
    assert_eq!(labels, ["A", "B", "C", "D", "F", "G", "H"]);
    assert!(
        applied
            .changes
            .iter()
            .all(|c| c.kind == modified(Aspect::EdgeBanding))
    );
}

#[test]
fn a_taller_case_moves_the_top_and_resizes_the_sides_and_back() {
    let mut engine = with_bookcase();
    let mut params = bookcase();
    params.height = Length::mm(2100);
    let applied = engine.apply(update(params)).unwrap();
    let side = ChangeKind::Resized {
        from: Vec3::mm(18, 300, 2000),
        to: Vec3::mm(18, 300, 2100),
        moved_by: None,
    };
    assert_eq!(
        summary(&applied.changes),
        [
            ("A", side.clone()),
            ("B", side),
            (
                "D",
                ChangeKind::Moved {
                    by: Vec3::mm(0, 0, 100)
                }
            ),
            (
                "E",
                ChangeKind::Resized {
                    from: Vec3::mm(778, 3, 1978),
                    to: Vec3::mm(778, 3, 2078),
                    moved_by: None
                }
            ),
            // The shelf stays put, but its fittings are placed relative to the middle of
            // the case, which moved up.
            ("F", modified(Aspect::Features)),
        ]
    );
}

#[test]
fn loading_reports_the_old_parts_removed_then_the_new_ones_added() {
    let mut engine = with_bookcase();
    let mut project = engine.project().clone();
    project.pieces[0].id = PieceId(5);
    let applied = engine.load(project).unwrap();
    assert_eq!(applied.changes.len(), 16);
    assert!(
        applied.changes[..8]
            .iter()
            .all(|c| c.kind == ChangeKind::Removed && c.piece == PieceId(0))
    );
    assert!(
        applied.changes[8..]
            .iter()
            .all(|c| c.kind == ChangeKind::Added && c.piece == PieceId(5))
    );
    let applied = engine.apply(named("Next")).unwrap();
    assert_eq!(applied.added, Some(PieceId(6)));
}

#[test]
fn rejections_explain_themselves() {
    let mut engine = with_bookcase();
    let mut narrow = bookcase();
    narrow.width = Length::mm(100);
    let text = engine.apply(update(narrow)).unwrap_err().to_string();
    assert!(text.starts_with("piece 0 \"Bookcase\": "), "{text}");
    assert!(text.contains("must be at least"), "{text}");
}

#[test]
fn a_huge_carcass_is_refused_fast_and_changes_nothing() {
    let mut engine = with_bookcase();
    let before = engine.project().clone();
    let mut huge = bookcase();
    huge.depth = Length::mm(100_000_000);
    let started = std::time::Instant::now();
    let rejection = engine
        .apply(Command::AddPiece {
            name: "Huge".to_string(),
            template: Template::Carcass(huge),
            placement: None,
        })
        .unwrap_err();
    let elapsed = started.elapsed();
    assert!(elapsed.as_millis() < 100, "took {elapsed:?}");
    assert!(
        matches!(
            rejection,
            Rejection::Template {
                error: TemplateError::TooLarge {
                    dimension: "depth",
                    ..
                },
                ..
            }
        ),
        "{rejection:?}"
    );
    assert_eq!(rejection.code(), "TEMPLATE");
    assert!(
        rejection.to_string().contains("at most 10000"),
        "{rejection}"
    );
    assert_eq!(engine.project(), &before);
}

/// The most work one carcass can ask for: every dimension at the maximum, an applied
/// back screwed all round, and the most shelves allowed. It must still be quick, so a
/// client can't stall the server with any one change.
#[test]
fn the_largest_allowed_carcass_is_still_quick() {
    use joinwright_core::catalog::MAX_LENGTH;
    use joinwright_core::template::MAX_SHELVES;
    let mut params = bookcase();
    params.width = MAX_LENGTH;
    params.height = MAX_LENGTH;
    params.depth = MAX_LENGTH;
    params.back = BackStyle::Applied {
        material: MaterialId::new("hdf-3"),
        screw: HardwareId::new("screw-3.5x16"),
    };
    // Fixed shelves every 192 mm from 200 mm, and adjustable ones between them.
    params.fixed_shelves = (0..MAX_SHELVES as i64)
        .map(|i| Length::mm(200 + 192 * i))
        .collect();
    params.adjustable_shelves = (0..MAX_SHELVES as i64)
        .map(|i| Length::mm(296 + 192 * i))
        .collect();
    let mut engine = Engine::new(Catalog::builtin());
    let started = std::time::Instant::now();
    let outcome = engine.apply(add(params));
    let elapsed = started.elapsed();
    // Every panel is far larger than a sheet, so the design is refused, but only after
    // it has been built, compiled and fully checked: the slowest path there is.
    match outcome {
        Err(Rejection::Invalid(report)) => assert!(!report.issues.is_empty()),
        other => panic!("expected an invalid design, got {other:?}"),
    }
    // About 0.6 s in a debug build and 30 ms in release; it took 9 s before the hole
    // check stopped comparing every pair.
    assert!(elapsed.as_secs_f64() < 3.0, "took {elapsed:?}");
}

#[test]
fn a_project_from_the_previous_catalog_loads_and_saves_with_the_new_one() {
    let mut old = with_bookcase().project().clone();
    old.catalog_version = "2026.11.0".to_string();

    let mut engine = Engine::new(Catalog::builtin());
    engine.load(old).unwrap();
    assert_eq!(engine.pieces().len(), 1);
    assert_eq!(engine.project().catalog_version, "2026.12.0");
    let saved: serde_json::Value = serde_json::from_str(&engine.project().to_json()).unwrap();
    assert_eq!(saved["catalog_version"], "2026.12.0");

    let mut other = engine.project().clone();
    other.catalog_version = "1999.1.0".to_string();
    match engine.load(other) {
        Err(rejection @ Rejection::CatalogMismatch { .. }) => {
            assert_eq!(rejection.code(), "CATALOG_MISMATCH");
        }
        other => panic!("expected a catalog mismatch, got {other:?}"),
    }
}

fn at(x: i64, y: i64, z: i64, rotation: u8) -> Placement {
    Placement {
        x: Length::mm(x),
        y: Length::mm(y),
        z: Length::mm(z),
        rotation,
    }
}

fn place(piece: u32, placement: Option<Placement>) -> Command {
    Command::PlacePiece {
        piece: PieceId(piece),
        placement,
    }
}

#[test]
fn placing_a_piece_moves_it_and_nothing_else() {
    let mut engine = with_bookcase();
    let (cut_list, hardware_list) = (cuts(&engine), hardware(&engine));
    let parts = engine.pieces()[0].parts.clone();
    let applied = engine.apply(place(0, Some(at(1200, 0, 0, 1)))).unwrap();
    assert_eq!(applied.revision, 2);
    assert!(applied.changes.is_empty(), "{:?}", applied.changes);
    assert_eq!(
        engine.project().pieces[0].placement,
        Some(at(1200, 0, 0, 1))
    );
    assert_eq!(engine.pieces()[0].placement, Some(at(1200, 0, 0, 1)));
    // Parts stay in the piece's own frame, so the cut and hardware lists don't change.
    assert_eq!(engine.pieces()[0].parts, parts);
    assert_eq!(cuts(&engine), cut_list);
    assert_eq!(hardware(&engine), hardware_list);
    // The same placement again changes nothing; none takes it away; undo brings it back.
    let again = engine.apply(place(0, Some(at(1200, 0, 0, 1)))).unwrap();
    assert_eq!(again.revision, 2);
    engine.apply(place(0, None)).unwrap();
    assert_eq!(engine.pieces()[0].placement, None);
    engine.undo().unwrap();
    assert_eq!(engine.pieces()[0].placement, Some(at(1200, 0, 0, 1)));
}

#[test]
fn a_piece_can_be_added_where_it_stands() {
    let mut engine = Engine::new(Catalog::builtin());
    engine
        .apply(Command::AddPiece {
            name: "Wall unit".to_string(),
            template: Template::Carcass(bookcase()),
            placement: Some(at(0, -300, 1450, 0)),
        })
        .unwrap();
    assert_eq!(engine.pieces()[0].placement, Some(at(0, -300, 1450, 0)));
    let json: serde_json::Value = serde_json::from_str(&engine.project().to_json()).unwrap();
    assert_eq!(json["pieces"][0]["placement"]["z"], "1450");
}

#[test]
fn a_placement_out_of_the_room_or_overturned_is_refused() {
    let mut engine = with_bookcase();
    let rejection = engine
        .apply(place(0, Some(at(100_001, 0, 0, 0))))
        .unwrap_err();
    assert_eq!(rejection.code(), "BAD_PLACEMENT");
    assert_eq!(
        rejection.to_string(),
        "piece 0 \"Bookcase\": placement x is 100001 mm, more than the 100000 mm (100 m) a piece may stand from the room's origin; give a position between -100000 and 100000"
    );
    let rejection = engine.apply(place(0, Some(at(0, 0, 0, 4)))).unwrap_err();
    assert_eq!(rejection.code(), "BAD_PLACEMENT");
    assert!(
        rejection.to_string().contains("rotation is 4"),
        "{rejection}"
    );
    assert_eq!(
        engine.apply(place(7, Some(at(0, 0, 0, 0)))).unwrap_err(),
        Rejection::UnknownPiece(PieceId(7))
    );
    assert_eq!(engine.project().pieces[0].placement, None);
    assert_eq!(engine.revision(), 1);
    // A project file with a bad placement is refused on load too.
    let mut project = engine.project().clone();
    project.pieces[0].placement = Some(at(0, 0, -200_000, 0));
    assert_eq!(engine.load(project).unwrap_err().code(), "BAD_PLACEMENT");
}
