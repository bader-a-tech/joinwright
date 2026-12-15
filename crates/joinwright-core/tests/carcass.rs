use joinwright_core::catalog::Catalog;
use joinwright_core::connection::Joint;
use joinwright_core::geometry::{Aabb, Axis, Direction, Vec3};
use joinwright_core::hardware::HardwareId;
use joinwright_core::hardware::HardwareKind;
use joinwright_core::material::{EdgeBandId, MaterialId};
use joinwright_core::part::Role;
use joinwright_core::piece::{Piece, PieceId};
use joinwright_core::template::{
    BackStyle, CarcassParams, Connector, Crowding, Template, TemplateError, TopBottomStyle,
};
use joinwright_core::units::Length;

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

fn build(params: &CarcassParams) -> Result<Piece, TemplateError> {
    Template::Carcass(params.clone()).build(PieceId(0), "Bookcase", &Catalog::builtin())
}

fn mm(x: i64, y: i64, z: i64) -> Vec3 {
    Vec3::mm(x, y, z)
}

fn bx(min: Vec3, max: Vec3) -> Aabb {
    Aabb::from_corners(min, max)
}

fn bounds(piece: &Piece, label: &str) -> Aabb {
    piece
        .part_by_label(label)
        .unwrap_or_else(|| panic!("no part {label}"))
        .bounds
}

#[test]
fn sides_top_and_bottom_between_sides() {
    let piece = build(&bookcase()).unwrap();
    assert_eq!(bounds(&piece, "A"), bx(mm(0, 0, 0), mm(18, 300, 2000)));
    assert_eq!(bounds(&piece, "B"), bx(mm(782, 0, 0), mm(800, 300, 2000)));
    assert_eq!(bounds(&piece, "C"), bx(mm(18, 0, 0), mm(782, 300, 18)));
    assert_eq!(bounds(&piece, "D"), bx(mm(18, 0, 1982), mm(782, 300, 2000)));
    let roles: Vec<Role> = piece.parts.iter().map(|p| p.role).collect();
    assert_eq!(
        roles,
        [
            Role::Side,
            Role::Side,
            Role::Bottom,
            Role::Top,
            Role::Back,
            Role::FixedShelf,
            Role::AdjustableShelf,
            Role::AdjustableShelf
        ]
    );
}

#[test]
fn top_and_bottom_over_sides() {
    let mut params = bookcase();
    params.top_bottom = TopBottomStyle::OverSides;
    let piece = build(&params).unwrap();
    assert_eq!(bounds(&piece, "A"), bx(mm(0, 0, 18), mm(18, 300, 1982)));
    assert_eq!(bounds(&piece, "C"), bx(mm(0, 0, 0), mm(800, 300, 18)));
    assert_eq!(bounds(&piece, "D"), bx(mm(0, 0, 1982), mm(800, 300, 2000)));
    let first = &piece.connections[0];
    assert_eq!(piece.part(first.host).unwrap().label, "C");
    assert_eq!(piece.part(first.guest).unwrap().label, "A");
}

#[test]
fn grooved_back_sits_in_its_groove() {
    let piece = build(&bookcase()).unwrap();
    let back = piece.part_by_label("E").unwrap();
    assert_eq!(back.role, Role::Back);
    assert_eq!(back.material, MaterialId::new("hdf-3"));
    assert_eq!(back.thickness_axis, Axis::Y);
    assert_eq!(back.bounds, bx(mm(11, 287, 11), mm(789, 290, 1989)));
    assert!(back.edge_banding.is_empty());
}

#[test]
fn applied_back_covers_the_rear_and_shortens_the_box() {
    let mut params = bookcase();
    params.back = BackStyle::Applied {
        material: MaterialId::new("hdf-3"),
        screw: HardwareId::new("screw-3.5x16"),
    };
    params.fixed_shelves.clear();
    params.adjustable_shelves.clear();
    let piece = build(&params).unwrap();
    assert_eq!(bounds(&piece, "A"), bx(mm(0, 0, 0), mm(18, 297, 2000)));
    assert_eq!(bounds(&piece, "E"), bx(mm(0, 297, 0), mm(800, 300, 2000)));
    let screws = piece
        .connections
        .iter()
        .filter(|c| matches!(c.joint, Joint::BackScrews { .. }))
        .count();
    assert_eq!(screws, 4);
}

