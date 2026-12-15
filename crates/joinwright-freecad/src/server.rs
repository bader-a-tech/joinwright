//! The MCP server inside FreeCAD. The server itself runs on its own thread with its own
//! tokio runtime and never touches FreeCAD; every tool call becomes a job, and FreeCAD's
//! main thread runs the jobs: from a Qt timer in FreeCAD's window (`install()`), or from
//! a loop in headless FreeCAD (`serve()`).
//!
//! Exactly one thing ever runs the jobs. Whichever of `install()` and `serve()` starts
//! first claims that for the life of FreeCAD, and the queue lives only on the thread
//! that claimed it, so nothing else can reach it.

use crate::cad::FreeCad;
use joinwright_cad::{JobQueue, jobs};
use joinwright_core::catalog::Catalog;
use joinwright_mcp::{JoinwrightServer, Settings};
use pyo3::exceptions::PyRuntimeError;
use pyo3::prelude::*;
use pyo3::sync::PyOnceLock;
use pyo3::types::PyCFunction;
use std::cell::RefCell;
use std::io::Write;
use std::net::Ipv4Addr;
use std::sync::{Mutex, PoisonError};
use std::time::Duration;

/// The port agents connect to unless `JOINWRIGHT_PORT` says another.
pub const DEFAULT_PORT: u16 = 47652;
/// How often FreeCAD's window runs waiting jobs.
const TIMER_MS: u32 = 30;
/// How long the window spends on jobs each time, so it stays responsive. A job that
/// takes longer still runs to the end.
const WINDOW_BUDGET: Duration = Duration::from_millis(20);
/// How long headless FreeCAD waits for a job before checking for Ctrl+C.
const HEADLESS_WAIT: Duration = Duration::from_millis(100);
/// How long headless FreeCAD runs jobs before checking for Ctrl+C.
const HEADLESS_BUDGET: Duration = Duration::from_secs(1);

/// What runs the jobs.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Drainer {
    /// The Qt timer `install()` started in FreeCAD's window.
    Timer,
    /// The loop in `serve()`.
    Loop,
}

/// What claimed the jobs, if anything has yet.
static DRAINER: Mutex<Option<Drainer>> = Mutex::new(None);

/// The queue and FreeCAD, on the main thread of FreeCAD's window, for the timer.
struct Main {
    queue: JobQueue,
    cad: FreeCad,
}

thread_local! {
    static MAIN: RefCell<Option<Main>> = const { RefCell::new(None) };
}

/// Keeps the timer alive for the life of FreeCAD.
static TIMER: PyOnceLock<Py<PyAny>> = PyOnceLock::new();

/// Claims the jobs for `wanted`. `Ok(true)` if the window's timer already has them,
/// so `install()` has nothing more to do.
fn claim(wanted: Drainer) -> Result<bool, String> {
    let mut drainer = DRAINER.lock().unwrap_or_else(PoisonError::into_inner);
    match (*drainer, wanted) {
        (None, _) => {
            *drainer = Some(wanted);
            Ok(false)
        }
        (Some(Drainer::Timer), Drainer::Timer) => Ok(true),
        (Some(Drainer::Timer), Drainer::Loop) => Err(
            "Joinwright already serves agents from FreeCAD's window, whose timer runs their requests; serve() is only for FreeCADCmd".to_string(),
        ),
        (Some(Drainer::Loop), _) => Err(
            "Joinwright already serves agents from serve(), which runs their requests; nothing else may run them".to_string(),
        ),
    }
}

fn release() {
    *DRAINER.lock().unwrap_or_else(PoisonError::into_inner) = None;
}

/// The port from `JOINWRIGHT_PORT`, or the default.
fn port() -> Result<u16, String> {
    match std::env::var("JOINWRIGHT_PORT") {
        Ok(text) => text.trim().parse().map_err(|_| {
            format!("JOINWRIGHT_PORT is {text:?}, which is not a port number from 0 to 65535")
        }),
        Err(_) => Ok(DEFAULT_PORT),
    }
}

