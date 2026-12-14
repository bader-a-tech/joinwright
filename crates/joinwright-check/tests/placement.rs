mod common;

use common::{bookcase, codes, compiled, compiled_with_part_at};
use joinwright_check::{Code, Report, validate};
use joinwright_core::catalog::Catalog;
use joinwright_core::feature::{Feature, HoleKind};
use joinwright_core::material::MaterialId;
use joinwright_core::part::PartId;
use joinwright_core::piece::Piece;
use joinwright_core::template::{BackStyle, TopBottomStyle};
use joinwright_core::units::Length;
use joinwright_output::cutlist::cut_list_row;

/// The labels of the parts in each issue with `code`, in report order.
fn parts_of(report: &Report, code: Code) -> Vec<Vec<String>> {
    report
        .issues
        .iter()
        .filter(|i| i.code == code)
        .map(|i| i.parts.clone())
        .collect()
}

fn labels(labels: &[&str]) -> Vec<Vec<String>> {
    labels.iter().map(|l| vec![l.to_string()]).collect()
}

/// The built-in catalog with `material`'s sheet length and width set.
fn with_sheet(material: &str, length: Length, width: Length) -> Catalog {
    let mut catalog = Catalog::builtin();
    let entry = catalog
        .materials
        .iter_mut()
        .find(|m| m.id == MaterialId::new(material))
        .expect("a built-in material");
    entry.sheet_length = length;
    entry.sheet_width = width;
    catalog.validate().expect("a valid catalog");
    catalog
}

/// Keeps only the connections `keep` accepts, and the holes and grooves they cut.
fn keep_connections(piece: &mut Piece, keep: impl Fn(PartId, PartId) -> bool) {
    piece.connections.retain(|c| keep(c.host, c.guest));
    let kept: Vec<_> = piece.connections.iter().map(|c| c.id).collect();
    for part in &mut piece.parts {
        part.features.retain(|f| kept.contains(&f.connection()));
    }
}

/// A bookcase with no back, so no panel sits in a groove in the sides.
fn open_bookcase() -> Piece {
    let mut params = bookcase();
    params.back = BackStyle::Open;
    let piece = compiled(params);
    assert_eq!(
        validate(std::slice::from_ref(&piece), &Catalog::builtin()).issues,
        vec![]
    );
    piece
}

fn id(piece: &Piece, label: &str) -> PartId {
    piece.part_by_label(label).unwrap().id
}

#[test]
fn a_side_taller_than_its_sheet_is_reported() {
    let mut params = bookcase();
    params.material = MaterialId::new("birch-ply-18");
    params.height = Length::mm(2600);
    let report = validate(&[compiled(params)], &Catalog::builtin());
    assert_eq!(codes(&report), vec![Code::PanelExceedsSheet], "{report:?}");
    assert_eq!(
        parts_of(&report, Code::PanelExceedsSheet),
        labels(&["A", "B"])
    );
}

#[test]
fn a_part_exactly_the_sheet_size_fits() {
    let piece = compiled(bookcase());
    let side = piece.part_by_label("A").unwrap();
    let row = cut_list_row(&piece, side, &Catalog::builtin()).unwrap();

    let exact = with_sheet("melamine-white-18", row.length, row.width);
    assert_eq!(
        validate(std::slice::from_ref(&piece), &exact).issues,
        vec![]
    );

    let short = with_sheet("melamine-white-18", row.length - Length::mm(1), row.width);
    let report = validate(&[piece], &short);
    assert_eq!(codes(&report), vec![Code::PanelExceedsSheet]);
    assert_eq!(
        parts_of(&report, Code::PanelExceedsSheet),
        labels(&["A", "B"])
    );
}

#[test]
fn a_grained_part_may_not_turn_on_its_sheet() {
    // Grain runs along the 1220 mm side of this sheet. A 2000 mm side with its grain
    // along its height fits only when turned, which would put the grain across it.
    let mut params = bookcase();
    params.material = MaterialId::new("birch-ply-18");
    let piece = compiled(params);
    let catalog = with_sheet("birch-ply-18", Length::mm(1220), Length::mm(2440));
    let report = validate(std::slice::from_ref(&piece), &catalog);
    assert_eq!(codes(&report), vec![Code::PanelExceedsSheet], "{report:?}");
    assert_eq!(
        parts_of(&report, Code::PanelExceedsSheet),
        labels(&["A", "B"])
    );
    // The same sheet the usual way round takes it.
    assert_eq!(validate(&[piece], &Catalog::builtin()).issues, vec![]);
}

#[test]
fn a_plain_part_may_turn_on_its_sheet() {
    // A 2500 mm side is longer than this sheet's 2070 mm length but fits across its
    // 2800 mm width. Melamine has no grain, so it may turn.
    let mut params = bookcase();
    params.height = Length::mm(2500);
    let catalog = with_sheet("melamine-white-18", Length::mm(2070), Length::mm(2800));
    let report = validate(&[compiled(params)], &catalog);
    assert_eq!(report.issues, vec![]);
}

#[test]
fn a_part_missing_from_the_cut_list_hides_no_other_problem() {
    let mut params = bookcase();
    params.material = MaterialId::new("birch-ply-18");
    params.height = Length::mm(2600);
    let mut piece = compiled(params);
    let shelf = piece.parts.iter_mut().find(|p| p.label == "F").unwrap();
    shelf.grain_axis = None;
    let report = validate(&[piece], &Catalog::builtin());
    assert_eq!(
        codes(&report),
        vec![Code::CutList, Code::PanelExceedsSheet],
        "{report:?}"
    );
    assert_eq!(parts_of(&report, Code::CutList), labels(&["F"]));
    assert_eq!(
        parts_of(&report, Code::PanelExceedsSheet),
        labels(&["A", "B"])
    );
}