#[test]
fn applied_back_needs_a_screw_longer_than_the_board() {
    let mut params = bookcase();
    params.back = BackStyle::Applied {
        material: MaterialId::new("birch-ply-18"),
        screw: HardwareId::new("screw-3.5x16"),
    };
    assert_eq!(
        build(&params).unwrap_err(),
        TemplateError::ScrewTooShortForBack {
            screw: "screw-3.5x16".to_string(),
            length: Length::mm(16),
            thickness: Length::mm(18)
        }
    );
    params.back = BackStyle::Applied {
        material: MaterialId::new("birch-ply-18"),
        screw: HardwareId::new("screw-4x30"),
    };
    assert!(build(&params).is_ok());
}

#[test]
fn open_back_has_no_back_panel() {
    let mut params = bookcase();
    params.back = BackStyle::Open;
    let piece = build(&params).unwrap();
    assert!(piece.parts.iter().all(|p| p.role != Role::Back));
    assert_eq!(bounds(&piece, "E"), bx(mm(18, 0, 1000), mm(782, 300, 1018)));
}

#[test]
fn fixed_shelf_stops_in_front_of_the_back() {
    let piece = build(&bookcase()).unwrap();
    assert_eq!(bounds(&piece, "F"), bx(mm(18, 0, 1000), mm(782, 286, 1018)));
}

#[test]
fn adjustable_shelves_snap_to_the_pin_grid() {
    let piece = build(&bookcase()).unwrap();
    let tenths = Length::tenth_mm;
    let g = bounds(&piece, "G");
    assert_eq!((g.min.z, g.max.z), (tenths(4045), tenths(4225)));
    assert_eq!((g.min.x, g.max.x), (Length::mm(19), Length::mm(781)));
    let h = bounds(&piece, "H");
    assert_eq!((h.min.z, h.max.z), (tenths(14925), tenths(15105)));
}

#[test]
fn connections_join_every_part() {
    let piece = build(&bookcase()).unwrap();
    assert_eq!(piece.connections.len(), 14);
    let count =
        |pred: fn(&Joint) -> bool| piece.connections.iter().filter(|c| pred(&c.joint)).count();
    assert_eq!(count(|j| matches!(j, Joint::CamDowel { .. })), 6);
    assert_eq!(count(|j| matches!(j, Joint::BackGroove)), 4);
    assert_eq!(count(|j| matches!(j, Joint::ShelfPins { .. })), 4);
    let first = &piece.connections[0];
    let host = piece.part(first.host).unwrap().label.as_str();
    let guest = piece.part(first.guest).unwrap().label.as_str();
    assert_eq!((host, guest), ("A", "C"));
}

#[test]
fn front_edges_are_banded_except_the_back() {
    let piece = build(&bookcase()).unwrap();
    for part in &piece.parts {
        if part.role == Role::Back {
            assert!(part.edge_banding.is_empty());
        } else {
            assert_eq!(part.edge_banding.len(), 1, "part {}", part.label);
            assert_eq!(
                part.edge_banding.get(&Direction::NegY),
                Some(&EdgeBandId::new("pvc-2"))
            );
        }
    }
}

#[test]
fn rejects_unknown_material() {
    let mut params = bookcase();
    params.material = MaterialId::new("oak-40");
    assert_eq!(
        build(&params),
        Err(TemplateError::UnknownMaterial("oak-40".to_string()))
    );
}

