use joinwright_core::catalog::Catalog;
use joinwright_core::connection::Joint;
use joinwright_core::geometry::{Aabb, Axis, Vec3};
use joinwright_core::hardware::HardwareId;
use joinwright_core::material::{EdgeBandId, MaterialId};
use joinwright_core::part::Role;
use joinwright_core::piece::{Piece, PieceId};
use joinwright_core::template::{
    BackStyle, Base, CarcassParams, Connector, Template, TemplateError, TopBottomStyle,
};
use joinwright_core::units::Length;

fn mm(value: i64) -> Length {
    Length::mm(value)
}

fn bx(min: (i64, i64, i64), max: (i64, i64, i64)) -> Aabb {
    Aabb::from_corners(Vec3::mm(min.0, min.1, min.2), Vec3::mm(max.0, max.1, max.2))
}

/// The box of the reference kitchen base unit, on a 150 mm plinth.
fn kitchen() -> CarcassParams {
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
        fronts: None,
    }
}

/// The box of the reference chest of drawers, on adjustable legs.
fn chest() -> CarcassParams {
    CarcassParams {
        width: mm(800),
        height: mm(900),
        depth: mm(450),
        back: BackStyle::Open,
        base: Some(Base::Legs {
            leg: HardwareId::new("leg-adjustable-100"),
        }),
        ..kitchen()
    }
}

fn build(params: &CarcassParams) -> Result<Piece, TemplateError> {
    Template::Carcass(params.clone()).build(PieceId(0), "Unit", &Catalog::builtin())
}

fn bounds(piece: &Piece, label: &str) -> Aabb {
    piece
        .part_by_label(label)
        .unwrap_or_else(|| panic!("no part {label}"))
        .bounds
}

fn joined_to(piece: &Piece, label: &str) -> Vec<(String, Joint)> {
    let part = piece.part_by_label(label).unwrap().id;
    piece
        .connections
        .iter()
        .filter(|c| c.guest == part)
        .map(|c| (piece.part(c.host).unwrap().label.clone(), c.joint.clone()))
        .collect()
}

#[test]
fn a_plinth_raises_the_bottom_and_stands_between_the_sides() {
    let piece = build(&kitchen()).unwrap();
    assert_eq!(bounds(&piece, "A"), bx((0, 0, 0), (18, 560, 870)));
    assert_eq!(bounds(&piece, "B"), bx((582, 0, 0), (600, 560, 870)));
    assert_eq!(bounds(&piece, "C"), bx((18, 0, 150), (582, 560, 168)));
    assert_eq!(bounds(&piece, "D"), bx((18, 0, 852), (582, 560, 870)));
    assert_eq!(bounds(&piece, "E"), bx((11, 547, 161), (589, 550, 859)));

    let plinth = piece.part_by_label("F").unwrap();
    assert_eq!(plinth.role, Role::Plinth);
    assert_eq!(plinth.material, MaterialId::new("melamine-white-18"));
    assert_eq!(plinth.thickness_axis, Axis::Y);
    assert_eq!(plinth.bounds, bx((18, 50, 0), (582, 68, 150)));
    assert_eq!(piece.parts.len(), 6);

    let cam = Joint::CamDowel {
        cam: HardwareId::new("cam-15"),
        dowel: HardwareId::new("dowel-8x30"),
    };
    assert_eq!(
        joined_to(&piece, "F"),
        vec![("A".to_string(), cam.clone()), ("B".to_string(), cam)]
    );
}

#[test]
fn the_plinth_comes_after_the_shelves() {
    let mut params = kitchen();
    params.fixed_shelves = vec![mm(500)];
    params.adjustable_shelves = vec![mm(300)];
    let piece = build(&params).unwrap();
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
            Role::Plinth
        ]
    );
}

#[test]
fn shelves_and_pin_rows_are_measured_from_the_floor() {
    let mut params = kitchen();
    params.fixed_shelves = vec![mm(450)];
    let piece = build(&params).unwrap();
    assert_eq!(bounds(&piece, "F"), bx((18, 0, 450), (582, 546, 468)));

    // The lowest a fixed shelf may sit is on the bottom's top face. Right on it, it
    // would cover the bottom's cam housings, as it would without a base.
    params.fixed_shelves = vec![mm(168)];
    assert!(matches!(
        build(&params).unwrap_err(),
        TemplateError::HousingsCovered { face, .. } if face == mm(168)
    ));
    params.fixed_shelves = vec![mm(167)];
    assert_eq!(
        build(&params).unwrap_err(),
        TemplateError::ShelfOutsideOpening {
            index: 0,
            height: mm(167),
            low: mm(168),
            high: mm(834),
        }
    );

    // The first pin row is 32 above the bottom's top face, and a shelf rests on top
    // of its 5 mm pins.
    let mut params = kitchen();
    params.adjustable_shelves = vec![mm(168)];
    let piece = build(&params).unwrap();
    assert_eq!(bounds(&piece, "F").min.z, Length::tenth_mm(2025));
}

