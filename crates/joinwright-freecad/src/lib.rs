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
use joinwright_scene::{Cut, Scene, build};
use pyo3::prelude::*;
use pyo3::sync::PyOnceLock;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, MutexGuard};

/// How often FreeCAD looks at the design file, in milliseconds.
const POLL_MS: u32 = 300;
/// The name and label of the FreeCAD document the design is drawn in. FreeCAD adds a
/// number to the name when a document by that name is already open.
const DOCUMENT: &str = "Joinwright";

static WATCHER: Mutex<Option<DesignWatcher>> = Mutex::new(None);
/// Keeps the timer alive for the life of FreeCAD.
static TIMER: PyOnceLock<Py<PyAny>> = PyOnceLock::new();
/// The internal name of the document I draw in, once I have made or found one.
static DOCUMENT_NAME: Mutex<Option<String>> = Mutex::new(None);
/// Set while a tick runs. Drawing can spin Qt's event loop, which could fire the timer
/// again inside the first tick; that second tick must do nothing.
static TICKING: AtomicBool = AtomicBool::new(false);

/// Locks a mutex even if an earlier tick panicked while holding it.
fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex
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
    *lock(&WATCHER) = Some(DesignWatcher::new(path.clone(), Catalog::builtin()));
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

/// Clears `TICKING` when a tick ends, however it ends.
struct Ticking;

impl Drop for Ticking {
    fn drop(&mut self) {
        TICKING.store(false, Ordering::Release);
    }
}

/// Runs on FreeCAD's main thread from the timer. Redraws when the design changed.
/// Errors go to the Report view; nothing here may raise into Qt.
#[pyfunction]
fn tick(py: Python<'_>) {
    if TICKING.swap(true, Ordering::Acquire) {
        return;
    }
    let _ticking = Ticking;
    let polled = match lock(&WATCHER).as_mut() {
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

/// The document to draw in, and whether it is new. I reuse the one I made before, or an
/// open one named Joinwright, but only while it has never been saved to a file: a saved
/// document is the user's, and I don't draw over it. Otherwise I make a temporary
/// document, which FreeCAD doesn't ask to save when it is closed.
fn document(py: Python<'_>) -> PyResult<(Bound<'_, PyAny>, bool)> {
    let app = py.import("FreeCAD")?;
    let open = app.call_method0("listDocuments")?;
    let mut remembered = lock(&DOCUMENT_NAME);
    let candidates = remembered.iter().cloned().chain([DOCUMENT.to_string()]);
    for name in candidates.collect::<Vec<_>>() {
        let Ok(doc) = open.get_item(&name) else {
            continue;
        };
        let file: String = doc.getattr("FileName")?.extract()?;
        if file.is_empty() {
            *remembered = Some(name);
            return Ok((doc, false));
        }
    }
    // FreeCAD 26.3 doesn't make a temporary document's name unique, so I find a free
    // one myself: Joinwright, Joinwright1, Joinwright2 and on. The label stays Joinwright.
    let name = (0..)
        .map(|n| match n {
            0 => DOCUMENT.to_string(),
            n => format!("{DOCUMENT}{n}"),
        })
        .find(|name| open.get_item(name).is_err())
        .unwrap_or_else(|| DOCUMENT.to_string());
    let doc = app.call_method1("newDocument", (name, DOCUMENT, false, true))?;
    *remembered = Some(doc.getattr("Name")?.extract()?);
    Ok((doc, true))
}

/// Draws the scene into the Joinwright document, making one if needed.
fn show(py: Python<'_>, scene: &Scene) -> PyResult<()> {
    let (doc, fresh) = document(py)?;
    let drawn = draw::draw(py, &doc, scene)?;
    let gui_up = py.import("FreeCAD")?.getattr("GuiUp")?.is_truthy()?;
    if fresh && gui_up && drawn.boards > 0 {
        let gui = py.import("FreeCADGui")?;
        gui.call_method1("SendMsgToActiveView", ("ViewAxo",))?;
        gui.call_method1("SendMsgToActiveView", ("ViewFit",))?;
    }
    let mut text = format!(
        "Joinwright: drew {} in {}",
        count(drawn.boards, "board", "boards"),
        count(drawn.groups, "piece", "pieces")
    );
    if drawn.kept > 0 {
        text += &format!(", kept {} unchanged", count(drawn.kept, "piece", "pieces"));
    }
    message(py, &(text + "\n"))
}

fn count(n: usize, one: &str, many: &str) -> String {
    format!("{n} {}", if n == 1 { one } else { many })
}

/// Saves the Joinwright document's view as an image, 1600 by 1000 on white, and
/// returns the path. Only works with FreeCAD's GUI up.
#[pyfunction]
fn snapshot(py: Python<'_>, path: String) -> PyResult<String> {
    let name = lock(&DOCUMENT_NAME)
        .clone()
        .unwrap_or_else(|| DOCUMENT.to_string());
    let gui = py.import("FreeCADGui")?;
    let doc = gui.call_method1("getDocument", (name,))?;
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
    let drawn = draw::draw(py, doc, scene)?;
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
    module.add_function(wrap_pyfunction!(install, module)?)?;
    module.add_function(wrap_pyfunction!(tick, module)?)?;
    module.add_function(wrap_pyfunction!(snapshot, module)?)?;
    module.add_function(wrap_pyfunction!(selftest, module)?)?;
    Ok(())
}