#[test]
fn rejects_a_carcass_that_is_too_narrow() {
    let mut params = bookcase();
    params.width = Length::mm(100);
    assert_eq!(
        build(&params),
        Err(TemplateError::TooSmall {
            dimension: "width",
            min: Length::mm(136),
            actual: Length::mm(100)
        })
    );
}

#[test]
fn rejects_a_shelf_outside_the_opening() {
    let mut params = bookcase();
    params.fixed_shelves = vec![Length::mm(1000), Length::mm(1970)];
    assert_eq!(
        build(&params),
        Err(TemplateError::ShelfOutsideOpening {
            index: 1,
            height: Length::mm(1970),
            low: Length::mm(18),
            high: Length::mm(1964)
        })
    );
}

#[test]
fn rejects_hardware_of_the_wrong_kind() {
    let mut params = bookcase();
    params.connector = Connector::CamDowel {
        cam: HardwareId::new("dowel-8x30"),
        dowel: HardwareId::new("dowel-8x30"),
    };
    assert_eq!(
        build(&params),
        Err(TemplateError::WrongHardwareKind {
            id: "dowel-8x30".to_string(),
            expected: "cam_lock"
        })
    );
}

#[test]
fn rejects_a_board_too_thin_for_the_cam() {
    let mut params = bookcase();
    params.material = MaterialId::new("hdf-3");
    params.back = BackStyle::Open;
    let result = build(&params);
    assert!(
        matches!(&result, Err(TemplateError::BoardDoesNotFit { hardware, .. }) if hardware == "cam-15"),
        "{result:?}"
    );
}

#[test]
fn rejects_a_board_too_thin_for_the_confirmat() {
    let mut params = bookcase();
    params.material = MaterialId::new("hdf-3");
    params.back = BackStyle::Open;
    params.connector = Connector::Confirmat {
        screw: HardwareId::new("confirmat-7x50"),
    };
    let result = build(&params);
    assert!(
        matches!(&result, Err(TemplateError::BoardDoesNotFit { hardware, .. }) if hardware == "confirmat-7x50"),
        "{result:?}"
    );
}

#[test]
fn template_serializes_with_a_template_tag() {
    let json = serde_json::to_value(Template::Carcass(bookcase())).unwrap();
    assert_eq!(json["template"], "carcass");
    assert_eq!(json["width"], "800");
    assert_eq!(json["back"]["style"], "grooved");
    let back: Template = serde_json::from_value(json).unwrap();
    assert_eq!(back, Template::Carcass(bookcase()));
}

#[test]
fn connections_have_the_receiving_face_as_host() {
    let piece = build(&bookcase()).unwrap();
    for c in &piece.connections {
        let host = piece.part(c.host).unwrap();
        let guest = piece.part(c.guest).unwrap();
        match c.joint {
            Joint::BackGroove => assert_eq!(guest.role, Role::Back),
            Joint::ShelfPins { .. } => {
                assert_eq!((host.role, guest.role), (Role::Side, Role::AdjustableShelf))
            }
            _ => assert_ne!(guest.role, Role::Back),
        }
    }
    let mut params = bookcase();
    params.back = BackStyle::Applied {
        material: MaterialId::new("hdf-3"),
        screw: HardwareId::new("screw-3.5x16"),
    };
    let piece = build(&params).unwrap();
    for c in piece
        .connections
        .iter()
        .filter(|c| matches!(c.joint, Joint::BackScrews { .. }))
    {
        assert_eq!(piece.part(c.host).unwrap().role, Role::Back);
    }
}

#[test]
fn confirmat_connector_builds() {
    let mut params = bookcase();
    params.connector = Connector::Confirmat {
        screw: HardwareId::new("confirmat-7x50"),
    };
    let piece = build(&params).unwrap();
    let screws = piece
        .connections
        .iter()
        .filter(|c| matches!(c.joint, Joint::Confirmat { .. }))
        .count();
    assert_eq!(screws, 6);
}