#[test]
fn a_plinth_can_stand_further_back() {
    let mut params = kitchen();
    params.base = Some(Base::Plinth {
        height: mm(150),
        setback: Some(mm(70)),
    });
    let piece = build(&params).unwrap();
    assert_eq!(bounds(&piece, "F"), bx((18, 70, 0), (582, 88, 150)));

    params.base = Some(Base::Plinth {
        height: mm(150),
        setback: Some(mm(543)),
    });
    assert_eq!(
        build(&params).unwrap_err(),
        TemplateError::TooLarge {
            dimension: "plinth setback",
            max: mm(542),
            actual: mm(543),
        }
    );
}

#[test]
fn a_plinth_needs_sides_to_the_floor_and_a_sensible_height() {
    let mut params = kitchen();
    params.top_bottom = TopBottomStyle::OverSides;
    let error = build(&params).unwrap_err();
    assert_eq!(error, TemplateError::PlinthNeedsSidesToFloor);
    assert!(error.to_string().contains("between_sides"), "{error}");

    let mut params = kitchen();
    params.base = Some(Base::Plinth {
        height: mm(59),
        setback: None,
    });
    let error = build(&params).unwrap_err();
    assert_eq!(
        error,
        TemplateError::PlinthTooLow {
            height: mm(59),
            min: mm(74),
        }
    );
    assert!(
        error.to_string().contains("59") && error.to_string().contains("74"),
        "{error}"
    );

    params.base = Some(Base::Plinth {
        height: mm(735),
        setback: None,
    });
    let error = build(&params).unwrap_err();
    assert_eq!(
        error,
        TemplateError::PlinthTooTall {
            height: mm(735),
            max: mm(734),
            inside: mm(99),
        }
    );
    assert!(error.to_string().contains("734"), "{error}");
    params.base = Some(Base::Plinth {
        height: mm(734),
        setback: None,
    });
    assert!(build(&params).is_ok());
}

#[test]
fn legs_lift_the_whole_carcass() {
    let piece = build(&chest()).unwrap();
    let mut flat = chest();
    flat.base = None;
    flat.height = mm(800);
    let flat = build(&flat).unwrap();
    assert_eq!(piece.parts.len(), flat.parts.len());
    for (lifted, part) in piece.parts.iter().zip(&flat.parts) {
        let up = Vec3::mm(0, 0, 100);
        assert_eq!(
            lifted.bounds,
            Aabb::from_corners(part.bounds.min + up, part.bounds.max + up),
            "part {}",
            part.label
        );
    }
    assert_eq!(bounds(&piece, "A"), bx((0, 0, 100), (18, 450, 900)));
    assert_eq!(bounds(&piece, "C"), bx((18, 0, 100), (782, 450, 118)));

    let bottom = piece.part_by_label("C").unwrap().id;
    let legs: Vec<_> = piece
        .connections
        .iter()
        .filter(|c| matches!(c.joint, Joint::Leg { .. }))
        .collect();
    assert_eq!(legs.len(), 4);
    for leg in &legs {
        assert_eq!((leg.host, leg.guest), (bottom, bottom));
        assert_eq!(
            leg.joint,
            Joint::Leg {
                leg: HardwareId::new("leg-adjustable-100")
            }
        );
    }
}

#[test]
fn a_wide_carcass_gets_six_legs() {
    let mut params = chest();
    params.width = mm(1001);
    let piece = build(&params).unwrap();
    let legs = piece
        .connections
        .iter()
        .filter(|c| matches!(c.joint, Joint::Leg { .. }))
        .count();
    assert_eq!(legs, 6);
    params.width = mm(1000);
    let piece = build(&params).unwrap();
    let legs = piece
        .connections
        .iter()
        .filter(|c| matches!(c.joint, Joint::Leg { .. }))
        .count();
    assert_eq!(legs, 4);
}

#[test]
fn legs_must_be_legs_and_leave_room_for_the_box() {
    let mut params = chest();
    params.base = Some(Base::Legs {
        leg: HardwareId::new("cam-15"),
    });
    assert_eq!(
        build(&params).unwrap_err(),
        TemplateError::WrongHardwareKind {
            id: "cam-15".to_string(),
            expected: "leg",
        }
    );

    let mut params = chest();
    params.height = mm(235);
    assert_eq!(
        build(&params).unwrap_err(),
        TemplateError::TooSmall {
            dimension: "height",
            min: mm(236),
            actual: mm(235),
        }
    );
    params.height = mm(236);
    assert!(build(&params).is_ok());
}

#[test]
fn a_base_is_read_from_json() {
    let plinth: Base =
        serde_json::from_value(serde_json::json!({ "type": "plinth", "height": "150" })).unwrap();
    assert_eq!(
        plinth,
        Base::Plinth {
            height: mm(150),
            setback: None
        }
    );
    let legs: Base =
        serde_json::from_value(serde_json::json!({ "type": "legs", "leg": "leg-adjustable-100" }))
            .unwrap();
    assert_eq!(
        legs,
        Base::Legs {
            leg: HardwareId::new("leg-adjustable-100")
        }
    );
    assert!(
        serde_json::from_value::<Base>(
            serde_json::json!({ "type": "plinth", "height": "150", "colour": "red" })
        )
        .is_err()
    );
}
