mod common;

use common::{bookcase, codes, compiled};
use joinwright_check::{Code, validate};
use joinwright_core::catalog::Catalog;
use joinwright_core::material::MaterialId;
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