#[test]
fn over_sides_with_a_grooved_back() {
    let mut params = bookcase();
    params.top_bottom = TopBottomStyle::OverSides;
    let piece = build(&params).unwrap();
    assert_eq!(bounds(&piece, "E"), bx(mm(11, 287, 11), mm(789, 290, 1989)));
}

#[test]
fn shelves_are_labelled_by_height() {
    let mut params = bookcase();
    params.fixed_shelves = vec![Length::mm(1500), Length::mm(500)];
    params.adjustable_shelves.clear();
    let piece = build(&params).unwrap();
    assert_eq!(bounds(&piece, "F").min.z, Length::mm(500));
    assert_eq!(bounds(&piece, "G").min.z, Length::mm(1500));
}

#[test]
fn rejects_unknown_fields() {
    let mut json = serde_json::to_value(Template::Carcass(bookcase())).unwrap();
    let shelves = json
        .as_object_mut()
        .unwrap()
        .remove("fixed_shelves")
        .unwrap();
    json["fixed_shelfs"] = shelves;
    assert!(serde_json::from_value::<Template>(json).is_err());
}

#[test]
fn optional_fields_take_their_defaults() {
    let mut json = serde_json::to_value(Template::Carcass(bookcase())).unwrap();
    let object = json.as_object_mut().unwrap();
    for key in [
        "front_edge_band",
        "fixed_shelves",
        "adjustable_shelves",
        "shelf_pin",
    ] {
        object.remove(key);
    }
    let Template::Carcass(params) = serde_json::from_value::<Template>(json).unwrap();
    assert_eq!(params.front_edge_band, None);
    assert!(params.fixed_shelves.is_empty() && params.adjustable_shelves.is_empty());
    assert_eq!(params.shelf_pin, HardwareId::new("shelf-pin-5"));
}

#[test]
fn rejects_a_board_too_thin_for_the_groove() {
    let mut params = bookcase();
    params.material = MaterialId::new("hdf-3");
    assert_eq!(
        build(&params),
        Err(TemplateError::TooThinForGroove {
            thickness: Length::mm(3),
            groove: Length::mm(8),
            required: Length::mm(12)
        })
    );
}

#[test]
fn rejects_a_carcass_too_shallow_for_the_back() {
    let mut params = bookcase();
    params.depth = Length::mm(110);
    assert_eq!(
        build(&params),
        Err(TemplateError::TooSmall {
            dimension: "depth",
            min: Length::mm(114),
            actual: Length::mm(110)
        })
    );
}

#[test]
fn rejects_adjustable_shelves_outside_the_opening() {
    for requested in [
        Length::mm(-1000),
        Length::from_um(i64::MIN),
        Length::mm(1990),
    ] {
        let mut params = bookcase();
        params.adjustable_shelves = vec![requested];
        assert_eq!(
            build(&params),
            Err(TemplateError::AdjustableShelfOutsideOpening {
                index: 0,
                requested,
                low: Length::mm(18),
                high: Length::mm(1964)
            })
        );
    }
}

#[test]
fn rejects_unknown_references() {
    let mut params = bookcase();
    params.front_edge_band = Some(EdgeBandId::new("abs-1"));
    assert_eq!(
        build(&params),
        Err(TemplateError::UnknownEdgeBand("abs-1".to_string()))
    );

    let mut params = bookcase();
    params.connector = Connector::Confirmat {
        screw: HardwareId::new("confirmat-9x90"),
    };
    assert_eq!(
        build(&params),
        Err(TemplateError::UnknownHardware("confirmat-9x90".to_string()))
    );

    let mut params = bookcase();
    params.back = BackStyle::Applied {
        material: MaterialId::new("hdf-3"),
        screw: HardwareId::new("confirmat-7x50"),
    };
    assert_eq!(
        build(&params),
        Err(TemplateError::WrongHardwareKind {
            id: "confirmat-7x50".to_string(),
            expected: "screw"
        })
    );

    let mut params = bookcase();
    params.back = BackStyle::Grooved {
        material: MaterialId::new("mdf-9"),
    };
    assert_eq!(
        build(&params),
        Err(TemplateError::UnknownMaterial("mdf-9".to_string()))
    );
}

