use joinwright_core::catalog::Catalog;
use joinwright_core::connection::Joint;
use joinwright_core::geometry::{Aabb, Axis, Direction, Vec3};
use joinwright_core::hardware::HardwareId;
use joinwright_core::material::{EdgeBandId, MaterialId};
use joinwright_core::part::Role;
use joinwright_core::piece::{Piece, PieceId};
use joinwright_core::template::fronts::{FrontSlot, layout};
use joinwright_core::template::{
    BackStyle, Base, CarcassParams, Connector, Doors, Fronts, HandleAt, Section, Split, Template,
    TemplateError, TopBottomStyle,
};
use joinwright_core::units::Length;

fn mm(value: i64) -> Length {
    Length::mm(value)
}

fn tenth(value: i64) -> Length {
    Length::tenth_mm(value)
}

fn slot(low: i64, high: i64) -> FrontSlot {
    FrontSlot {
        low: tenth(low),
        high: tenth(high),
    }
}

fn door(doors: Doors, height: Option<Length>) -> Section {
    Section::Door { doors, height }
}

fn drawer(height: Option<Length>) -> Section {
    Section::Drawer {
        height,
        runner: None,
    }
}

fn rules() -> joinwright_core::catalog::Rules {
    Catalog::builtin().rules
}

fn fronts(sections: Vec<Section>) -> Fronts {
    Fronts {
        material: None,
        edge_band: None,
        handle: None,
        handle_at: HandleAt::Top,
        split: Split::Graduated,
        hinge: None,
        sections,
    }
}

/// The box of the reference kitchen base unit, on a 150 mm plinth, with `sections`.
fn kitchen(sections: Vec<Section>) -> CarcassParams {
    CarcassParams {
        width: mm(600),
        height: mm(870),
        depth: mm(560),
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
        fixed_shelves: vec![],
        adjustable_shelves: vec![],
        shelf_pin: HardwareId::new("shelf-pin-5"),
        base: Some(Base::Plinth {
            height: mm(150),
            setback: None,
        }),
        fronts: Some(fronts(sections)),
    }
}

fn build(params: &CarcassParams) -> Result<Piece, TemplateError> {
    Template::Carcass(params.clone()).build(PieceId(0), "Unit", &Catalog::builtin())
}

fn bx(min: Vec3, max: Vec3) -> Aabb {
    Aabb::from_corners(min, max)
}

fn at(x: i64, y: i64, z: i64) -> Vec3 {
    Vec3::new(tenth(x), tenth(y), tenth(z))
}

fn hinges_of(piece: &Piece, door: &str) -> Vec<(String, Joint)> {
    let door = piece.part_by_label(door).unwrap().id;
    piece
        .connections
        .iter()
        .filter(|c| c.guest == door)
        .map(|c| (piece.part(c.host).unwrap().label.clone(), c.joint.clone()))
        .collect()
}

fn hinge_110() -> Joint {
    Joint::Hinge {
        hinge: HardwareId::new("hinge-110"),
    }
}

#[test]
fn the_kitchen_fronts_share_the_zone_above_the_plinth() {
    let sections = [door(Doors::Left, None), drawer(Some(mm(140)))];
    let slots = layout(mm(150), mm(870), &sections, Split::Graduated, &rules()).unwrap();
    assert_eq!(slots, vec![slot(1515, 7255), slot(7285, 8685)]);
}

#[test]
fn drawers_without_heights_are_graduated_toward_the_floor() {
    let sections = [drawer(None), drawer(None), drawer(None), drawer(None)];
    let slots = layout(mm(100), mm(900), &sections, Split::Graduated, &rules()).unwrap();
    assert_eq!(
        slots,
        vec![
            slot(1015, 3555),
            slot(3585, 5695),
            slot(5725, 7485),
            slot(7515, 8985)
        ]
    );
    let even = layout(mm(100), mm(900), &sections, Split::Even, &rules()).unwrap();
    assert_eq!(
        even,
        vec![
            slot(1015, 2985),
            slot(3015, 4985),
            slot(5015, 6985),
            slot(7015, 8985)
        ]
    );
}

