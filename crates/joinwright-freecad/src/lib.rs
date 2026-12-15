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
use joinwright_core::template::{
    BackStyle, Base, CarcassParams, Connector, Doors, Fronts, HandleAt, Section, Split, Template,
    TopBottomStyle,
};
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
/// "expected": mm3, "left_in_cuts": mm3}, ...}, "furniture": {"boards": {"jw0_A": mm3, ...},
/// "fittings": {"jw0_G_handle": mm3, ...}}}`, where `furniture` is what the reference
/// kitchen unit and chest should draw as when the check adds them through the tools.
/// `cargo xtask freecad-check` runs this inside headless FreeCAD. The document is closed
/// whether or not drawing worked.
#[pyfunction]
fn selftest(py: Python<'_>) -> PyResult<String> {
    let started = std::time::Instant::now();
    let pieces = sample_pieces().map_err(pyo3::exceptions::PyRuntimeError::new_err)?;
    let scene = build(&pieces, &Catalog::builtin());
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
        "furniture": furniture_report().map_err(pyo3::exceptions::PyRuntimeError::new_err)?,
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
        base: None,
        fronts: None,
    }
}

fn sample_pieces() -> Result<Vec<Piece>, String> {
    let mut engine = Engine::new(Catalog::builtin());
    engine
        .apply(Command::AddPiece {
            name: "Bookcase".to_string(),
            template: Template::Carcass(bookcase()),
            placement: None,
        })
        .map_err(|e| e.to_string())?;
    Ok(engine.pieces().to_vec())
}

/// The reference kitchen base unit (piece 0) and chest of drawers (piece 1), each
/// with handles, as `cargo xtask freecad-check` adds them through `add_carcass`.
fn sample_furniture() -> Result<Engine, String> {
    let fronts = |sections| {
        Some(Fronts {
            material: None,
            edge_band: None,
            handle: Some(HardwareId::new("handle-bar-128")),
            handle_at: HandleAt::Top,
            split: Split::Graduated,
            hinge: None,
            sections,
        })
    };
    let drawer = |height: Option<i64>| Section::Drawer {
        height: height.map(Length::mm),
        runner: None,
    };
    let kitchen = CarcassParams {
        width: Length::mm(600),
        height: Length::mm(870),
        depth: Length::mm(560),
        fixed_shelves: vec![],
        adjustable_shelves: vec![],
        base: Some(Base::Plinth {
            height: Length::mm(150),
            setback: None,
        }),
        fronts: fronts(vec![
            Section::Door {
                doors: Doors::Left,
                height: None,
            },
            drawer(Some(140)),
        ]),
        ..bookcase()
    };
    let chest = CarcassParams {
        width: Length::mm(800),
        height: Length::mm(900),
        depth: Length::mm(450),
        back: BackStyle::Open,
        fixed_shelves: vec![],
        adjustable_shelves: vec![],
        base: Some(Base::Legs {
            leg: HardwareId::new("leg-adjustable-100"),
        }),
        fronts: fronts(vec![drawer(None), drawer(None), drawer(None), drawer(None)]),
        ..bookcase()
    };
    let mut engine = Engine::new(Catalog::builtin());
    for (name, params) in [("Base unit", kitchen), ("Chest", chest)] {
        engine
            .apply(Command::AddPiece {
                name: name.to_string(),
                template: Template::Carcass(params),
                placement: None,
            })
            .map_err(|e| e.to_string())?;
    }
    Ok(engine)
}

/// What the furniture check should find once it has added the sample furniture: each
/// board and fitting by name, with the volume its shape adds up to.
fn furniture_report() -> Result<serde_json::Value, String> {
    let engine = sample_furniture()?;
    let scene = build(engine.pieces(), engine.catalog());
    let mut boards = serde_json::Map::new();
    let mut fittings = serde_json::Map::new();
    for group in &scene.groups {
        for solid in &group.solids {
            boards.insert(solid.key.clone(), solid.expected_volume().into());
        }
        for fitting in &group.fittings {
            fittings.insert(fitting.key.clone(), fitting.volume().into());
        }
    }
    Ok(serde_json::json!({ "boards": boards, "fittings": fittings }))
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