#[test]
fn backs_have_vertical_grain() {
    let piece = build(&bookcase()).unwrap();
    assert_eq!(piece.part_by_label("E").unwrap().grain_axis, Some(Axis::Z));
}

#[test]
fn rejects_adjustable_shelves_that_share_a_row() {
    let mut params = bookcase();
    params.adjustable_shelves = vec![Length::mm(400), Length::mm(410)];
    assert_eq!(
        build(&params),
        Err(TemplateError::AdjustableShelvesShareRow {
            row: Length::tenth_mm(4045)
        })
    );
}

fn too_close(
    first: &str,
    second: &str,
    kind: Crowding,
    (from, to): (Length, Length),
    clear_at: Length,
) -> TemplateError {
    TemplateError::ShelvesTooClose {
        first: first.to_string(),
        second: second.to_string(),
        kind,
        from,
        to,
        clear_at,
    }
}

#[test]
fn rejects_fixed_shelves_that_overlap() {
    let mut params = bookcase();
    params.fixed_shelves = vec![Length::mm(1000), Length::mm(1010)];
    assert_eq!(
        build(&params),
        Err(too_close(
            "fixed shelf 0 at 1000 mm",
            "fixed shelf 1 at 1010 mm",
            Crowding::Faces,
            (Length::mm(1010), Length::mm(1018)),
            Length::mm(1018)
        ))
    );
}

#[test]
fn rejects_pin_holes_behind_a_fixed_shelf() {
    // The adjustable shelf snaps to 1044.5 mm, so its pin holes reach down to
    // 1039.5 mm, behind the end of a fixed shelf whose top is at 1042 mm.
    let mut params = bookcase();
    params.fixed_shelves = vec![Length::mm(1024)];
    params.adjustable_shelves = vec![Length::mm(1044)];
    assert_eq!(
        build(&params),
        Err(too_close(
            "fixed shelf 0 at 1024 mm",
            "adjustable shelf 0 at 1044.5 mm on the pin grid",
            Crowding::Faces,
            (Length::tenth_mm(10395), Length::mm(1042)),
            Length::mm(1047)
        ))
    );
    params.fixed_shelves = vec![Length::tenth_mm(10215)];
    assert!(build(&params).is_ok());
}

#[test]
fn rejects_a_fixed_shelf_over_the_cam_housings_of_the_top() {
    // With the top over the sides, the cam housings open on the sides' inside faces
    // between 1950.5 and 1965.5 mm.
    let mut params = bookcase();
    params.top_bottom = TopBottomStyle::OverSides;
    params.fixed_shelves = vec![Length::mm(1935)];
    assert_eq!(
        build(&params),
        Err(too_close(
            "the top",
            "fixed shelf 0 at 1935 mm",
            Crowding::Faces,
            (Length::tenth_mm(19505), Length::mm(1953)),
            Length::tenth_mm(19325)
        ))
    );
    params.fixed_shelves = vec![Length::tenth_mm(19325)];
    assert!(build(&params).is_ok());
}

#[test]
fn confirmat_pilot_holes_need_room_but_not_an_open_face() {
    // With the top over the sides, the confirmat pilot holes run 34 mm down into the
    // sides, from 1948 mm. They are inside the board, so a shelf may cover them, but
    // the shelf's own screw holes must stay clear of them.
    let mut params = bookcase();
    params.top_bottom = TopBottomStyle::OverSides;
    params.connector = Connector::Confirmat {
        screw: HardwareId::new("confirmat-7x50"),
    };
    params.fixed_shelves = vec![Length::mm(1935)];
    assert!(build(&params).is_ok());
    params.fixed_shelves = vec![Length::mm(1940)];
    assert_eq!(
        build(&params),
        Err(too_close(
            "the top",
            "fixed shelf 0 at 1940 mm",
            Crowding::Fittings,
            (Length::mm(1948), Length::tenth_mm(19525)),
            Length::tenth_mm(19355)
        ))
    );

    // The lowest pin row would run into the pilot holes from the bottom.
    params.fixed_shelves = vec![Length::mm(1000)];
    params.adjustable_shelves = vec![Length::mm(50)];
    assert_eq!(
        build(&params),
        Err(too_close(
            "the bottom",
            "adjustable shelf 0 at 52.5 mm on the pin grid",
            Crowding::Fittings,
            (Length::tenth_mm(475), Length::mm(52)),
            Length::mm(57)
        ))
    );
}

