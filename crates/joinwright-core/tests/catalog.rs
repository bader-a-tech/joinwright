use joinwright_core::catalog::{Catalog, CatalogError, HingeCount};
use joinwright_core::hardware::{HardwareId, HardwareKind};
use joinwright_core::material::{MaterialId, MaterialKind};
use joinwright_core::units::Length;

fn mm(value: i64) -> Length {
    Length::mm(value)
}

fn hardware<'a>(catalog: &'a Catalog, id: &str) -> &'a HardwareKind {
    &catalog
        .hardware(&HardwareId::new(id))
        .unwrap_or_else(|| panic!("no hardware {id}"))
        .kind
}

#[test]
fn the_builtin_catalog_is_2026_12_and_accepts_2026_11() {
    let catalog = Catalog::builtin();
    assert_eq!(catalog.version, "2026.12.0");
    assert_eq!(catalog.compatible_versions, vec!["2026.11.0".to_string()]);
    assert!(catalog.accepts_version("2026.12.0"));
    assert!(catalog.accepts_version("2026.11.0"));
    assert!(!catalog.accepts_version("1999.1.0"));
}

#[test]
fn the_builtin_catalog_has_the_front_and_base_entries() {
    let catalog = Catalog::builtin();
    let board = catalog
        .material(&MaterialId::new("melamine-white-16"))
        .unwrap();
    assert_eq!(board.kind, MaterialKind::Chipboard);
    assert_eq!(board.thickness, mm(16));
    assert_eq!(
        (board.sheet_length, board.sheet_width),
        (mm(2800), mm(2070))
    );
    assert_eq!(
        (board.elastic_modulus_mpa, board.density_kg_m3),
        (3000, 650)
    );

    let HardwareKind::Screw(screw) = hardware(&catalog, "screw-3.5x25") else {
        panic!("screw-3.5x25 is a screw");
    };
    assert_eq!(
        (screw.diameter, screw.length, screw.pilot_diameter),
        (Length::tenth_mm(35), mm(25), mm(2))
    );

    let HardwareKind::Hinge(hinge) = hardware(&catalog, "hinge-110") else {
        panic!("hinge-110 is a hinge");
    };
    assert_eq!(
        [
            hinge.cup_diameter,
            hinge.cup_depth,
            hinge.cup_edge_distance,
            hinge.plate_setback,
            hinge.plate_hole_spacing,
            hinge.plate_hole_diameter,
            hinge.plate_hole_depth,
        ],
        [mm(35), mm(13), mm(4), mm(37), mm(32), mm(5), mm(12)]
    );
    assert_eq!(hinge.min_door_thickness, mm(17));

    let runners = [
        (300, vec![37, 261], vec![35, 227]),
        (350, vec![37, 293], vec![35, 259]),
        (400, vec![37, 261, 357], vec![35, 323]),
        (450, vec![37, 293, 421], vec![35, 355]),
        (500, vec![37, 261, 453], vec![35, 419]),
    ];
    for (length, carcass, boxed) in runners {
        let id = format!("runner-ball-{length}");
        let HardwareKind::Runner(runner) = hardware(&catalog, &id) else {
            panic!("{id} is a runner");
        };
        assert_eq!(runner.length, mm(length), "{id}");
        assert_eq!(runner.side_clearance, Length::tenth_mm(125), "{id}");
        assert_eq!(runner.hole_height, Length::tenth_mm(225), "{id}");
        assert_eq!(
            runner.carcass_holes,
            carcass.into_iter().map(mm).collect::<Vec<_>>(),
            "{id}"
        );
        assert_eq!(
            runner.box_holes,
            boxed.into_iter().map(mm).collect::<Vec<_>>(),
            "{id}"
        );
        assert_eq!(
            (runner.carcass_hole_diameter, runner.carcass_hole_depth),
            (mm(3), mm(10))
        );
        assert_eq!(
            (runner.box_hole_diameter, runner.box_hole_depth),
            (Length::tenth_mm(25), mm(10))
        );
        assert_eq!(runner.min_box_height, mm(60));
    }

    for centers in [96, 128, 160] {
        let id = format!("handle-bar-{centers}");
        let HardwareKind::Handle(handle) = hardware(&catalog, &id) else {
            panic!("{id} is a handle");
        };
        assert_eq!(
            [
                handle.centers,
                handle.hole_diameter,
                handle.length,
                handle.projection
            ],
            [mm(centers), mm(5), mm(centers + 32), mm(30)],
            "{id}"
        );
    }

    let HardwareKind::Leg(leg) = hardware(&catalog, "leg-adjustable-100") else {
        panic!("leg-adjustable-100 is a leg");
    };
    assert_eq!(
        [
            leg.height,
            leg.foot_diameter,
            leg.screw_square,
            leg.pilot_diameter,
            leg.pilot_depth
        ],
        [mm(100), mm(30), mm(40), mm(3), mm(10)]
    );

    let names: Vec<&str> = [
        "hinge-110",
        "runner-ball-400",
        "handle-bar-96",
        "leg-adjustable-100",
    ]
    .into_iter()
    .map(|id| hardware(&catalog, id).name())
    .collect();
    assert_eq!(names, ["hinge", "runner", "handle", "leg"]);
}

