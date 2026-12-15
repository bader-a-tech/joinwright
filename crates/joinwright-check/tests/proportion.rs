mod common;

use common::{bookcase, compiled};
use joinwright_check::{Code, Issue, Severity, validate};
use joinwright_core::catalog::Catalog;
use joinwright_core::hardware::HardwareId;
use joinwright_core::material::MaterialId;
use joinwright_core::template::{CarcassParams, Doors, Fronts, HandleAt, Section, Split};
use joinwright_core::units::Length;

fn mm(value: i64) -> Length {
    Length::mm(value)
}

fn issues(params: CarcassParams) -> Vec<Issue> {
    validate(&[compiled(params)], &Catalog::builtin()).issues
}

/// A bookcase `width` wide with one fixed shelf and no adjustable ones.
fn shelved(width: i64) -> CarcassParams {
    CarcassParams {
        width: mm(width),
        adjustable_shelves: vec![],
        ..bookcase()
    }
}

fn fronted(width: i64, sections: Vec<Section>) -> CarcassParams {
    CarcassParams {
        width: mm(width),
        height: mm(870),
        depth: mm(560),
        fixed_shelves: vec![],
        adjustable_shelves: vec![],
        fronts: Some(Fronts {
            material: None,
            edge_band: None,
            handle: None,
            handle_at: HandleAt::Top,
            split: Split::Graduated,
            hinge: None,
            sections,
        }),
        ..bookcase()
    }
}

#[test]
fn a_long_shelf_warns_that_it_sags() {
    // 764 long: about 3.0 mm against a limit of 3.8.
    assert_eq!(issues(shelved(800)), vec![]);

    // 964 long: about 7.7 mm against 4.8.
    let found = issues(shelved(1000));
    assert_eq!(found.len(), 1, "{found:?}");
    let issue = &found[0];
    assert_eq!(
        (issue.code, issue.severity),
        (Code::ShelfSag, Severity::Warning)
    );
    assert_eq!(issue.parts, vec!["F".to_string()]);
    for text in ["7.7", "4.8", "964", "1000 N/m²", "stiffer", "narrower"] {
        assert!(issue.message.contains(text), "{text}: {}", issue.message);
    }
    let report = validate(&[compiled(shelved(1000))], &Catalog::builtin());
    assert!(!report.has_errors());

    // Birch ply is stiff enough: about 3.3 mm.
    let ply = CarcassParams {
        material: MaterialId::new("birch-ply-18"),
        ..shelved(1000)
    };
    assert_eq!(issues(ply), vec![]);
}

#[test]
fn wide_fronts_warn() {
    let door = |doors| Section::Door {
        doors,
        height: None,
    };
    let found = issues(fronted(800, vec![door(Doors::Left)]));
    let codes: Vec<(Code, Severity, Vec<String>)> = found
        .iter()
        .map(|i| (i.code, i.severity, i.parts.clone()))
        .collect();
    assert_eq!(
        codes,
        vec![(Code::DoorTooWide, Severity::Warning, vec!["F".to_string()])]
    );
    for text in ["797", "600", "pair"] {
        assert!(
            found[0].message.contains(text),
            "{text}: {}",
            found[0].message
        );
    }
    assert_eq!(issues(fronted(800, vec![door(Doors::Pair)])), vec![]);

    let drawer = Section::Drawer {
        height: None,
        runner: Some(HardwareId::new("runner-ball-500")),
    };
    assert_eq!(issues(fronted(1003, vec![drawer.clone()])), vec![]);
    let found = issues(fronted(1004, vec![drawer]));
    assert_eq!(
        found
            .iter()
            .map(|i| (i.code, i.severity))
            .collect::<Vec<_>>(),
        vec![(Code::DrawerTooWide, Severity::Warning)]
    );
    assert_eq!(found[0].parts, vec!["F".to_string()]);
    for text in ["1001", "1000"] {
        assert!(
            found[0].message.contains(text),
            "{text}: {}",
            found[0].message
        );
    }
}