#[test]
fn rejects_a_fixed_shelf_over_the_cam_housings_of_the_bottom() {
    // With the bottom over the sides, the cam housings open on the sides' inside
    // faces between 34.5 and 49.5 mm, and the bolt holes run up to 49.5 mm.
    let mut params = bookcase();
    params.top_bottom = TopBottomStyle::OverSides;
    params.fixed_shelves = vec![Length::mm(40)];
    let error = build(&params).unwrap_err();
    assert_eq!(
        error,
        too_close(
            "the bottom",
            "fixed shelf 0 at 40 mm",
            Crowding::Faces,
            (Length::mm(40), Length::tenth_mm(495)),
            Length::tenth_mm(495)
        )
    );
    assert_eq!(
        error.to_string(),
        "the bottom and fixed shelf 0 at 40 mm are too close: on the sides, their panel \
         faces would overlap between 40 and 49.5 mm; the nearest height clear of the \
         bottom for fixed shelf 0 at 40 mm is 49.5 mm"
    );
    params.fixed_shelves = vec![Length::tenth_mm(495)];
    assert!(build(&params).is_ok());
}

#[test]
fn between_sides_shelves_may_sit_close_to_the_bottom_and_top() {
    // Between the sides, the top and bottom only take up their own thickness on the
    // sides, so pin rows right above the bottom and right under the top are fine.
    let mut params = bookcase();
    params.fixed_shelves = vec![Length::mm(1000)];
    params.adjustable_shelves = vec![Length::mm(50), Length::mm(1950)];
    let piece = build(&params).unwrap();
    let lowest = bounds(&piece, "G");
    let highest = bounds(&piece, "H");
    assert_eq!(lowest.min.z, Length::tenth_mm(525));
    assert_eq!(highest.min.z, Length::tenth_mm(19405));

    // Without cams to fit, fixed shelves may rest right on the bottom and under the top.
    params.connector = Connector::Confirmat {
        screw: HardwareId::new("confirmat-7x50"),
    };
    params.adjustable_shelves.clear();
    params.fixed_shelves = vec![Length::mm(18), Length::mm(1964)];
    assert!(build(&params).is_ok());
}

fn covered(covered: &str, by: &str, face: Length) -> TemplateError {
    TemplateError::HousingsCovered {
        covered: covered.to_string(),
        by: by.to_string(),
        face,
        needed: Length::mm(12),
    }
}

#[test]
fn rejects_a_shelf_on_the_cam_housings_of_the_bottom() {
    // Between the sides, the bottom holds cams in its top face at 18 mm. They are
    // 12 mm deep, so a shelf must leave 12 mm above that face to fit them.
    let mut params = bookcase();
    params.adjustable_shelves.clear();
    params.fixed_shelves = vec![Length::mm(18)];
    assert_eq!(
        build(&params),
        Err(covered(
            "the bottom",
            "fixed shelf 0 at 18 mm",
            Length::mm(18)
        ))
    );
    params.fixed_shelves = vec![Length::from_um(29_999)];
    assert!(build(&params).is_err());
    params.fixed_shelves = vec![Length::mm(30)];
    assert!(build(&params).is_ok());
}

