//! The in-memory FreeCAD: each method's usual case and its main error.

use joinwright_cad::fake::FakeCad;
use joinwright_cad::{
    BooleanOp, Cad, CadError, CadErrorKind, CadExt, ExportFormat, Measurement, Placement, Plane,
    PropertyValue, Rotation, ShapeSpec, Vector, ViewDirection,
};
use joinwright_core::catalog::Catalog;
use joinwright_core::hardware::HardwareId;
use joinwright_core::material::{EdgeBandId, MaterialId};
use joinwright_core::template::{BackStyle, CarcassParams, Connector, Template, TopBottomStyle};
use joinwright_core::units::Length;
use joinwright_engine::{Command, Engine};
use joinwright_scene::Scene;

const BOX: ShapeSpec = ShapeSpec::Box {
    length: 100.0,
    width: 60.0,
    height: 40.0,
};

fn kind<T: std::fmt::Debug>(result: Result<T, CadError>) -> CadErrorKind {
    result.expect_err("should have failed").kind
}

fn close(a: f64, b: f64) -> bool {
    (a - b).abs() < 1e-6 * b.abs().max(1.0)
}

fn at(x: f64, y: f64, z: f64) -> Placement {
    Placement {
        position: Vector::new(x, y, z),
        rotation: Rotation::default(),
    }
}

/// A fake with one document, "Doc", and the name it got.
fn with_doc() -> FakeCad {
    let mut cad = FakeCad::new();
    assert_eq!(cad.new_document("Doc").unwrap().name, "Doc");
    cad
}

/// A box made in its own transaction, by name.
fn make_box(cad: &mut FakeCad, placement: Option<Placement>) -> String {
    cad.transaction("Doc", "Box", |cad| {
        cad.create_shape("Doc", &BOX, None, placement.as_ref())
    })
    .unwrap()
    .name
}

fn temp_path(file: &str) -> String {
    std::env::temp_dir()
        .join(format!("joinwright-fake-{}-{file}", std::process::id()))
        .display()
        .to_string()
}

#[test]
fn documents_are_made_listed_and_closed() {
    let mut cad = FakeCad::new();
    assert!(cad.documents().unwrap().is_empty());
    let first = cad.new_document("Shop").unwrap();
    assert_eq!(
        (first.name.as_str(), first.label.as_str(), first.objects),
        ("Shop", "Shop", 0)
    );
    assert_eq!(first.file, None);
    // FreeCAD makes names unique identifiers and keeps the label as asked.
    let second = cad.new_document("Shop").unwrap();
    assert_eq!(second.name, "Shop001");
    let odd = cad.new_document("Kitchen unit 2").unwrap();
    assert_eq!(
        (odd.name.as_str(), odd.label.as_str()),
        ("Kitchen_unit_2", "Kitchen unit 2")
    );
    assert_eq!(cad.documents().unwrap().len(), 3);

    cad.close_document("Shop001").unwrap();
    assert_eq!(cad.documents().unwrap().len(), 2);
    assert_eq!(
        kind(cad.close_document("Shop001")),
        CadErrorKind::NoDocument
    );
    assert_eq!(kind(cad.objects("Nowhere")), CadErrorKind::NoDocument);
}

#[test]
fn a_saved_document_opens_again_as_it_was() {
    let mut cad = with_doc();
    make_box(&mut cad, None);
    assert!(cad.documents().unwrap()[0].modified);
    // Never saved, so it needs a path.
    assert_eq!(
        kind(cad.save_document("Doc", None)),
        CadErrorKind::InvalidArgument
    );
    assert_eq!(
        kind(cad.save_document("Doc", Some("relative.FCStd"))),
        CadErrorKind::InvalidArgument
    );
    let path = temp_path("saved.FCStd");
    let saved = cad.save_document("Doc", Some(&path)).unwrap();
    assert_eq!(saved.file.as_deref(), Some(path.as_str()));
    assert!(!saved.modified);
    // Saved once, it saves where it came from.
    assert_eq!(
        cad.save_document("Doc", None).unwrap().file,
        Some(path.clone())
    );

    let objects = cad.objects("Doc").unwrap();
    // Already open: the same document comes back.
    assert_eq!(cad.open_document(&path).unwrap().name, "Doc");
    cad.close_document("Doc").unwrap();
    let opened = cad.open_document(&path).unwrap();
    assert_eq!(opened.label, "Doc");
    assert!(!opened.modified);
    assert_eq!(cad.objects(&opened.name).unwrap(), objects);
    assert_eq!(
        kind(cad.open_document(&temp_path("missing.FCStd"))),
        CadErrorKind::InvalidArgument
    );
}