#[test]
fn the_builtin_catalog_has_the_front_and_base_rules() {
    let r = Catalog::builtin().rules;
    assert_eq!(r.front_gap, mm(3));
    assert_eq!(r.hinge_end_distance, mm(100));
    assert_eq!(
        r.hinge_counts,
        vec![
            HingeCount {
                up_to: mm(900),
                count: 2
            },
            HingeCount {
                up_to: mm(1600),
                count: 3
            },
            HingeCount {
                up_to: mm(2000),
                count: 4
            },
            HingeCount {
                up_to: mm(2600),
                count: 5
            },
        ]
    );
    assert_eq!(r.drawer_box_material, MaterialId::new("melamine-white-16"));
    assert_eq!(r.drawer_bottom_material, MaterialId::new("hdf-3"));
    assert_eq!(r.drawer_box_screw, HardwareId::new("confirmat-7x50"));
    assert_eq!(r.drawer_front_screw, HardwareId::new("screw-3.5x25"));
    assert_eq!(
        [
            r.drawer_box_bottom_clearance,
            r.drawer_box_top_clearance,
            r.drawer_rear_clearance,
            r.drawer_bottom_setback,
        ],
        [mm(5), mm(30), mm(10), mm(10)]
    );
    assert_eq!(r.drawer_grading_percent, 120);
    assert_eq!(
        [
            r.handle_edge_distance,
            r.handle_center_up_to,
            r.tall_door_from
        ],
        [mm(50), mm(250), mm(1200)]
    );
    assert_eq!(
        [
            r.plinth_setback,
            r.min_plinth_height,
            r.leg_inset,
            r.leg_middle_from,
            r.min_front_size,
        ],
        [mm(50), mm(60), mm(60), mm(1000), mm(100)]
    );
    assert_eq!((r.shelf_load_n_per_m2, r.max_sag_ratio), (1000, 200));
    assert_eq!((r.max_door_width, r.max_drawer_width), (mm(600), mm(1000)));
}

#[test]
fn a_confirmat_takes_the_drawer_box_board() {
    let catalog = Catalog::builtin();
    let HardwareKind::Confirmat(screw) = hardware(&catalog, "confirmat-7x50") else {
        panic!("confirmat-7x50 is a confirmat");
    };
    assert!((screw.min_board_thickness..=screw.max_board_thickness).contains(&mm(16)));
}

/// Changes the built-in catalog and reads it back, so every check runs.
fn reload(change: impl FnOnce(&mut Catalog)) -> Result<Catalog, CatalogError> {
    let mut catalog = Catalog::builtin();
    change(&mut catalog);
    Catalog::from_json(&serde_json::to_string(&catalog).unwrap())
}

/// The refused entry and the problem, or a panic if the catalog was not refused.
fn refused(result: Result<Catalog, CatalogError>) -> (String, String) {
    match result {
        Err(CatalogError::Invalid { id, problem }) => (id, problem),
        other => panic!("expected an invalid entry, got {other:?}"),
    }
}

fn spec<'a, T>(
    catalog: &'a mut Catalog,
    id: &str,
    pick: impl FnOnce(&'a mut HardwareKind) -> Option<&'a mut T>,
) -> &'a mut T {
    let entry = catalog
        .hardware
        .iter_mut()
        .find(|h| h.id.0 == id)
        .unwrap_or_else(|| panic!("no hardware {id}"));
    pick(&mut entry.kind).unwrap_or_else(|| panic!("{id} has another kind"))
}