#[test]
fn rejects_a_shelf_under_the_cam_housings_of_the_top() {
    // The top holds cams in its underside at 1982 mm.
    let mut params = bookcase();
    params.adjustable_shelves.clear();
    params.fixed_shelves = vec![Length::mm(1964)];
    assert_eq!(
        build(&params),
        Err(covered(
            "the top",
            "fixed shelf 0 at 1964 mm",
            Length::mm(1982)
        ))
    );
    params.fixed_shelves = vec![Length::mm(1952)];
    assert!(build(&params).is_ok());
}

#[test]
fn rejects_a_shelf_resting_on_another_shelfs_cam_housings() {
    // A fixed shelf in the lower half holds cams in its top face, so a second shelf
    // may not rest on it.
    let mut params = bookcase();
    params.adjustable_shelves.clear();
    params.fixed_shelves = vec![Length::mm(500), Length::mm(518)];
    assert_eq!(
        build(&params),
        Err(covered(
            "fixed shelf 0 at 500 mm",
            "fixed shelf 1 at 518 mm",
            Length::mm(518)
        ))
    );
    params.fixed_shelves = vec![Length::mm(500), Length::mm(530)];
    assert!(build(&params).is_ok());
}

#[test]
fn rejects_an_adjustable_shelf_under_a_fixed_shelfs_cam_housings() {
    // With the top and bottom over the sides they hold no cams, but fixed shelves
    // still do. One in the upper half holds them in its underside, so the
    // adjustable shelf below, at 1460.5 mm with its top at 1478.5 mm, needs the
    // fixed shelf no lower than 1490.5 mm.
    let mut params = bookcase();
    params.top_bottom = TopBottomStyle::OverSides;
    params.adjustable_shelves = vec![Length::mm(1460)];
    params.fixed_shelves = vec![Length::mm(1480)];
    assert_eq!(
        build(&params),
        Err(covered(
            "fixed shelf 0 at 1480 mm",
            "adjustable shelf 0 at 1460.5 mm on the pin grid",
            Length::mm(1480)
        ))
    );
    params.fixed_shelves = vec![Length::tenth_mm(14905)];
    assert!(build(&params).is_ok());
}

#[test]
fn a_shelf_exactly_at_the_middle_holds_its_cams_in_its_top_face() {
    // In a carcass 1951 mm high the middle is at 975.5 mm. A fixed shelf at 966.5 mm
    // has its middle there too, so its housings face up and the adjustable shelf
    // right under it, at 948.5 mm with its top at 966.5 mm, covers nothing.
    let mut params = bookcase();
    params.height = Length::mm(1951);
    params.adjustable_shelves = vec![Length::mm(949)];
    params.fixed_shelves = vec![Length::tenth_mm(9665)];
    let piece = build(&params).unwrap();
    assert_eq!(bounds(&piece, "G").min.z, Length::tenth_mm(9485));

    // A micrometer higher, its middle is above the middle of the carcass, so its
    // housings face down onto the adjustable shelf.
    let higher = Length::from_um(966_501);
    params.fixed_shelves = vec![higher];
    assert_eq!(
        build(&params),
        Err(covered(
            "fixed shelf 0 at 966.501 mm",
            "adjustable shelf 0 at 948.5 mm on the pin grid",
            higher
        ))
    );
}

/// The built-in catalog with the cam housing made `depth` deep and set back `setback`.
fn catalog_with_cam(depth: i64, setback: i64) -> Catalog {
    let mut catalog = Catalog::builtin();
    for hardware in &mut catalog.hardware {
        if let HardwareKind::CamLock(spec) = &mut hardware.kind {
            spec.housing_depth = Length::mm(depth);
            spec.housing_setback = Length::mm(setback);
        }
    }
    catalog
}