#[test]
fn shapes_have_bounds_volumes_and_properties() {
    let mut cad = with_doc();
    let name = make_box(&mut cad, Some(at(10.0, 0.0, 5.0)));
    assert_eq!(name, "Box");
    let detail = cad.object("Doc", "Box").unwrap();
    assert_eq!(detail.info.type_id, "Part::Box");
    assert_eq!(detail.info.label, "Box");
    assert!(detail.info.visible);
    let bounds = detail.info.bounds.unwrap();
    assert_eq!(bounds.min, Vector::new(10.0, 0.0, 5.0));
    assert_eq!(bounds.max, Vector::new(110.0, 60.0, 45.0));
    assert!(close(detail.volume.unwrap(), 240_000.0));
    assert!(close(
        detail.area.unwrap(),
        2.0 * (6000.0 + 4000.0 + 2400.0)
    ));
    assert_eq!(
        detail.properties["Length"],
        PropertyValue::Length(100.0),
        "{:?}",
        detail.properties
    );
    assert_eq!(
        detail.properties["Placement"],
        PropertyValue::Placement(at(10.0, 0.0, 5.0))
    );

    let cylinder = cad
        .transaction("Doc", "Cylinder", |cad| {
            cad.create_shape(
                "Doc",
                &ShapeSpec::Cylinder {
                    radius: 10.0,
                    height: 40.0,
                },
                Some("Pin"),
                None,
            )
        })
        .unwrap();
    assert_eq!(
        (cylinder.name.as_str(), cylinder.label.as_str()),
        ("Cylinder", "Pin")
    );
    let bounds = cylinder.bounds.unwrap();
    assert_eq!(bounds.min, Vector::new(-10.0, -10.0, 0.0));
    assert_eq!(bounds.max, Vector::new(10.0, 10.0, 40.0));
    let volume = cad.object("Doc", "Cylinder").unwrap().volume.unwrap();
    assert!(close(volume, std::f64::consts::PI * 100.0 * 40.0));

    // A second box gets FreeCAD's next name.
    assert_eq!(make_box(&mut cad, None), "Box001");
    assert_eq!(kind(cad.object("Doc", "Nothing")), CadErrorKind::NoObject);

    let bad = ShapeSpec::Box {
        length: -1.0,
        width: 1.0,
        height: 1.0,
    };
    let error = cad.transaction("Doc", "Bad", |cad| {
        cad.create_shape("Doc", &bad, None, None)
    });
    assert_eq!(kind(error), CadErrorKind::InvalidArgument);
}

#[test]
fn a_turned_shape_has_turned_bounds() {
    let mut cad = with_doc();
    let turned = Placement {
        position: Vector::default(),
        rotation: Rotation {
            axis: Vector::new(0.0, 0.0, 1.0),
            angle: 90.0,
        },
    };
    make_box(&mut cad, Some(turned));
    let bounds = cad.object("Doc", "Box").unwrap().info.bounds.unwrap();
    assert!(
        close(bounds.min.x, -60.0) && close(bounds.max.x, 0.0),
        "{bounds:?}"
    );
    assert!(
        close(bounds.min.y, 0.0) && close(bounds.max.y, 100.0),
        "{bounds:?}"
    );
}

#[test]
fn changes_outside_a_transaction_are_refused() {
    let mut cad = with_doc();
    assert_eq!(
        kind(cad.create_shape("Doc", &BOX, None, None)),
        CadErrorKind::Failed
    );
    assert!(cad.objects("Doc").unwrap().is_empty());
}

#[test]
fn a_transaction_is_one_undo_step_and_redo_brings_it_back() {
    let mut cad = with_doc();
    cad.transaction("Doc", "Two boxes", |cad| {
        cad.create_shape("Doc", &BOX, None, None)?;
        cad.create_shape("Doc", &BOX, None, None)
    })
    .unwrap();
    assert_eq!(cad.objects("Doc").unwrap().len(), 2);
    cad.undo("Doc").unwrap();
    assert!(cad.objects("Doc").unwrap().is_empty());
    cad.redo("Doc").unwrap();
    assert_eq!(cad.objects("Doc").unwrap().len(), 2);
    assert_eq!(kind(cad.redo("Doc")), CadErrorKind::NotPossible);
    cad.undo("Doc").unwrap();
    assert_eq!(kind(cad.undo("Doc")), CadErrorKind::NotPossible);
}