#[test]
fn a_hinge_count_table_must_rise_and_count_at_least_two() {
    let (id, problem) = refused(reload(|c| c.rules.hinge_counts.clear()));
    assert_eq!(id, "rules");
    assert!(problem.contains("hinge_counts"), "{problem}");

    let (id, problem) = refused(reload(|c| c.rules.hinge_counts[1].up_to = mm(900)));
    assert_eq!(id, "rules");
    assert!(
        problem.contains("900") && problem.contains("rise"),
        "{problem}"
    );

    let (id, problem) = refused(reload(|c| c.rules.hinge_counts[0].count = 1));
    assert_eq!(id, "rules");
    assert!(problem.contains("at least 2"), "{problem}");
}

#[test]
fn drawer_grading_must_not_shrink_drawers() {
    let (id, problem) = refused(reload(|c| c.rules.drawer_grading_percent = 99));
    assert_eq!(id, "rules");
    assert!(
        problem.contains("drawer_grading_percent") && problem.contains("99"),
        "{problem}"
    );
    assert!(reload(|c| c.rules.drawer_grading_percent = 100).is_ok());
}

#[test]
fn rules_must_name_entries_of_the_right_kind() {
    let (id, problem) = refused(reload(|c| {
        c.rules.drawer_box_material = MaterialId::new("oak-40");
    }));
    assert_eq!(id, "rules");
    assert!(
        problem.contains("drawer_box_material") && problem.contains("oak-40"),
        "{problem}"
    );
    let (_, problem) = refused(reload(|c| {
        c.rules.drawer_bottom_material = MaterialId::new("cam-15");
    }));
    assert!(problem.contains("drawer_bottom_material"), "{problem}");
    let (_, problem) = refused(reload(|c| {
        c.rules.drawer_box_screw = HardwareId::new("screw-3.5x25");
    }));
    assert!(
        problem.contains("drawer_box_screw") && problem.contains("confirmat"),
        "{problem}"
    );
    let (_, problem) = refused(reload(|c| {
        c.rules.drawer_front_screw = HardwareId::new("confirmat-7x50");
    }));
    assert!(
        problem.contains("drawer_front_screw") && problem.contains("screw"),
        "{problem}"
    );
    let (_, problem) = refused(reload(|c| {
        c.rules.drawer_front_screw = HardwareId::new("nail-2");
    }));
    assert!(problem.contains("nail-2"), "{problem}");
}

#[test]
fn runner_holes_must_rise_within_the_runner() {
    let (id, problem) = refused(reload(|c| {
        spec(c, "runner-ball-300", |k| match k {
            HardwareKind::Runner(s) => Some(s),
            _ => None,
        })
        .carcass_holes = vec![mm(37), mm(301)];
    }));
    assert_eq!(id, "runner-ball-300");
    assert!(
        problem.contains("301") && problem.contains("300"),
        "{problem}"
    );

    let (id, problem) = refused(reload(|c| {
        spec(c, "runner-ball-300", |k| match k {
            HardwareKind::Runner(s) => Some(s),
            _ => None,
        })
        .box_holes = vec![mm(227), mm(35)];
    }));
    assert_eq!(id, "runner-ball-300");
    assert!(problem.contains("rise"), "{problem}");
}

#[test]
fn a_hinge_cup_must_leave_material_in_the_thinnest_door() {
    let (id, problem) = refused(reload(|c| {
        spec(c, "hinge-110", |k| match k {
            HardwareKind::Hinge(s) => Some(s),
            _ => None,
        })
        .min_door_thickness = mm(16);
    }));
    assert_eq!(id, "hinge-110");
    assert!(
        problem.contains("13") && problem.contains("16") && problem.contains('4'),
        "{problem}"
    );
}

#[test]
fn a_handle_needs_centers() {
    let (id, problem) = refused(reload(|c| {
        spec(c, "handle-bar-96", |k| match k {
            HardwareKind::Handle(s) => Some(s),
            _ => None,
        })
        .centers = Length::ZERO;
    }));
    assert_eq!(id, "handle-bar-96");
    assert!(problem.contains("centers"), "{problem}");
}