#[test]
fn housing_clearance_follows_the_catalog() {
    let build_with = |params: &CarcassParams, catalog: &Catalog| {
        Template::Carcass(params.clone()).build(PieceId(0), "Bookcase", catalog)
    };

    // A 14 mm deep housing in the bottom's top face needs a shelf 14 mm above it.
    let deeper = catalog_with_cam(14, 24);
    let mut params = bookcase();
    params.fixed_shelves = vec![Length::mm(30)];
    assert!(build_with(&params, &Catalog::builtin()).is_ok());
    assert_eq!(
        build_with(&params, &deeper),
        Err(TemplateError::HousingsCovered {
            covered: "the bottom".to_string(),
            by: "fixed shelf 0 at 30 mm".to_string(),
            face: Length::mm(18),
            needed: Length::mm(14),
        })
    );
    params.fixed_shelves = vec![Length::mm(32)];
    assert!(build_with(&params, &deeper).is_ok());

    // Housings set back 30 mm open on the sides between 40.5 and 55.5 mm when the
    // bottom is over the sides, so a shelf at 49.5 mm no longer fits.
    let farther = catalog_with_cam(12, 30);
    params.top_bottom = TopBottomStyle::OverSides;
    params.fixed_shelves = vec![Length::tenth_mm(495)];
    assert!(build_with(&params, &Catalog::builtin()).is_ok());
    assert_eq!(
        build_with(&params, &farther),
        Err(too_close(
            "the bottom",
            "fixed shelf 0 at 49.5 mm",
            Crowding::Faces,
            (Length::tenth_mm(495), Length::tenth_mm(555)),
            Length::tenth_mm(555)
        ))
    );
    params.fixed_shelves = vec![Length::tenth_mm(555)];
    assert!(build_with(&params, &farther).is_ok());
}

#[test]
fn confirmat_panels_hold_no_cams() {
    let mut params = bookcase();
    params.connector = Connector::Confirmat {
        screw: HardwareId::new("confirmat-7x50"),
    };
    params.adjustable_shelves.clear();
    params.fixed_shelves = vec![Length::mm(18), Length::mm(500), Length::mm(518)];
    assert!(build(&params).is_ok());
}

#[test]
fn rejects_a_carcass_too_narrow_for_adjustable_shelves() {
    let mut params = bookcase();
    params.width = Length::mm(137);
    assert_eq!(
        build(&params),
        Err(TemplateError::TooSmall {
            dimension: "width",
            min: Length::mm(138),
            actual: Length::mm(137)
        })
    );
}

#[test]
fn a_carcass_larger_than_the_maximum_is_refused_fast() {
    use joinwright_core::catalog::MAX_LENGTH;
    assert_eq!(MAX_LENGTH, Length::mm(10_000));
    for dimension in ["width", "height", "depth"] {
        for size in [10_001, 100_000_000, 10_000_000_000] {
            let mut params = bookcase();
            let field = match dimension {
                "width" => &mut params.width,
                "height" => &mut params.height,
                _ => &mut params.depth,
            };
            *field = Length::mm(size);
            let started = std::time::Instant::now();
            assert_eq!(
                build(&params),
                Err(TemplateError::TooLarge {
                    dimension,
                    max: MAX_LENGTH,
                    actual: Length::mm(size),
                })
            );
            assert!(started.elapsed().as_millis() < 100, "{dimension} {size}");
        }
    }
    let mut deepest = bookcase();
    deepest.depth = MAX_LENGTH;
    assert!(build(&deepest).is_ok());
}

#[test]
fn a_carcass_holds_a_limited_number_of_shelves() {
    use joinwright_core::template::MAX_SHELVES;
    assert_eq!(MAX_SHELVES, 50);
    let mut params = bookcase();
    params.fixed_shelves = vec![Length::mm(1000); MAX_SHELVES + 1];
    assert_eq!(
        build(&params),
        Err(TemplateError::TooManyShelves {
            kind: "fixed",
            max: MAX_SHELVES,
            count: MAX_SHELVES + 1,
        })
    );
    let mut params = bookcase();
    params.adjustable_shelves = vec![Length::mm(400); MAX_SHELVES + 1];
    let error = build(&params).unwrap_err();
    assert_eq!(
        error.to_string(),
        "a carcass can have at most 50 adjustable shelves, got 51"
    );
}
