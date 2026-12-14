//! `cargo xtask freecad-install --freecad DIR` builds the module in release mode and
//! installs the add-on into DIR/Mod/Joinwright.
//! `cargo xtask freecad-check --freecad DIR` installs it, then runs its self test inside
//! headless FreeCAD and checks the result.

use std::path::{Path, PathBuf};
use std::process::{Command, ExitCode};

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let result = match args.first().map(String::as_str) {
        Some("freecad-install") => freecad_dir(&args).and_then(|dir| install(&dir).map(|_| ())),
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
    let dir = PathBuf::from(args.get(at + 1).ok_or("--freecad needs a folder")?);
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

fn install(freecad: &Path) -> Result<PathBuf, String> {
    let root = root();
    let mut build = Command::new(env!("CARGO"));
    build
        .current_dir(&root)
        .args([
            "build",
            "--release",
            "-p",
            "joinwright-freecad",
            "-p",
            "joinwright-mcp",
        ])
        // PyO3 0.30 replaced the `extension-module` feature with this variable: build a
        // module Python loads, not a program that embeds Python.
        .env("PYO3_BUILD_EXTENSION_MODULE", "1");
    let python = freecad_python(freecad);
    if python.is_file() {
        build.env("PYO3_PYTHON", &python);
    }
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

fn copy(from: &Path, to: &Path) -> Result<(), String> {
    std::fs::copy(from, to)
        .map(|_| ())
        .map_err(|e| format!("couldn't copy {} to {}: {e}", from.display(), to.display()))
}

fn check(freecad: &Path) -> Result<(), String> {
    let target = install(freecad)?;
    let exe = freecad.join("bin").join(if cfg!(windows) {
        "FreeCADCmd.exe"
    } else {
        "FreeCADCmd"
    });
    // The one line of glue FreeCAD needs: put the add-on on the path, import, run.
    let script = format!(
        "import sys; sys.path.insert(0, r'{}'); import joinwright_freecad; print('JOINWRIGHT ' + joinwright_freecad.selftest())",
        target.display()
    );
    let stdout = run(Command::new(&exe).args(["-c", &script]))?;
    let line = stdout
        .lines()
        .find_map(|l| l.trim_end().strip_prefix("JOINWRIGHT "))
        .ok_or_else(|| format!("no self test result in FreeCAD's output:\n{stdout}"))?;
    let report: serde_json::Value = serde_json::from_str(line).map_err(|e| e.to_string())?;
    let boards = report["boards"].as_u64().unwrap_or(0);
    if boards != 8 || report["groups"] != 1 {
        return Err(format!("expected 8 boards in 1 group, got {report}"));
    }
    // Side A is 18 x 300 x 2000 minus its holes and the back groove, so a little less
    // than the full block, and clearly more than nothing.
    let side = report["volumes"]["jw0_A"].as_f64().unwrap_or(0.0);
    let full = 18.0 * 300.0 * 2000.0;
    if !(side > 0.9 * full && side < full) {
        return Err(format!(
            "side A volume {side} is not just under {full}: holes didn't cut"
        ));
    }
    println!(
        "FreeCAD drew {boards} boards in {} ms; side A volume {side:.0} mm3",
        report["millis"]
    );
    Ok(())
}