#[test]
fn a_failed_transaction_leaves_nothing_behind() {
    let mut cad = with_doc();
    make_box(&mut cad, None);
    let error = cad.transaction("Doc", "Half done", |cad| {
        cad.create_shape("Doc", &BOX, None, None)?;
        cad.delete_objects("Doc", &["Missing".to_string()])
    });
    assert_eq!(kind(error), CadErrorKind::NoObject);
    assert_eq!(cad.objects("Doc").unwrap().len(), 1);
    // No undo step was added: one undo takes back the first box.
    cad.undo("Doc").unwrap();
    assert!(cad.objects("Doc").unwrap().is_empty());

    // A panic rolls back too, and carries on unwinding.
    let panicked = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        let _ = cad.transaction("Doc", "Panics", |cad| -> Result<(), CadError> {
            cad.create_shape("Doc", &BOX, None, None)?;
            panic!("boom")
        });
    }));
    assert!(panicked.is_err());
    assert!(cad.objects("Doc").unwrap().is_empty());
    // And the document takes new transactions afterwards.
    make_box(&mut cad, None);
}

#[test]
fn an_empty_transaction_leaves_no_undo_step() {
    let mut cad = with_doc();
    make_box(&mut cad, None);
    cad.transaction("Doc", "Nothing", |_| Ok(())).unwrap();
    cad.undo("Doc").unwrap();
    assert!(cad.objects("Doc").unwrap().is_empty());
}

#[test]
fn a_profile_extrudes_on_its_plane() {
    let mut cad = with_doc();
    let l_shape = [
        [0.0, 0.0],
        [50.0, 0.0],
        [50.0, 10.0],
        [10.0, 10.0],
        [10.0, 30.0],
        [0.0, 30.0],
    ];
    let made = cad
        .transaction("Doc", "Profile", |cad| {
            cad.extrude_profile("Doc", &l_shape, Plane::Xz, 20.0, Some("Bracket"))
        })
        .unwrap();
    assert_eq!(made.label, "Bracket");
    let bounds = made.bounds.unwrap();
    assert_eq!(bounds.min, Vector::new(0.0, 0.0, 0.0));
    assert_eq!(bounds.max, Vector::new(50.0, 20.0, 30.0));
    let area = 50.0 * 10.0 + 10.0 * 20.0;
    let volume = cad.object("Doc", &made.name).unwrap().volume.unwrap();
    assert!(close(volume, area * 20.0), "{volume}");

    let error = cad.transaction("Doc", "Line", |cad| {
        cad.extrude_profile("Doc", &[[0.0, 0.0], [1.0, 1.0]], Plane::Xy, 5.0, None)
    });
    assert_eq!(kind(error), CadErrorKind::InvalidArgument);
}

#[test]
fn booleans_combine_bounds_and_hide_their_inputs() {
    let mut cad = with_doc();
    let base = make_box(&mut cad, None);
    let tool = make_box(&mut cad, Some(at(50.0, 30.0, 20.0)));
    let cut = cad
        .transaction("Doc", "Cut", |cad| {
            cad.boolean(
                "Doc",
                BooleanOp::Cut,
                &base,
                std::slice::from_ref(&tool),
                None,
            )
        })
        .unwrap();
    assert_eq!(cut.type_id, "Part::Cut");
    // A cut keeps the base's bounds.
    assert_eq!(cut.bounds.unwrap().max, Vector::new(100.0, 60.0, 40.0));
    assert!(!cad.object("Doc", &base).unwrap().info.visible);
    assert!(!cad.object("Doc", &tool).unwrap().info.visible);

    let a = make_box(&mut cad, None);
    let b = make_box(&mut cad, Some(at(50.0, 30.0, 20.0)));
    let fused = cad
        .transaction("Doc", "Fuse", |cad| {
            cad.boolean("Doc", BooleanOp::Fuse, &a, std::slice::from_ref(&b), None)
        })
        .unwrap();
    assert_eq!(fused.bounds.unwrap().max, Vector::new(150.0, 90.0, 60.0));
    let common = cad
        .transaction("Doc", "Common", |cad| {
            cad.boolean("Doc", BooleanOp::Common, &a, std::slice::from_ref(&b), None)
        })
        .unwrap();
    let bounds = common.bounds.unwrap();
    assert_eq!(bounds.min, Vector::new(50.0, 30.0, 20.0));
    assert_eq!(bounds.max, Vector::new(100.0, 60.0, 40.0));

    let error = cad.transaction("Doc", "Cut", |cad| {
        cad.boolean("Doc", BooleanOp::Cut, &a, &["Missing".to_string()], None)
    });
    assert_eq!(kind(error), CadErrorKind::NoObject);
    let far = make_box(&mut cad, Some(at(1000.0, 0.0, 0.0)));
    let error = cad.transaction("Doc", "Common", |cad| {
        cad.boolean(
            "Doc",
            BooleanOp::Common,
            &a,
            std::slice::from_ref(&far),
            None,
        )
    });
    assert_eq!(kind(error), CadErrorKind::NotPossible);
}