#[test]
fn hinge_counts_never_fall_and_stay_sensible() {
    let (id, problem) = refused(reload(|c| c.rules.hinge_counts[2].count = 2));
    assert_eq!(id, "rules");
    assert!(
        problem.contains("hinge_counts") && problem.contains('2') && problem.contains('3'),
        "{problem}"
    );
    assert!(reload(|c| c.rules.hinge_counts[2].count = 3).is_ok());

    let (id, problem) = refused(reload(|c| c.rules.hinge_counts[3].count = 17));
    assert_eq!(id, "rules");
    assert!(
        problem.contains("17") && problem.contains("16"),
        "{problem}"
    );
    assert!(reload(|c| c.rules.hinge_counts[3].count = 16).is_ok());
}

#[test]
fn whole_number_rules_have_upper_limits() {
    for (change, name, max) in [
        (
            (|c: &mut Catalog| c.rules.drawer_grading_percent = 301) as fn(&mut Catalog),
            "drawer_grading_percent",
            "300",
        ),
        (
            |c: &mut Catalog| c.rules.shelf_load_n_per_m2 = 100_001,
            "shelf_load_n_per_m2",
            "100000",
        ),
        (
            |c: &mut Catalog| c.rules.shelf_load_n_per_m2 = 0,
            "shelf_load_n_per_m2",
            "100000",
        ),
        (
            |c: &mut Catalog| c.rules.max_sag_ratio = 10_001,
            "max_sag_ratio",
            "10000",
        ),
    ] {
        let (id, problem) = refused(reload(change));
        assert_eq!(id, "rules");
        assert!(problem.contains(name) && problem.contains(max), "{problem}");
    }
    assert!(
        reload(|c| {
            c.rules.drawer_grading_percent = 300;
            c.rules.shelf_load_n_per_m2 = 100_000;
            c.rules.max_sag_ratio = 10_000;
        })
        .is_ok()
    );
}

#[test]
fn the_drawer_box_screw_takes_the_box_board_and_the_bottom_fits_its_groove() {
    let (id, problem) = refused(reload(|c| {
        spec(c, "confirmat-7x50", |k| match k {
            HardwareKind::Confirmat(s) => Some(s),
            _ => None,
        })
        .min_board_thickness = mm(17);
    }));
    assert_eq!(id, "rules");
    assert!(
        problem.contains("drawer_box_screw") && problem.contains("16") && problem.contains("17"),
        "{problem}"
    );

    // A 16 mm box board keeps 4 mm beside the groove, so the bottom can be 12 thick.
    let (id, problem) = refused(reload(|c| {
        c.rules.drawer_bottom_material = MaterialId::new("melamine-white-16");
    }));
    assert_eq!(id, "rules");
    assert!(
        problem.contains("drawer_bottom_material")
            && problem.contains("16")
            && problem.contains("12"),
        "{problem}"
    );
}

#[test]
fn compatible_versions_name_other_versions() {
    let (id, problem) = refused(reload(|c| c.compatible_versions.push(String::new())));
    assert_eq!(id, "compatible_versions");
    assert!(problem.contains("empty"), "{problem}");

    let (id, problem) = refused(reload(|c| {
        let own = c.version.clone();
        c.compatible_versions.push(own);
    }));
    assert_eq!(id, "compatible_versions");
    assert!(problem.contains("2026.12.0"), "{problem}");
}

#[test]
fn runner_and_handle_sizes_must_agree() {
    let (id, problem) = refused(reload(|c| {
        spec(c, "runner-ball-300", |k| match k {
            HardwareKind::Runner(s) => Some(s),
            _ => None,
        })
        .carcass_holes = vec![mm(37), mm(300)];
    }));
    assert_eq!(id, "runner-ball-300");
    assert!(problem.contains("300"), "{problem}");

    // Holes 22.5 up, 3 across, leave room in a 60 mm box; 59 up does not.
    let (id, problem) = refused(reload(|c| {
        spec(c, "runner-ball-300", |k| match k {
            HardwareKind::Runner(s) => Some(s),
            _ => None,
        })
        .hole_height = mm(59);
    }));
    assert_eq!(id, "runner-ball-300");
    assert!(
        problem.contains("59") && problem.contains("60"),
        "{problem}"
    );

    let (id, problem) = refused(reload(|c| {
        spec(c, "handle-bar-96", |k| match k {
            HardwareKind::Handle(s) => Some(s),
            _ => None,
        })
        .length = mm(95);
    }));
    assert_eq!(id, "handle-bar-96");
    assert!(
        problem.contains("95") && problem.contains("96"),
        "{problem}"
    );
}