/// Starts the MCP server on its own thread, listening on the loopback address, and
/// returns the port it listens on and the queue its jobs arrive in.
fn start(settings: Settings) -> Result<(u16, JobQueue), String> {
    let wanted = port()?;
    let listener = std::net::TcpListener::bind((Ipv4Addr::LOCALHOST, wanted)).map_err(|error| {
        format!(
            "couldn't listen on 127.0.0.1:{wanted} ({error}); another FreeCAD with Joinwright, or another program, may be using it. Set JOINWRIGHT_PORT to another port and start FreeCAD again"
        )
    })?;
    let port = listener
        .local_addr()
        .map_err(|error| format!("couldn't read the listening address: {error}"))?
        .port();
    listener
        .set_nonblocking(true)
        .map_err(|error| format!("couldn't set up the listener: {error}"))?;
    let (handle, queue) = jobs::queue();
    let server = JoinwrightServer::with_settings(Catalog::builtin(), handle, settings);
    std::thread::Builder::new()
        .name("joinwright-mcp".to_string())
        .spawn(move || {
            let served = tokio::runtime::Builder::new_multi_thread()
                .worker_threads(2)
                .enable_all()
                .build()
                .map_err(|error| format!("couldn't start the server's runtime: {error}"))
                .and_then(|runtime| {
                    runtime.block_on(async move {
                        let listener = tokio::net::TcpListener::from_std(listener)
                            .map_err(|error| format!("couldn't listen: {error}"))?;
                        joinwright_mcp::http::serve(
                            server,
                            listener,
                            tokio_util::sync::CancellationToken::new(),
                        )
                        .await
                    })
                });
            // The server owned the only handles, so the queue now reports it gone.
            if let Err(error) = served {
                eprintln!("Joinwright: the MCP server stopped: {error}");
            }
        })
        .map_err(|error| format!("couldn't start the server's thread: {error}"))?;
    Ok((port, queue))
}

fn gui_up(py: Python<'_>) -> PyResult<bool> {
    py.import("FreeCAD")?.getattr("GuiUp")?.is_truthy()
}

fn connect_text(port: u16) -> String {
    format!("Joinwright: agents can connect at http://127.0.0.1:{port}/mcp\n")
}

/// Runs waiting jobs from the window's timer. Nothing here may unwind into Qt: jobs
/// catch their own panics, and this catches anything else. A timer firing while a job
/// runs (a job can let Qt run its events) finds the queue busy and does nothing.
fn run_waiting_jobs() {
    let _ = std::panic::catch_unwind(|| {
        MAIN.with(|main| {
            let Ok(mut main) = main.try_borrow_mut() else {
                return;
            };
            if let Some(Main { queue, cad }) = main.as_mut() {
                queue.drain(cad, WINDOW_BUDGET);
            }
        });
    });
    Python::attach(report_panics);
}

/// Panics seen since they were last reported, waiting to go to the Report view. A job's
/// panic becomes an error for the agent, but what it said is worth keeping for the user
/// too, and a panic hook is no place to call into FreeCAD.
static PANICS: Mutex<Vec<String>> = Mutex::new(Vec::new());

/// Keeps every panic's message and place for the Report view, then does what the hook
/// before it did.
fn keep_panics() {
    static ONCE: std::sync::Once = std::sync::Once::new();
    ONCE.call_once(|| {
        let before = std::panic::take_hook();
        std::panic::set_hook(Box::new(move |info| {
            let payload = info.payload();
            let what = payload
                .downcast_ref::<&str>()
                .map(|s| s.to_string())
                .or_else(|| payload.downcast_ref::<String>().cloned())
                .unwrap_or_else(|| "a panic".to_string());
            let place = info
                .location()
                .map(|at| format!(" at {}:{}", at.file(), at.line()))
                .unwrap_or_default();
            PANICS
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .push(format!("{what}{place}"));
            before(info);
        }));
    });
}

/// Writes the panics kept since last time to the Report view.
fn report_panics(py: Python<'_>) {
    let panics = std::mem::take(&mut *PANICS.lock().unwrap_or_else(PoisonError::into_inner));
    for panic in panics {
        let _ = crate::warning(
            py,
            &format!("Joinwright failed inside while running an agent's request: {panic}\n"),
        );
    }
}

