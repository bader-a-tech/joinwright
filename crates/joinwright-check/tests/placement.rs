mod common;

use common::{bookcase, codes, compiled};
use joinwright_check::{Code, validate};
use joinwright_core::catalog::Catalog;
use joinwright_core::material::MaterialId;
use joinwright_core::template::TopBottomStyle;
use joinwright_core::units::Length;

#[test]
fn a_side_taller_than_its_sheet_is_reported() {
    let mut params = bookcase();
    params.material = MaterialId::new("birch-ply-18");
    params.height = Length::mm(2600);
    let report = validate(&[compiled(params)], &Catalog::builtin());
    let sheet: Vec<_> = report
        .issues
        .iter()
        .filter(|i| i.code == Code::PanelExceedsSheet)
        .collect();
    assert_eq!(sheet.len(), 2, "{report:?}");
    assert_eq!(sheet[0].parts, vec!["A".to_string()]);
}

#[test]
fn a_part_joined_to_nothing_is_reported() {
    let mut piece = compiled(bookcase());
    let shelf = piece.part_by_label("H").unwrap().id;
    piece.connections.retain(|c| c.guest != shelf);
    let kept: Vec<_> = piece.connections.iter().map(|c| c.id).collect();
    for part in &mut piece.parts {
        part.features.retain(|f| kept.contains(&f.connection()));
    }
    let report = validate(&[piece], &Catalog::builtin());
    assert_eq!(codes(&report), vec![Code::Unconnected]);
    assert_eq!(report.issues[0].parts, vec!["H".to_string()]);
}

#[test]
fn overlapping_shelves_collide() {
    let mut params = bookcase();
    params.fixed_shelves = vec![Length::mm(1000), Length::mm(1005)];
    let report = validate(&[compiled(params)], &Catalog::builtin());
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
    params.adjustable_shelves = vec![Length::mm(60)];
    // The bottom hosts the sides, so each side has a cam housing at z 42, 15 mm wide
    // and drilled 12 mm in. A shelf asked for at 60 snaps to the lowest row, 52.5, so
    // its pin holes sit at z 50, 5 mm wide. They overlap from z 47.5 to 49.5.
    let report = validate(&[compiled(params)], &Catalog::builtin());
    assert_eq!(codes(&report), vec![Code::HolesCollide]);
    let parts: Vec<_> = report.issues.iter().map(|i| i.parts.clone()).collect();
    assert_eq!(parts, vec![vec!["A".to_string()], vec!["B".to_string()]]);
}
