//! `cargo xtask freecad-install --freecad DIR` builds the module in release mode and
//! installs the add-on into DIR/Mod/Joinwright.
//! `cargo xtask freecad-check --freecad DIR` installs it, runs its self test inside
//! headless FreeCAD, then serves agents from that FreeCAD and works through a scripted
//! MCP session, checking every result against FreeCAD's own geometry.

mod session;

use std::io::{BufRead, BufReader};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, ExitCode, Stdio};
use std::sync::mpsc;
use std::time::{Duration, Instant};

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let result = match args.first().map(String::as_str) {
        Some("freecad-install") => {
            freecad_dir(&args).and_then(|dir| install(&dir, Hooks::Without).map(|_| ()))
        }
        Some("freecad-check") => freecad_dir(&args).and_then(|dir| check(&dir)),
        _ => Err("usage: cargo xtask freecad-install|freecad-check --freecad DIR".to_string()),
    };
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(message) => {
            eprintln!("xtask: {message}");
            ExitCode::FAILURE
        }
    }
}

fn freecad_dir(args: &[String]) -> Result<PathBuf, String> {
    let at = args
        .iter()
        .position(|a| a == "--freecad")
        .ok_or("missing --freecad DIR")?;
    let value = args
        .get(at + 1)
        .filter(|value| !value.starts_with('-'))
        .ok_or("--freecad needs a folder")?;
    let dir = PathBuf::from(value);
    if !dir.join("bin").is_dir() {
        return Err(format!(
            "{} doesn't look like a FreeCAD folder (no bin)",
            dir.display()
        ));
    }
    Ok(dir)
}

fn root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .expect("xtask sits in the workspace root")
        .to_path_buf()
}

fn run(command: &mut Command) -> Result<String, String> {
    let output = command
        .output()
        .map_err(|e| format!("couldn't start {command:?}: {e}"))?;
    let stdout = String::from_utf8_lossy(&output.stdout).into_owned();
    if !output.status.success() {
        return Err(format!(
            "{command:?} failed:\n{stdout}\n{}",
            String::from_utf8_lossy(&output.stderr)
        ));
    }
    Ok(stdout)
}

/// The built library and the name Python imports it under on this platform.
fn module_files() -> (&'static str, &'static str) {
    if cfg!(windows) {
        ("joinwright_freecad.dll", "joinwright_freecad.pyd")
    } else if cfg!(target_os = "macos") {
        ("libjoinwright_freecad.dylib", "joinwright_freecad.abi3.so")
    } else {
        ("libjoinwright_freecad.so", "joinwright_freecad.abi3.so")
    }
}

/// FreeCAD's own Python, which PyO3 reads its build settings from.
fn freecad_python(freecad: &Path) -> PathBuf {
    if cfg!(windows) {
        freecad.join("bin").join("python.exe")
    } else {
        freecad.join("bin").join("python3")
    }
}

/// Whether the module gets the hooks only `freecad-check` uses.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Hooks {
    Without,
    /// `_fail_next_draw`, so the check can make a redraw fail on purpose.
    ForTheCheck,
}

fn install(freecad: &Path, hooks: Hooks) -> Result<PathBuf, String> {
    let root = root();
    let mut build = Command::new(env!("CARGO"));
    build.current_dir(&root).args([
        "build",
        "--release",
        "-p",
        "joinwright-freecad",
        "-p",
        "joinwright-mcp",
    ]);
    if hooks == Hooks::ForTheCheck {
        build.args(["--features", "joinwright-freecad/check-hooks"]);
    }
    build
        // PyO3 0.30 replaced the `extension-module` feature with this variable: build a
        // module Python loads, not a program that embeds Python.
        .env("PYO3_BUILD_EXTENSION_MODULE", "1");
    let python = freecad_python(freecad);
    if !python.is_file() {
        return Err(format!(
            "FreeCAD's Python isn't at {}; is this a complete FreeCAD folder?",
            python.display()
        ));
    }
    build.env("PYO3_PYTHON", &python);
    run(&mut build)?;
    let target = freecad.join("Mod").join("Joinwright");
    let icons = target.join("Resources").join("icons");
    std::fs::create_dir_all(&icons).map_err(|e| format!("{}: {e}", icons.display()))?;
    let addon = root.join("addon").join("Joinwright");
    for file in ["InitGui.py", "package.xml"] {
        copy(&addon.join(file), &target.join(file))?;
    }
    copy(
        &addon.join("Resources").join("icons").join("Joinwright.svg"),
        &icons.join("Joinwright.svg"),
    )?;
    copy(&root.join("LICENSE-MIT"), &target.join("LICENSE-MIT"))?;
    let (built, installed) = module_files();
    copy(
        &root.join("target").join("release").join(built),
        &target.join(installed),
    )?;
    // The server goes with the add-on, so one install gives both.
    let server = if cfg!(windows) {
        "joinwright-mcp.exe"
    } else {
        "joinwright-mcp"
    };
    copy(
        &root.join("target").join("release").join(server),
        &target.join(server),
    )?;
    println!("installed Joinwright into {}", target.display());
    Ok(target)
}

