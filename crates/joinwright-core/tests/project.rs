use joinwright_core::catalog::Catalog;
use joinwright_core::hardware::HardwareId;
use joinwright_core::material::MaterialId;
use joinwright_core::piece::{PieceId, Placement};
use joinwright_core::project::{PieceSpec, Project, ProjectError, SCHEMA_VERSION};
use joinwright_core::template::{BackStyle, CarcassParams, Connector, Template, TopBottomStyle};
use joinwright_core::units::Length;

fn project_with_one_bookcase() -> Project {
    let catalog = Catalog::builtin();
    let mut project = Project::new(&catalog);
    project.pieces.push(PieceSpec {
        id: PieceId(0),
        name: "Bookcase".to_string(),
        placement: None,
        template: Template::Carcass(CarcassParams {
            width: Length::mm(800),
            height: Length::mm(2000),
            depth: Length::mm(300),
            material: MaterialId::new("melamine-white-18"),
            top_bottom: TopBottomStyle::BetweenSides,
            back: BackStyle::Grooved {
                material: MaterialId::new("hdf-3"),
            },
            connector: Connector::Confirmat {
                screw: HardwareId::new("confirmat-7x50"),
            },
            front_edge_band: None,
            fixed_shelves: vec![Length::mm(1000)],
            adjustable_shelves: vec![],
            shelf_pin: HardwareId::new("shelf-pin-5"),
            base: None,
            fronts: None,
        }),
    });
    project
}

#[test]
fn round_trips_through_json() {
    let project = project_with_one_bookcase();
    let json = project.to_json();
    assert_eq!(Project::from_json(&json).unwrap(), project);
}

#[test]
fn json_keeps_the_template_inline_with_the_piece() {
    let json: serde_json::Value =
        serde_json::from_str(&project_with_one_bookcase().to_json()).unwrap();
    assert_eq!(json["schema_version"], SCHEMA_VERSION);
    assert_eq!(json["catalog_version"], "2026.12.0");
    assert_eq!(json["pieces"][0]["name"], "Bookcase");
    assert_eq!(json["pieces"][0]["template"], "carcass");
    assert_eq!(json["pieces"][0]["height"], "2000");
}

#[test]
fn resolves_pieces_from_their_templates() {
    let pieces = project_with_one_bookcase()
        .resolve(&Catalog::builtin())
        .unwrap();
    assert_eq!(pieces.len(), 1);
    assert_eq!(pieces[0].name, "Bookcase");
    assert_eq!(pieces[0].parts.len(), 6);
}

#[test]
fn refuses_a_newer_schema() {
    let mut project = project_with_one_bookcase();
    project.schema_version = SCHEMA_VERSION + 1;
    let json = project.to_json();
    assert!(matches!(
        Project::from_json(&json),
        Err(ProjectError::SchemaTooNew { found, supported }) if found == SCHEMA_VERSION + 1 && supported == SCHEMA_VERSION
    ));
}

#[test]
fn refuses_a_different_catalog_version() {
    let mut project = project_with_one_bookcase();
    project.catalog_version = "2025.01.0".to_string();
    assert!(matches!(
        project.resolve(&Catalog::builtin()),
        Err(ProjectError::CatalogMismatch { .. })
    ));
}

#[test]
fn reports_which_piece_failed_to_build() {
    let mut project = project_with_one_bookcase();
    let Template::Carcass(params) = &mut project.pieces[0].template;
    params.width = Length::mm(50);
    match project.resolve(&Catalog::builtin()) {
        Err(ProjectError::Template { id, piece, .. }) => {
            assert_eq!(id, PieceId(0));
            assert_eq!(piece, "Bookcase");
        }
        other => panic!("expected a template error, got {other:?}"),
    }
}

#[test]
fn rejects_unknown_keys_at_every_level() {
    let mut json: serde_json::Value =
        serde_json::from_str(&project_with_one_bookcase().to_json()).unwrap();
    json["extra"] = serde_json::json!(1);
    assert!(matches!(
        Project::from_json(&json.to_string()),
        Err(ProjectError::Json(_))
    ));

    let mut json: serde_json::Value =
        serde_json::from_str(&project_with_one_bookcase().to_json()).unwrap();
    json["pieces"][0]["colour"] = serde_json::json!("white");
    assert!(matches!(
        Project::from_json(&json.to_string()),
        Err(ProjectError::Json(_))
    ));

    let mut json: serde_json::Value =
        serde_json::from_str(&project_with_one_bookcase().to_json()).unwrap();
    let piece = json["pieces"][0].as_object_mut().unwrap();
    let shelves = piece.remove("fixed_shelves").unwrap();
    piece.insert("fixed_shelvs".to_string(), shelves);
    assert!(matches!(
        Project::from_json(&json.to_string()),
        Err(ProjectError::Json(_))
    ));
}

#[test]
fn a_newer_schema_is_reported_before_unknown_content() {
    let json = r#"{"schema_version":2,"catalog_version":"2026.11.0","pieces":[{"id":0,"name":"A","template":"drawer_unit"}],"new_key":true}"#;
    assert!(matches!(
        Project::from_json(json),
        Err(ProjectError::SchemaTooNew {
            found: 2,
            supported: 1
        })
    ));
}

#[test]
fn rejects_duplicate_piece_ids() {
    let mut project = project_with_one_bookcase();
    let copy = project.pieces[0].clone();
    project.pieces.push(copy);
    assert!(matches!(
        Project::from_json(&project.to_json()),
        Err(ProjectError::DuplicatePieceId(PieceId(0)))
    ));
    assert!(matches!(
        project.resolve(&Catalog::builtin()),
        Err(ProjectError::DuplicatePieceId(PieceId(0)))
    ));
}

#[test]
fn an_empty_project_round_trips() {
    let project = Project::new(&Catalog::builtin());
    assert_eq!(Project::from_json(&project.to_json()).unwrap(), project);
}

#[test]
fn rejects_schema_version_zero() {
    let json = r#"{"schema_version":0,"catalog_version":"2026.11.0","pieces":[]}"#;
    assert!(matches!(
        Project::from_json(json),
        Err(ProjectError::InvalidSchema { found: 0 })
    ));
}

#[test]
fn resolves_a_project_made_with_a_compatible_catalog() {
    let mut project = project_with_one_bookcase();
    project.catalog_version = "2026.11.0".to_string();
    let pieces = project.resolve(&Catalog::builtin()).unwrap();
    assert_eq!(pieces[0].parts.len(), 6);
}

#[test]
fn a_piece_without_a_placement_is_written_without_one() {
    let json: serde_json::Value =
        serde_json::from_str(&project_with_one_bookcase().to_json()).unwrap();
    assert!(json["pieces"][0].get("placement").is_none(), "{json}");
}

#[test]
fn a_placement_is_kept_beside_the_template_and_given_to_the_built_piece() {
    let mut project = project_with_one_bookcase();
    let placement = Placement {
        x: Length::mm(2400),
        y: Length::mm(-300),
        z: Length::mm(1450),
        rotation: 2,
    };
    project.pieces[0].placement = Some(placement);
    let json: serde_json::Value = serde_json::from_str(&project.to_json()).unwrap();
    assert_eq!(
        json["pieces"][0]["placement"],
        serde_json::json!({ "x": "2400", "y": "-300", "z": "1450", "rotation": 2 })
    );
    assert_eq!(json["pieces"][0]["template"], "carcass");
    let back = Project::from_json(&project.to_json()).unwrap();
    assert_eq!(back, project);
    let pieces = back.resolve(&Catalog::builtin()).unwrap();
    assert_eq!(pieces[0].placement, Some(placement));
}