#[test]
fn fronts_with_heights_may_leave_the_top_of_the_zone_open() {
    let sections = [door(Doors::Left, Some(mm(574)))];
    let slots = layout(mm(150), mm(870), &sections, Split::Graduated, &rules()).unwrap();
    assert_eq!(slots, vec![slot(1515, 7255)]);
}

#[test]
fn fronts_that_do_not_fit_are_refused_with_the_space_left() {
    let sections = [drawer(Some(mm(400))), drawer(Some(mm(315)))];
    let error = layout(mm(150), mm(870), &sections, Split::Graduated, &rules()).unwrap_err();
    assert_eq!(
        error,
        TemplateError::FrontsDoNotFit {
            sized: mm(715),
            space: mm(714),
        }
    );
    assert!(
        error.to_string().contains("715") && error.to_string().contains("714"),
        "{error}"
    );

    // The heights fit, but leave too little for the front without one.
    let sections = [drawer(Some(mm(400))), drawer(Some(mm(215))), drawer(None)];
    let error = layout(mm(150), mm(870), &sections, Split::Graduated, &rules()).unwrap_err();
    assert_eq!(
        error,
        TemplateError::FrontTooSmall {
            index: 2,
            height: tenth(960),
            min: mm(100),
        }
    );

    let sections = [door(Doors::Left, None), drawer(Some(mm(99)))];
    let error = layout(mm(150), mm(870), &sections, Split::Graduated, &rules()).unwrap_err();
    assert_eq!(
        error,
        TemplateError::FrontTooSmall {
            index: 1,
            height: mm(99),
            min: mm(100),
        }
    );
    assert!(error.to_string().contains("99"), "{error}");

    let error = layout(mm(150), mm(870), &[], Split::Graduated, &rules()).unwrap_err();
    assert_eq!(error, TemplateError::NoFrontSections);
}

#[test]
fn a_door_covers_the_carcass_front_and_hangs_on_the_left_side() {
    let piece = build(&kitchen(vec![door(Doors::Left, None)])).unwrap();
    assert_eq!(piece.parts.len(), 7);
    let part = piece.part_by_label("G").unwrap();
    assert_eq!(part.role, Role::Door);
    assert_eq!(part.material, MaterialId::new("melamine-white-18"));
    assert_eq!(part.thickness_axis, Axis::Y);
    assert_eq!(part.grain_axis, Some(Axis::Z));
    assert_eq!(part.bounds, bx(at(15, -180, 1515), at(5985, 0, 8685)));
    let band = EdgeBandId::new("pvc-2");
    assert_eq!(
        part.edge_banding.iter().collect::<Vec<_>>(),
        vec![
            (&Direction::PosX, &band),
            (&Direction::NegX, &band),
            (&Direction::PosZ, &band),
            (&Direction::NegZ, &band)
        ]
    );
    assert_eq!(hinges_of(&piece, "G"), vec![("A".to_string(), hinge_110())]);

    let mut params = kitchen(vec![door(Doors::Right, None)]);
    let piece = build(&params).unwrap();
    assert_eq!(hinges_of(&piece, "G"), vec![("B".to_string(), hinge_110())]);

    // Fronts take their own material and band when given.
    params.fronts.as_mut().unwrap().edge_band = Some(EdgeBandId::new("pvc-0.4"));
    let piece = build(&params).unwrap();
    let part = piece.part_by_label("G").unwrap();
    assert!(
        part.edge_banding
            .values()
            .all(|b| *b == EdgeBandId::new("pvc-0.4"))
    );
}