/// Copies to a temporary name next to `to`, then renames it over `to`, so a failed copy
/// never leaves half a file where FreeCAD would load it.
fn copy(from: &Path, to: &Path) -> Result<(), String> {
    let mut temporary = to.as_os_str().to_owned();
    temporary.push(".new");
    let temporary = PathBuf::from(temporary);
    std::fs::copy(from, &temporary)
        .and_then(|_| std::fs::rename(&temporary, to))
        .map_err(|error| {
            let _ = std::fs::remove_file(&temporary);
            // Windows: 32 is "in use by another process", 5 is "access denied". Both
            // mean FreeCAD or the server has the file open.
            let busy = cfg!(windows) && matches!(error.raw_os_error(), Some(32 | 5));
            let hint = if busy {
                "; close FreeCAD and any running joinwright-mcp first"
            } else {
                ""
            };
            format!(
                "couldn't copy {} to {}: {error}{hint}",
                from.display(),
                to.display()
            )
        })
}

/// Allowed difference between a board's drawn and expected volume. Overlapping cuts
/// are counted twice in the expected volume, which stays well under this.
const VOLUME_TOLERANCE: f64 = 0.005;

/// The most material, in cubic millimeters, a cut may leave behind: rounding only.
const LEFT_IN_CUT_MM3: f64 = 0.01;

/// How long FreeCAD gets to start and say where agents connect.
const START_TIMEOUT: Duration = Duration::from_secs(120);

/// The FreeCAD this check started, stopped however the check ends.
struct Started(Child);