/// Called once by `InitGui.py` when FreeCAD's window starts: starts the timer that runs
/// agents' requests and then the MCP server, and says where agents connect in the
/// Report view. It never raises into FreeCAD's start: problems go to the Report view as
/// warnings, and leave nothing listening. A second call does nothing. Only a call from
/// headless FreeCAD, which has no window, is refused, as a mistake in the call.
#[pyfunction]
pub fn install(py: Python<'_>) -> PyResult<()> {
    if !gui_up(py)? {
        return Err(PyRuntimeError::new_err(
            "install() is for FreeCAD's window; in FreeCADCmd call joinwright_freecad.serve()",
        ));
    }
    if let Err(why) = install_in_window(py) {
        let _ = crate::warning(py, &format!("Joinwright: {why}\n"));
    }
    Ok(())
}

fn install_in_window(py: Python<'_>) -> Result<(), String> {
    if claim(Drainer::Timer)? {
        return Ok(());
    }
    let installed = timer_then_server(py);
    if installed.is_err() {
        release();
    }
    installed
}

/// The timer first, already running, and then the server. The timer does nothing until
/// there are jobs, so if the server can't start, the timer is stopped and nothing is
/// left; and the server never listens for requests nothing would run.
fn timer_then_server(py: Python<'_>) -> Result<(), String> {
    keep_panics();
    let timer = start_timer(py).map_err(|error| {
        format!(
            "couldn't start the timer that runs agents' requests ({error}), so agents can't connect"
        )
    })?;
    let settings = Settings::from_env();
    let (port, queue) = match start(settings) {
        Ok(started) => started,
        Err(why) => {
            let _ = timer.call_method0("stop");
            return Err(why);
        }
    };
    MAIN.with(|main| {
        *main.borrow_mut() = Some(Main {
            queue,
            cad: FreeCad::new(settings.allow_python),
        });
    });
    let _ = TIMER.set(py, timer.unbind());
    crate::message(py, &connect_text(port)).map_err(|error| error.to_string())
}

fn start_timer(py: Python<'_>) -> PyResult<Bound<'_, PyAny>> {
    let tick = PyCFunction::new_closure(py, Some(c"joinwright_run_jobs"), None, |_, _| {
        run_waiting_jobs();
    })?;
    let timer = py.import("PySide.QtCore")?.getattr("QTimer")?.call0()?;
    timer.call_method1("setInterval", (TIMER_MS,))?;
    timer.getattr("timeout")?.call_method1("connect", (tick,))?;
    timer.call_method0("start")?;
    Ok(timer)
}

/// Serves agents from headless FreeCAD (`FreeCADCmd`): starts the MCP server, says
/// where agents connect on standard output, and runs their requests until the process
/// ends or Ctrl+C. Refused in FreeCAD's window, which serves through `install()`, and
/// when something already serves.
#[pyfunction]
pub fn serve(py: Python<'_>) -> PyResult<()> {
    if gui_up(py)? {
        return Err(PyRuntimeError::new_err(
            "serve() is for FreeCADCmd; FreeCAD's window already serves agents through the Joinwright add-on",
        ));
    }
    claim(Drainer::Loop).map_err(PyRuntimeError::new_err)?;
    keep_panics();
    let settings = Settings::from_env();
    let (port, queue) = start(settings).map_err(|why| {
        release();
        PyRuntimeError::new_err(why)
    })?;
    let mut main = Main {
        queue,
        cad: FreeCad::new(settings.allow_python),
    };
    let mut stdout = std::io::stdout();
    let _ = stdout.write_all(connect_text(port).as_bytes());
    let _ = stdout.flush();
    loop {
        // Waiting lets go of Python, and each job takes it back while it runs.
        let Main { queue, cad } = &mut main;
        let ran = py.detach(move || queue.wait_and_drain(cad, HEADLESS_WAIT, HEADLESS_BUDGET));
        report_panics(py);
        if ran.is_none() {
            return Err(PyRuntimeError::new_err(
                "the MCP server stopped; see the messages above",
            ));
        }
        py.check_signals()?;
    }
}