#[test]
fn fillets_and_chamfers_make_new_objects() {
    let mut cad = with_doc();
    let base = make_box(&mut cad, None);
    let fillet = cad
        .transaction("Doc", "Fillet", |cad| {
            cad.fillet("Doc", &base, None, 2.0, false)
        })
        .unwrap();
    assert_eq!(fillet.type_id, "Part::Fillet");
    assert_eq!(fillet.bounds, cad.object("Doc", &base).unwrap().info.bounds);
    assert!(!cad.object("Doc", &base).unwrap().info.visible);

    let other = make_box(&mut cad, None);
    let chamfer = cad
        .transaction("Doc", "Chamfer", |cad| {
            cad.fillet("Doc", &other, Some(&[1, 2]), 1.0, true)
        })
        .unwrap();
    assert_eq!(chamfer.type_id, "Part::Chamfer");

    // A box has twelve edges, numbered from 1.
    for edges in [[0_u32], [13]] {
        let error = cad.transaction("Doc", "Fillet", |cad| {
            cad.fillet("Doc", &other, Some(&edges), 1.0, false)
        });
        assert_eq!(kind(error), CadErrorKind::InvalidArgument, "{edges:?}");
    }
    // Too big a radius for a 40 mm high box.
    let error = cad.transaction("Doc", "Fillet", |cad| {
        cad.fillet("Doc", &other, None, 25.0, false)
    });
    assert_eq!(kind(error), CadErrorKind::NotPossible);
}

#[test]
fn placement_and_properties_can_be_set() {
    let mut cad = with_doc();
    let name = make_box(&mut cad, None);
    let moved = cad
        .transaction("Doc", "Move", |cad| {
            cad.set_placement("Doc", &name, &at(0.0, 0.0, 100.0))
        })
        .unwrap();
    assert_eq!(moved.bounds.unwrap().min.z, 100.0);

    let detail = cad
        .transaction("Doc", "Longer", |cad| {
            cad.set_property("Doc", &name, "Length", &PropertyValue::Length(250.0))
        })
        .unwrap();
    assert_eq!(detail.info.bounds.unwrap().max.x, 250.0);
    let detail = cad
        .transaction("Doc", "Label", |cad| {
            cad.set_property("Doc", &name, "Label", &PropertyValue::Text("Top".into()))
        })
        .unwrap();
    assert_eq!(detail.info.label, "Top");

    let error = cad.transaction("Doc", "Nope", |cad| {
        cad.set_property("Doc", &name, "Colour", &PropertyValue::Bool(true))
    });
    assert_eq!(kind(error), CadErrorKind::InvalidArgument);
    let error = cad.transaction("Doc", "Nope", |cad| {
        cad.set_property("Doc", &name, "Length", &PropertyValue::Text("long".into()))
    });
    assert_eq!(kind(error), CadErrorKind::InvalidArgument);
    let error = cad.transaction("Doc", "Nope", |cad| {
        cad.set_placement("Doc", "Missing", &Placement::default())
    });
    assert_eq!(kind(error), CadErrorKind::NoObject);
}

#[test]
fn objects_are_deleted_all_or_nothing() {
    let mut cad = with_doc();
    let a = make_box(&mut cad, None);
    let b = make_box(&mut cad, None);
    let error = cad.transaction("Doc", "Delete", |cad| {
        cad.delete_objects("Doc", &[a.clone(), "Missing".to_string()])
    });
    assert_eq!(kind(error), CadErrorKind::NoObject);
    assert_eq!(cad.objects("Doc").unwrap().len(), 2);
    cad.transaction("Doc", "Delete", |cad| {
        cad.delete_objects("Doc", std::slice::from_ref(&a))
    })
    .unwrap();
    let left: Vec<String> = cad
        .objects("Doc")
        .unwrap()
        .into_iter()
        .map(|o| o.name)
        .collect();
    assert_eq!(left, [b]);
}