impl Drop for Started {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

/// How long the whole scripted session may take. It takes a few seconds; this only
/// stops a stuck FreeCAD from hanging the check.
const SESSION_TIMEOUT: Duration = Duration::from_secs(10 * 60);

/// An empty folder for the check's files, removed however the check ends.
struct Scratch(PathBuf);

impl Scratch {
    fn new() -> Result<Scratch, String> {
        let folder = std::env::temp_dir().join(format!("joinwright-check-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&folder);
        std::fs::create_dir_all(&folder).map_err(|e| format!("{}: {e}", folder.display()))?;
        Ok(Scratch(folder))
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// A port nothing listens on right now.
fn free_port() -> Result<u16, String> {
    let listener = std::net::TcpListener::bind(("127.0.0.1", 0)).map_err(|e| e.to_string())?;
    Ok(listener.local_addr().map_err(|e| e.to_string())?.port())
}

fn check(freecad: &Path) -> Result<(), String> {
    let target = install(freecad, Hooks::ForTheCheck)?;
    let exe = freecad.join("bin").join(if cfg!(windows) {
        "FreeCADCmd.exe"
    } else {
        "FreeCADCmd"
    });
    let port = free_port()?;
    let scratch = Scratch::new()?;
    let scratch = scratch.0.as_path();
    // The glue FreeCAD needs: put the add-on on the path, run the self test, then serve
    // agents. The path comes in through the environment, so no quoting in it can break
    // the line.
    let script = "import os, sys; sys.path.insert(0, os.environ['JOINWRIGHT_ADDON_DIR']); import joinwright_freecad as j; print('JOINWRIGHT ' + j.selftest(), flush=True); j.serve()";
    let child = Command::new(&exe)
        .args(["-c", script])
        .env("JOINWRIGHT_ADDON_DIR", &target)
        .env("JOINWRIGHT_PORT", port.to_string())
        .env("JOINWRIGHT_ALLOW_PYTHON", "1")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::inherit())
        .spawn()
        .map_err(|e| format!("couldn't start {}: {e}", exe.display()))?;
    let mut started = Started(child);
    let stdout = started.0.stdout.take().ok_or("FreeCAD has no output")?;
    // Read everything FreeCAD prints, so it never blocks on a full pipe, and pass on the
    // two lines the check waits for.
    let (lines, wanted) = mpsc::channel::<String>();
    std::thread::spawn(move || {
        for line in BufReader::new(stdout).lines().map_while(Result::ok) {
            if line.starts_with("JOINWRIGHT ") || line.starts_with("Joinwright: ") {
                let _ = lines.send(line);
            }
        }
    });
    let waited = Instant::now();
    let mut report = None;
    let mut url = None;
    while report.is_none() || url.is_none() {
        let left = START_TIMEOUT
            .checked_sub(waited.elapsed())
            .ok_or("FreeCAD didn't start serving within two minutes")?;
        let line = wanted.recv_timeout(left).map_err(|_| {
            "FreeCAD stopped or went quiet before it said where agents connect".to_string()
        })?;
        if let Some(json) = line.strip_prefix("JOINWRIGHT ") {
            report =
                Some(serde_json::from_str::<serde_json::Value>(json).map_err(|e| e.to_string())?);
        } else if let Some(at) = line.strip_prefix("Joinwright: agents can connect at ") {
            url = Some(at.trim().to_string());
        } else {
            return Err(format!("FreeCAD said: {line}"));
        }
    }
    let (report, url) = (report.unwrap_or_default(), url.unwrap_or_default());
    let expected = check_selftest(&report)?;
    println!("FreeCAD serves agents at {url}");
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .map_err(|e| e.to_string())?;
    let lines = runtime
        .block_on(async {
            tokio::time::timeout(
                SESSION_TIMEOUT,
                session::run(&url, &expected, &report["furniture"], scratch),
            )
            .await
        })
        .map_err(|_| {
            format!(
                "the session took more than {} minutes; FreeCAD may be stuck",
                SESSION_TIMEOUT.as_secs() / 60
            )
        })?;
    drop(started);
    for line in lines? {
        println!("{line}");
    }
    Ok(())
}

/// Checks the self test's drawing of the reference bookcase and returns its boards.
fn check_selftest(
    report: &serde_json::Value,
) -> Result<serde_json::Map<String, serde_json::Value>, String> {
    let boards = report["boards"].as_u64().unwrap_or(0);
    let volumes = report["volumes"]
        .as_object()
        .ok_or_else(|| format!("no volumes in {report}"))?;
    if boards != 8 || report["groups"] != 1 || volumes.len() != 8 {
        return Err(format!("expected 8 boards in 1 group, got {report}"));
    }
    // Every board must come out at the volume its block and cuts add up to, so a
    // missing hole or groove anywhere fails the check.
    let mut worst = 0.0_f64;
    let mut most_left = 0.0_f64;
    for (key, volume) in volumes {
        let drawn = volume["drawn"].as_f64().unwrap_or(0.0);
        let expected = volume["expected"].as_f64().unwrap_or(0.0);
        let off = (drawn - expected).abs() / expected;
        // A NaN (expected volume zero) fails too.
        if off.is_nan() || off > VOLUME_TOLERANCE {
            return Err(format!(
                "board {key} is {drawn:.0} mm3 but should be about {expected:.0} mm3 ({:.2}% off): a cut is missing or wrong",
                off * 100.0
            ));
        }
        worst = worst.max(off);
        // The volume alone can't see one missing dowel hole, so each cut is checked too:
        // the board must have no material left inside it.
        let left = volume["left_in_cuts"].as_f64().unwrap_or(f64::INFINITY);
        if left > LEFT_IN_CUT_MM3 {
            return Err(format!(
                "board {key} still has {left:.3} mm3 inside one of its cuts: a hole or groove wasn't cut"
            ));
        }
        most_left = most_left.max(left);
    }
    println!(
        "FreeCAD drew {boards} boards in {} ms; every board within {:.3}% of its expected volume, \
         at most {most_left:.4} mm3 left inside any cut",
        report["millis"],
        worst * 100.0
    );
    Ok(volumes.clone())
}