#[test]
fn a_pair_of_doors_hangs_one_on_each_side() {
    let mut params = kitchen(vec![door(Doors::Pair, None)]);
    params.width = mm(800);
    let piece = build(&params).unwrap();
    assert_eq!(
        piece.part_by_label("G").unwrap().bounds,
        bx(at(15, -180, 1515), at(3985, 0, 8685))
    );
    assert_eq!(
        piece.part_by_label("H").unwrap().bounds,
        bx(at(4015, -180, 1515), at(7985, 0, 8685))
    );
    assert_eq!(hinges_of(&piece, "G"), vec![("A".to_string(), hinge_110())]);
    assert_eq!(hinges_of(&piece, "H"), vec![("B".to_string(), hinge_110())]);
}

#[test]
fn fronts_are_labelled_after_the_carcass_bottom_up() {
    let mut params = kitchen(vec![
        door(Doors::Left, Some(mm(400))),
        door(Doors::Right, None),
    ]);
    params.fixed_shelves = vec![mm(450)];
    let piece = build(&params).unwrap();
    let roles: Vec<(String, Role)> = piece
        .parts
        .iter()
        .map(|p| (p.label.clone(), p.role))
        .collect();
    assert_eq!(
        roles[5..],
        [
            ("F".to_string(), Role::FixedShelf),
            ("G".to_string(), Role::Plinth),
            ("H".to_string(), Role::Door),
            ("I".to_string(), Role::Door)
        ]
    );
    let lower = piece.part_by_label("H").unwrap().bounds;
    let upper = piece.part_by_label("I").unwrap().bounds;
    assert_eq!((lower.min.z, lower.max.z), (tenth(1515), tenth(5515)));
    assert_eq!((upper.min.z, upper.max.z), (tenth(5545), tenth(8685)));
}

#[test]
fn a_carcass_without_a_base_carries_fronts_over_its_whole_height() {
    let mut params = kitchen(vec![door(Doors::Left, None)]);
    params.base = None;
    params.top_bottom = TopBottomStyle::OverSides;
    let piece = build(&params).unwrap();
    assert_eq!(
        piece.part_by_label("F").unwrap().bounds,
        bx(at(15, -180, 15), at(5985, 0, 8685))
    );
}

#[test]
fn the_hinge_table_sets_the_number_of_hinges() {
    let rules = rules();
    for (height, count) in [
        (mm(900), Some(2)),
        (Length::from_um(900_001), Some(3)),
        (mm(1600), Some(3)),
        (mm(2000), Some(4)),
        (mm(2600), Some(5)),
        (Length::from_um(2_600_001), None),
    ] {
        assert_eq!(rules.hinge_count(height), count, "{height}");
    }

    // A door taller than the table is refused.
    let mut params = kitchen(vec![door(Doors::Left, None)]);
    params.base = None;
    params.height = Length::from_um(2_603_001);
    let error = build(&params).unwrap_err();
    assert_eq!(
        error,
        TemplateError::DoorTooTall {
            index: 0,
            height: Length::from_um(2_600_001),
            max: mm(2600),
        }
    );
    assert!(error.to_string().contains("2600"), "{error}");
    params.height = mm(2603);
    assert!(build(&params).is_ok());
}

#[test]
fn a_door_needs_room_for_its_hinges_and_a_thick_enough_board() {
    // Two hinges 100 from the ends and two pitches apart need a door 264 tall.
    let mut params = kitchen(vec![
        door(Doors::Left, None),
        door(Doors::Left, Some(Length::from_um(263_999))),
    ]);
    let error = build(&params).unwrap_err();
    assert_eq!(
        error,
        TemplateError::DoorTooShortForHinges {
            index: 1,
            height: Length::from_um(263_999),
            min: mm(264),
        }
    );
    assert!(error.to_string().contains("264"), "{error}");
    params.fronts.as_mut().unwrap().sections[1] = door(Doors::Left, Some(mm(264)));
    assert!(build(&params).is_ok());

    let mut params = kitchen(vec![door(Doors::Left, None)]);
    params.fronts.as_mut().unwrap().material = Some(MaterialId::new("melamine-white-16"));
    let error = build(&params).unwrap_err();
    assert_eq!(
        error,
        TemplateError::DoorTooThin {
            hinge: "hinge-110".to_string(),
            thickness: mm(16),
            min: mm(17),
        }
    );
    assert!(error.to_string().contains("17"), "{error}");

    let mut params = kitchen(vec![door(Doors::Left, None)]);
    params.fronts.as_mut().unwrap().hinge = Some(HardwareId::new("cam-15"));
    assert_eq!(
        build(&params).unwrap_err(),
        TemplateError::WrongHardwareKind {
            id: "cam-15".to_string(),
            expected: "hinge",
        }
    );
}

