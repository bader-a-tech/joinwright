use joinwright_core::catalog::Catalog;
use joinwright_core::connection::Joint;
use joinwright_core::geometry::{Aabb, Axis, Direction, Vec3};
use joinwright_core::hardware::HardwareId;
use joinwright_core::material::{EdgeBandId, MaterialId};
use joinwright_core::part::Role;
use joinwright_core::piece::{Piece, PieceId};
use joinwright_core::template::{
    BackStyle, CarcassParams, Connector, Template, TemplateError, TopBottomStyle,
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
fn template_serializes_with_a_template_tag() {
    let json = serde_json::to_value(Template::Carcass(bookcase())).unwrap();
    assert_eq!(json["template"], "carcass");
    assert_eq!(json["width"], "800");
    assert_eq!(json["back"]["style"], "grooved");
    let back: Template = serde_json::from_value(json).unwrap();
    assert_eq!(back, Template::Carcass(bookcase()));
}