#[test]
fn sizes_and_distances_are_measured() {
    let mut cad = with_doc();
    let a = make_box(&mut cad, None);
    let b = make_box(&mut cad, Some(at(130.0, 0.0, 0.0)));
    match cad.measure("Doc", &a, None).unwrap() {
        Measurement::Size { size, volume, .. } => {
            assert_eq!(size, Vector::new(100.0, 60.0, 40.0));
            assert!(close(volume.unwrap(), 240_000.0));
        }
        other => panic!("{other:?}"),
    }
    match cad.measure("Doc", &a, Some(&b)).unwrap() {
        Measurement::Distance { distance, from, to } => {
            assert!(close(distance, 30.0));
            assert_eq!(from.x, 100.0);
            assert_eq!(to.x, 130.0);
        }
        other => panic!("{other:?}"),
    }
    assert_eq!(
        kind(cad.measure("Doc", &a, Some("Missing"))),
        CadErrorKind::NoObject
    );
}

#[test]
fn exports_name_what_they_wrote() {
    let mut cad = with_doc();
    let path = temp_path("out.step");
    assert_eq!(
        kind(cad.export("Doc", None, ExportFormat::Step, &path)),
        CadErrorKind::NotPossible
    );
    let a = make_box(&mut cad, None);
    let written = cad.export("Doc", None, ExportFormat::Step, &path).unwrap();
    assert_eq!(written.objects, [a]);
    assert_eq!(written.path, path);
    assert_eq!(
        kind(cad.export(
            "Doc",
            Some(&["Missing".to_string()]),
            ExportFormat::Stl,
            &path
        )),
        CadErrorKind::NoObject
    );
    assert_eq!(
        kind(cad.export("Doc", None, ExportFormat::Step, "out.step")),
        CadErrorKind::InvalidArgument
    );
}

#[test]
fn the_view_is_a_png_with_a_window_and_refused_without() {
    let mut cad = with_doc();
    let png = cad
        .view_image("Doc", ViewDirection::Isometric, 640, 480)
        .unwrap();
    assert!(png.starts_with(b"\x89PNG\r\n\x1a\n"));
    let mut headless = FakeCad::new().without_gui();
    headless.new_document("Doc").unwrap();
    assert_eq!(
        kind(headless.view_image("Doc", ViewDirection::Top, 640, 480)),
        CadErrorKind::NoGui
    );
}

#[test]
fn python_is_off_and_recompute_needs_a_document() {
    let mut cad = with_doc();
    assert_eq!(kind(cad.run_python("print(1)")), CadErrorKind::Disabled);
    cad.recompute("Doc").unwrap();
    assert_eq!(kind(cad.recompute("Nowhere")), CadErrorKind::NoDocument);
}

/// The reference bookcase as a project and its scene.
fn bookcase() -> (String, Scene) {
    let params = CarcassParams {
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
    };
    let mut engine = Engine::new(Catalog::builtin());
    engine
        .apply(Command::AddPiece {
            name: "Bookcase".to_string(),
            template: Template::Carcass(params),
            placement: None,
        })
        .unwrap();
    (
        engine.project().to_json(),
        joinwright_scene::build(engine.pieces(), engine.catalog()),
    )
}