#[test]
fn a_part_joined_to_nothing_is_reported() {
    let mut piece = compiled(bookcase());
    let shelf = id(&piece, "H");
    keep_connections(&mut piece, |_, guest| guest != shelf);
    let report = validate(&[piece], &Catalog::builtin());
    assert_eq!(codes(&report), vec![Code::Unconnected]);
    assert_eq!(report.issues[0].parts, vec!["H".to_string()]);
    assert_eq!(
        report.issues[0].message,
        "part H is not joined to the rest of the piece"
    );
}

#[test]
fn a_detached_first_part_is_the_one_reported() {
    let mut piece = open_bookcase();
    let side = id(&piece, "A");
    keep_connections(&mut piece, |host, guest| host != side && guest != side);
    let report = validate(&[piece], &Catalog::builtin());
    assert_eq!(codes(&report), vec![Code::Unconnected], "{report:?}");
    assert_eq!(report.issues.len(), 1);
    assert_eq!(report.issues[0].parts, vec!["A".to_string()]);
}

#[test]
fn a_detached_pair_joined_to_each_other_is_reported() {
    // The right side and the top stay joined to each other, and to nothing else.
    let mut piece = open_bookcase();
    let (side, top) = (id(&piece, "B"), id(&piece, "D"));
    let pair = |host, guest| (host == side && guest == top) || (host == top && guest == side);
    assert!(piece.connections.iter().any(|c| pair(c.host, c.guest)));
    keep_connections(&mut piece, |host, guest| {
        let touches = [side, top].contains(&host) || [side, top].contains(&guest);
        !touches || pair(host, guest)
    });
    let report = validate(&[piece], &Catalog::builtin());
    assert_eq!(codes(&report), vec![Code::Unconnected], "{report:?}");
    assert_eq!(report.issues.len(), 1);
    assert_eq!(
        report.issues[0].parts,
        vec!["B".to_string(), "D".to_string()]
    );
    assert_eq!(
        report.issues[0].message,
        "parts B, D are not joined to the rest of the piece"
    );
}

#[test]
fn overlapping_shelves_collide() {
    // The template refuses overlapping shelves, so shelf G is moved down onto F after.
    let mut params = bookcase();
    params.fixed_shelves = vec![Length::mm(1000), Length::mm(1100)];
    let piece = compiled_with_part_at(params, "G", Length::mm(1005));
    let report = validate(&[piece], &Catalog::builtin());
    // The two shelves' dowel holes in each side overlap too, a real second fault.
    assert_eq!(codes(&report), vec![Code::Collision, Code::HolesCollide]);
    let collision = report
        .issues
        .iter()
        .find(|i| i.code == Code::Collision)
        .expect("a collision");
    assert_eq!(collision.parts, vec!["F".to_string(), "G".to_string()]);
}

#[test]
fn a_shelf_pin_row_through_a_cam_housing_is_reported() {
    let mut params = bookcase();
    params.top_bottom = TopBottomStyle::OverSides;
    params.fixed_shelves.clear();
    params.adjustable_shelves = vec![Length::mm(100)];
    // The bottom hosts the sides, so each side has a cam housing at z 42, 15 mm wide
    // and drilled 12 mm in. The template refuses a shelf on the lowest row, 52.5, so
    // the shelf is built on the next row and moved down after. Its pin holes then sit
    // at z 50, 5 mm wide, and overlap the housing from z 47.5 to 49.5.
    let piece = compiled_with_part_at(params, "F", Length::tenth_mm(525));
    let report = validate(&[piece], &Catalog::builtin());
    assert_eq!(codes(&report), vec![Code::HolesCollide]);
    let parts: Vec<_> = report.issues.iter().map(|i| i.parts.clone()).collect();
    assert_eq!(parts, vec![vec!["A".to_string()], vec!["B".to_string()]]);
    assert_eq!(
        report.issues[0].message,
        "in part A, the CamHousing hole of connection 0 entering at (18, 37, 42) runs into \
         the ShelfPin hole of connection 8 entering at (18, 37, 50)"
    );
}

#[test]
fn a_shelf_pin_in_the_back_groove_is_reported() {
    // The back groove in side A runs from y 286 to 290. A 5 mm pin hole moved to
    // y 288 cuts into it.
    let mut piece = compiled(bookcase());
    let side = piece.parts.iter_mut().find(|p| p.label == "A").unwrap();
    let pin = side
        .features
        .iter_mut()
        .find_map(|f| match f {
            Feature::Hole(hole) if hole.kind == HoleKind::ShelfPin => Some(hole),
            _ => None,
        })
        .expect("a shelf pin hole");
    pin.entry.y = Length::mm(288);
    let report = validate(&[piece], &Catalog::builtin());
    assert_eq!(codes(&report), vec![Code::HolesCollide], "{report:?}");
    assert_eq!(parts_of(&report, Code::HolesCollide), labels(&["A"]));
    assert!(
        report.issues[0]
            .message
            .contains("runs into the groove of connection"),
        "{}",
        report.issues[0].message
    );
}
