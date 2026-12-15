//! The `joinwright_freecad` Python module FreeCAD loads. All of it is Rust; FreeCAD's
//! two-line `InitGui.py` imports it and calls `install()`, which starts the MCP server
//! that lets AI agents work in FreeCAD. Headless FreeCAD calls `serve()` instead.

mod cad;
mod draw;
mod server;

use joinwright_core::catalog::Catalog;
use joinwright_core::hardware::HardwareId;
use joinwright_core::material::{EdgeBandId, MaterialId};
use joinwright_core::piece::Piece;
use joinwright_core::template::{BackStyle, CarcassParams, Connector, Template, TopBottomStyle};
use joinwright_core::units::Length;
use joinwright_engine::{Command, Engine};
use joinwright_scene::{Cut, Scene, build};
use pyo3::prelude::*;
#[cfg(feature = "check-hooks")]
use std::sync::atomic::Ordering;

/// Makes the next furniture redraw fail after `boards` boards, once. Only for `cargo
/// xtask freecad-check`, which uses it to prove a failed redraw changes nothing.
#[cfg(feature = "check-hooks")]
#[pyfunction]
fn _fail_next_draw(boards: usize) {
    draw::FAIL_AFTER_BOARDS.store(boards.max(1), Ordering::Release);
}

pub(crate) fn message(py: Python<'_>, text: &str) -> PyResult<()> {
    py.import("FreeCAD")?
        .getattr("Console")?
        .call_method1("PrintMessage", (text,))?;
    Ok(())
}

pub(crate) fn warning(py: Python<'_>, text: &str) -> PyResult<()> {
    py.import("FreeCAD")?
        .getattr("Console")?
        .call_method1("PrintWarning", (text,))?;
    Ok(())
}

/// Draws a known bookcase into a new document and reports what came out, as JSON:
/// `{"boards": n, "groups": n, "millis": n, "volumes": {"jw0_A": {"drawn": mm3,
/// "expected": mm3, "left_in_cuts": mm3}, ...}}`. `cargo xtask freecad-check` runs this inside headless
/// FreeCAD. The document is closed whether or not drawing worked.
#[pyfunction]
fn selftest(py: Python<'_>) -> PyResult<String> {
    let started = std::time::Instant::now();
    let pieces = sample_pieces().map_err(pyo3::exceptions::PyRuntimeError::new_err)?;
    let scene = build(&pieces);
    let app = py.import("FreeCAD")?;
    let doc = app.call_method1(
        "newDocument",
        ("JoinwrightSelftest", "JoinwrightSelftest", true, true),
    )?;
    let report = selftest_in(py, &doc, &scene, started);
    let closed = app.call_method1("closeDocument", (doc.getattr("Name")?,));
    let report = report?;
    closed?;
    Ok(report)
}

fn selftest_in(
    py: Python<'_>,
    doc: &Bound<'_, PyAny>,
    scene: &Scene,
    started: std::time::Instant,
) -> PyResult<String> {
    let root = doc.call_method1("addObject", ("App::DocumentObjectGroup", "Joinwright"))?;
    let drawn = draw::draw(py, doc, &root, scene)?;
    let millis = started.elapsed().as_millis() as u64;
    let mut volumes = serde_json::Map::new();
    for group in &scene.groups {
        for solid in &group.solids {
            let object = doc.call_method1("getObject", (&solid.key,))?;
            let shape = object.getattr("Shape")?;
            let volume: f64 = shape.getattr("Volume")?.extract()?;
            volumes.insert(
                solid.key.clone(),
                serde_json::json!({
                    "drawn": volume,
                    "expected": solid.expected_volume(),
                    "left_in_cuts": left_in_cuts(py, &shape, &solid.cuts)?,
                }),
            );
        }
    }
    let report = serde_json::json!({
        "boards": drawn.boards,
        "groups": drawn.groups,
        "volumes": volumes,
        "millis": millis,
    });
    Ok(report.to_string())
}

/// The most material, in cubic millimeters, the drawn board still has inside any one of
/// its cuts. Zero means every hole and groove really was cut.
fn left_in_cuts(py: Python<'_>, shape: &Bound<'_, PyAny>, cuts: &[Cut]) -> PyResult<f64> {
    let app = py.import("FreeCAD")?;
    let part = py.import("Part")?;
    let mut most = 0.0_f64;
    for cut in cuts {
        let tool = draw::make_cut(&app, &part, cut)?;
        let left: f64 = shape
            .call_method1("common", (tool,))?
            .getattr("Volume")?
            .extract()?;
        most = most.max(left);
    }
    Ok(most)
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
        base: None,
        fronts: None,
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
    module.add_function(wrap_pyfunction!(server::install, module)?)?;
    module.add_function(wrap_pyfunction!(server::serve, module)?)?;
    #[cfg(feature = "check-hooks")]
    module.add_function(wrap_pyfunction!(_fail_next_draw, module)?)?;
    module.add_function(wrap_pyfunction!(selftest, module)?)?;
    Ok(())
}
