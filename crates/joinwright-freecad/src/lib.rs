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
use joinwright_scene::watch::{DesignWatcher, Poll, design_path_from_env};
use joinwright_scene::{Scene, build};
use pyo3::prelude::*;
use pyo3::sync::PyOnceLock;
use std::sync::{Mutex, MutexGuard};

/// How often FreeCAD looks at the design file, in milliseconds.
const POLL_MS: u32 = 300;
/// The FreeCAD document the design is drawn in.
const DOCUMENT: &str = "Joinwright";

static WATCHER: Mutex<Option<DesignWatcher>> = Mutex::new(None);
/// Keeps the timer alive for the life of FreeCAD.
static TIMER: PyOnceLock<Py<PyAny>> = PyOnceLock::new();

/// The watcher, even if an earlier tick panicked while holding it.
fn watcher() -> MutexGuard<'static, Option<DesignWatcher>> {
    WATCHER
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

/// Called once by `InitGui.py` when FreeCAD's GUI starts. Starts watching the design
/// file and says where it is in the Report view. A second call does nothing.
#[pyfunction]
#[pyo3(pass_module)]
fn install(module: &Bound<'_, PyModule>) -> PyResult<()> {
    let py = module.py();
    if TIMER.get(py).is_some() {
        return Ok(());
    }
    let path = match design_path_from_env() {
        Ok(path) => path,
        Err(reason) => return warning(py, &format!("Joinwright: {reason}\n")),
    };
    *watcher() = Some(DesignWatcher::new(path.clone(), Catalog::builtin()));
    let qtcore = py.import("PySide.QtCore")?;
    let timer = qtcore.getattr("QTimer")?.call0()?;
    timer.call_method1("setInterval", (POLL_MS,))?;
    timer
        .getattr("timeout")?
        .call_method1("connect", (module.getattr("tick")?,))?;
    timer.call_method0("start")?;
    let _ = TIMER.set(py, timer.unbind());
    message(
        py,
        &format!("Joinwright: showing the design in {}\n", path.display()),
    )
}

/// Runs on FreeCAD's main thread from the timer. Redraws when the design changed.
/// Errors go to the Report view; nothing here may raise into Qt.
#[pyfunction]
fn tick(py: Python<'_>) {
    let polled = match watcher().as_mut() {
        Some(watcher) => watcher.poll(),
        None => return,
    };
    let result = match polled {
        Poll::Unchanged => Ok(()),
        Poll::Missing => message(
            py,
            "Joinwright: no design yet; ask your AI to add some furniture\n",
        ),
        Poll::Invalid(reason) => warning(
            py,
            &format!("Joinwright: can't show the design, keeping the last one: {reason}\n"),
        ),
        Poll::Changed(scene) => show(py, &scene),
    };
    if let Err(error) = result {
        let _ = warning(py, &format!("Joinwright: drawing failed: {error}\n"));
    }
}

/// Draws the scene into the Joinwright document, making it if the user closed it.
fn show(py: Python<'_>, scene: &Scene) -> PyResult<()> {
    let app = py.import("FreeCAD")?;
    let existing = app.call_method0("listDocuments")?.get_item(DOCUMENT).ok();
    let (doc, fresh) = match existing {
        Some(doc) => (doc, false),
        None => (app.call_method1("newDocument", (DOCUMENT,))?, true),
    };
    let drawn = draw::draw(py, &doc, scene)?;
    let gui_up = app.getattr("GuiUp")?.is_truthy()?;
    if fresh && gui_up && drawn.boards > 0 {
        let gui = py.import("FreeCADGui")?;
        gui.call_method1("SendMsgToActiveView", ("ViewAxo",))?;
        gui.call_method1("SendMsgToActiveView", ("ViewFit",))?;
    }
    message(
        py,
        &format!(
            "Joinwright: drew {} in {}\n",
            count(drawn.boards, "board", "boards"),
            count(drawn.groups, "piece", "pieces")
        ),
    )
}

fn count(n: usize, one: &str, many: &str) -> String {
    format!("{n} {}", if n == 1 { one } else { many })
}

/// Saves the Joinwright document's view as an image, 1600 by 1000 on white, and
/// returns the path. Only works with FreeCAD's GUI up.
#[pyfunction]
fn snapshot(py: Python<'_>, path: String) -> PyResult<String> {
    let gui = py.import("FreeCADGui")?;
    let doc = gui.call_method1("getDocument", (DOCUMENT,))?;
    let view = doc.call_method0("activeView")?;
    view.call_method1("saveImage", (path.as_str(), 1600, 1000, "White"))?;
    Ok(path)
}

fn message(py: Python<'_>, text: &str) -> PyResult<()> {
    py.import("FreeCAD")?
        .getattr("Console")?
        .call_method1("PrintMessage", (text,))?;
    Ok(())
}

fn warning(py: Python<'_>, text: &str) -> PyResult<()> {
    py.import("FreeCAD")?
        .getattr("Console")?
        .call_method1("PrintWarning", (text,))?;
    Ok(())
}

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
    module.add_function(wrap_pyfunction!(install, module)?)?;
    module.add_function(wrap_pyfunction!(tick, module)?)?;
    module.add_function(wrap_pyfunction!(snapshot, module)?)?;
    module.add_function(wrap_pyfunction!(selftest, module)?)?;
    Ok(())
}