#[test]
fn fronts_are_read_from_json() {
    let fronts: Fronts = serde_json::from_value(serde_json::json!({
        "sections": [
            { "type": "door", "doors": { "hinged": "pair" } },
            { "type": "drawer", "height": "140" }
        ]
    }))
    .unwrap();
    assert_eq!(fronts.split, Split::Graduated);
    assert_eq!(fronts.handle_at, HandleAt::Top);
    assert_eq!(
        fronts.sections,
        vec![door(Doors::Pair, None), drawer(Some(mm(140)))]
    );
    for extra in [
        serde_json::json!({ "sections": [], "colour": "red" }),
        serde_json::json!({ "sections": [{ "type": "door", "doors": { "hinged": "up" } }] }),
        serde_json::json!({ "sections": [{ "type": "door", "doors": { "hinged": "left" }, "width": "300" }] }),
    ] {
        assert!(serde_json::from_value::<Fronts>(extra).is_err());
    }
}
fn handle_joints(piece: &Piece) -> Vec<(String, Joint)> {
    piece
        .connections
        .iter()
        .filter(|c| matches!(c.joint, Joint::Handle { .. }))
        .map(|c| {
            assert_eq!(c.host, c.guest);
            (piece.part(c.host).unwrap().label.clone(), c.joint.clone())
        })
        .collect()
}

#[test]
fn every_front_gets_the_handle() {
    let bar = |at| Joint::Handle {
        handle: HardwareId::new("handle-bar-128"),
        at,
    };
    let mut params = kitchen(vec![
        door(Doors::Pair, None),
        Section::Drawer {
            height: Some(mm(140)),
            runner: None,
        },
    ]);
    assert!(handle_joints(&build(&params).unwrap()).is_empty());

    params.fronts.as_mut().unwrap().handle = Some(HardwareId::new("handle-bar-128"));
    assert_eq!(
        handle_joints(&build(&params).unwrap()),
        vec![
            ("G".to_string(), bar(HandleAt::Top)),
            ("H".to_string(), bar(HandleAt::Top)),
            ("I".to_string(), bar(HandleAt::Top)),
        ]
    );
    params.fronts.as_mut().unwrap().handle_at = HandleAt::Bottom;
    assert_eq!(
        handle_joints(&build(&params).unwrap())[0],
        ("G".to_string(), bar(HandleAt::Bottom))
    );

    params.fronts.as_mut().unwrap().handle = Some(HardwareId::new("hinge-110"));
    assert_eq!(
        build(&params).unwrap_err(),
        TemplateError::WrongHardwareKind {
            id: "hinge-110".to_string(),
            expected: "handle",
        }
    );
}

#[test]
fn a_front_must_be_longer_than_its_handle_and_both_margins() {
    // A 225 wide carcass has a 222 wide drawer front, but a 160 bar needs
    // 160 + 2 x 50 = 260 along it.
    let mut params = kitchen(vec![Section::Drawer {
        height: None,
        runner: None,
    }]);
    params.width = mm(225);
    params.fronts.as_mut().unwrap().handle = Some(HardwareId::new("handle-bar-160"));
    let error = build(&params).unwrap_err();
    assert_eq!(
        error,
        TemplateError::FrontTooSmallForHandle {
            index: 0,
            handle: "handle-bar-160".to_string(),
            length: mm(222),
            min: mm(260),
        }
    );
    assert!(error.to_string().contains("260"), "{error}");
    params.width = mm(263);
    assert!(build(&params).is_ok());
}
