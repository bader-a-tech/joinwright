//! The `joinwright_freecad` Python module FreeCAD loads. All of it is Rust; FreeCAD's
//! two-line `InitGui.py` imports it and calls `install()`.

mod draw;

use joinwright_core::catalog::Catalog;
use joinwright_core::hardware::HardwareId;
use joinwright_core::material::{EdgeBandId, MaterialId};
use joinwright_core::piece::Piece;
use joinwright_core::template::{BackStyle, CarcassParams, Connector, Template, TopBottomStyle};
use joinwright_core::units::Length;
use joinwright_engine::{Command, Engine};
use joinwright_scene::build;
use pyo3::prelude::*;

/// Draws a known bookcase into a new document and reports what came out, as JSON:
/// `{"boards": n, "groups": n, "volumes": {"jw0_A": mm3, ...}, "millis": n}`.
/// `cargo xtask freecad-check` runs this inside headless FreeCAD.
#[pyfunction]
fn selftest(py: Python<'_>) -> PyResult<String> {
    let started = std::time::Instant::now();
    let pieces = sample_pieces().map_err(pyo3::exceptions::PyRuntimeError::new_err)?;
    let scene = build(&pieces);
    let app = py.import("FreeCAD")?;
    let doc = app.call_method1("newDocument", ("JoinwrightSelftest",))?;
    let drawn = draw::draw(py, &doc, &scene)?;
    let millis = started.elapsed().as_millis() as u64;
    let mut volumes = serde_json::Map::new();
    for group in &scene.groups {
        for solid in &group.solids {
            let object = doc.call_method1("getObject", (&solid.key,))?;
            let volume: f64 = object.getattr("Shape")?.getattr("Volume")?.extract()?;
            volumes.insert(solid.key.clone(), serde_json::json!(volume));
        }
    }
    let report = serde_json::json!({
        "boards": drawn.boards,
        "groups": drawn.groups,
        "volumes": volumes,
        "millis": millis,
    });
    app.call_method1("closeDocument", (doc.getattr("Name")?,))?;
    Ok(report.to_string())
}

/// The reference bookcase: 800 x 2000 x 300, grooved back, cam and dowel, one fixed and
/// two adjustable shelves.
fn sample_pieces() -> Result<Vec<Piece>, String> {
    let params = CarcassParams {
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
    };
    let mut engine = Engine::new(Catalog::builtin());
    engine
        .apply(Command::AddPiece {
            name: "Bookcase".to_string(),
            template: Template::Carcass(params),
        })
        .map_err(|e| e.to_string())?;
    Ok(engine.pieces().to_vec())
}

#[pymodule]
fn joinwright_freecad(module: &Bound<'_, PyModule>) -> PyResult<()> {
    module.add_function(wrap_pyfunction!(selftest, module)?)?;
    Ok(())
}