#[test]
fn the_furniture_design_lives_in_the_document() {
    let mut cad = with_doc();
    let mine = make_box(&mut cad, None);
    assert_eq!(cad.furniture_design("Doc").unwrap(), None);
    let (json, scene) = bookcase();
    let drawn = cad
        .transaction("Doc", "Bookcase", |cad| {
            cad.set_furniture("Doc", &json, &scene)
        })
        .unwrap();
    assert_eq!((drawn.pieces, drawn.boards), (1, 8));
    assert_eq!(
        cad.furniture_design("Doc").unwrap().as_deref(),
        Some(json.as_str())
    );

    let objects = cad.objects("Doc").unwrap();
    let root = objects.iter().find(|o| o.label == "Joinwright").unwrap();
    assert_eq!(root.type_id, "App::DocumentObjectGroup");
    let piece = objects.iter().find(|o| o.name == "jw0").unwrap();
    assert_eq!(piece.label, "Bookcase");
    assert_eq!(piece.parent.as_deref(), Some(root.name.as_str()));
    let boards: Vec<_> = objects
        .iter()
        .filter(|o| o.parent.as_deref() == Some("jw0"))
        .collect();
    assert_eq!(boards.len(), 8);
    let side = boards.iter().find(|o| o.name == "jw0_A").unwrap();
    assert_eq!(side.label, "Bookcase: A side");
    assert_eq!(side.type_id, "Part::Feature");
    assert_eq!(
        side.bounds.unwrap().size(),
        Vector::new(18.0, 300.0, 2000.0)
    );

    // Drawing again replaces the boards and leaves my own box alone.
    let empty = Scene::default();
    cad.transaction("Doc", "Empty", |cad| cad.set_furniture("Doc", "{}", &empty))
        .unwrap();
    let names: Vec<String> = cad
        .objects("Doc")
        .unwrap()
        .into_iter()
        .map(|o| o.name)
        .collect();
    assert!(names.contains(&mine), "{names:?}");
    assert!(!names.iter().any(|n| n.starts_with("jw")), "{names:?}");
    assert_eq!(cad.furniture_design("Doc").unwrap().as_deref(), Some("{}"));

    // Undo brings the bookcase back, design and boards together.
    cad.undo("Doc").unwrap();
    assert_eq!(
        cad.furniture_design("Doc").unwrap().as_deref(),
        Some(json.as_str())
    );
    assert_eq!(cad.objects("Doc").unwrap().len(), objects.len());

    // Deleting the Joinwright group takes the design with it.
    let root = root.name.clone();
    cad.transaction("Doc", "Delete", |cad| {
        cad.delete_objects("Doc", std::slice::from_ref(&root))
    })
    .unwrap();
    assert_eq!(cad.furniture_design("Doc").unwrap(), None);

    assert_eq!(
        kind(cad.furniture_design("Nowhere")),
        CadErrorKind::NoDocument
    );
    let error = cad.set_furniture("Doc", &json, &scene);
    assert_eq!(kind(error), CadErrorKind::Failed, "outside a transaction");
}

#[test]
fn two_documents_keep_their_own_designs() {
    let mut cad = with_doc();
    cad.new_document("Other").unwrap();
    let (json, scene) = bookcase();
    cad.transaction("Doc", "Bookcase", |cad| {
        cad.set_furniture("Doc", &json, &scene)
    })
    .unwrap();
    assert_eq!(cad.furniture_design("Other").unwrap(), None);
    assert!(cad.objects("Other").unwrap().is_empty());
}

#[test]
fn undo_leaves_the_users_own_edit_alone() {
    let mut cad = FakeCad::new();
    cad.new_document("D").unwrap();
    cad.transaction("D", "box", |cad| cad.create_shape("D", &BOX, None, None))
        .unwrap();
    cad.user_change("D", "Move", "Mine").unwrap();
    let error = cad.undo("D").expect_err("the user's step is theirs");
    assert_eq!(error.kind, CadErrorKind::NotPossible);
    assert!(error.message.contains("user's own edit"), "{error}");
    assert!(error.message.contains("Move"), "{error}");
    assert_eq!(cad.objects("D").unwrap().len(), 2);
}

#[test]
fn our_steps_are_tagged_and_undo_and_redo_take_only_those() {
    let mut cad = FakeCad::new();
    cad.new_document("D").unwrap();
    cad.user_change("D", "Move", "Mine").unwrap();
    cad.transaction("D", "box", |cad| cad.create_shape("D", &BOX, None, None))
        .unwrap();
    cad.undo("D").unwrap();
    assert_eq!(cad.objects("D").unwrap().len(), 1);
    // Under ours is the user's step, which stays.
    assert_eq!(kind(cad.undo("D")), CadErrorKind::NotPossible);
    cad.redo("D").unwrap();
    assert_eq!(cad.objects("D").unwrap().len(), 2);
}

#[test]
fn nothing_changes_while_the_user_is_editing() {
    let mut cad = FakeCad::new();
    cad.new_document("D").unwrap();
    cad.transaction("D", "box", |cad| cad.create_shape("D", &BOX, None, None))
        .unwrap();
    cad.user_editing("D", true).unwrap();
    let error = cad
        .transaction("D", "box", |cad| cad.create_shape("D", &BOX, None, None))
        .expect_err("the user is editing");
    assert_eq!(error.kind, CadErrorKind::UserEditing);
    assert!(error.message.contains("finish or cancel"), "{error}");
    assert_eq!(kind(cad.undo("D")), CadErrorKind::UserEditing);
    assert_eq!(cad.objects("D").unwrap().len(), 1);
    cad.user_editing("D", false).unwrap();
    cad.undo("D").unwrap();
}
