# Joinwright for FreeCAD Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Ask any AI for a piece of furniture and watch it appear, live, in FreeCAD, with every board, hole and groove exactly where the Joinwright engine put it.

**Architecture:** The AI keeps talking to the `joinwright-mcp` server I already have, which saves the design to a project file after every kept change. A FreeCAD add-on, written in Rust and compiled with PyO3 into a module FreeCAD loads, watches that file, rebuilds the design with the same engine, and redraws it in a FreeCAD document. The engine stays the only thing that decides geometry; the add-on only draws. FreeCAD requires a two-line `InitGui.py` to load any add-on, and that is the only non-Rust file.

**Tech Stack:** Rust 2024, PyO3 0.30 with `abi3-py311` (one build loads in FreeCAD 1.1 on Python 3.11 and FreeCAD 26.3 on Python 3.13), FreeCAD 26.3 (`Part`, `App`, `Gui`, PySide's `QTimer`), the existing `joinwright-engine` and `joinwright-mcp` crates.

---

## Why a watched file and not a server inside FreeCAD

I looked at hosting the MCP server inside FreeCAD. Claude Desktop and several other apps only start MCP servers over stdio, so they would still need a bridge process, and a server inside FreeCAD needs a port, a background thread and careful hand-off to Qt's main thread. Watching the project file avoids all of that:

- Every MCP client works today, over stdio or HTTP, because the server is the one I already tested.
- FreeCAD only reads. The server writes the file atomically (write `.tmp`, then rename), so FreeCAD never sees half a file.
- Everything in FreeCAD happens on its own main thread from a `QTimer`, so there are no locks and no thread hand-off.
- Closing FreeCAD loses nothing, and opening it again shows the current design.

The shared file is `Documents/Joinwright/design.json` in the user's home folder, which both sides agree on by default. `JOINWRIGHT_DESIGN` overrides it.

Hand edits in FreeCAD don't flow back to the design in this plan. The drawn boards are output; the design changes through the AI. Editing in FreeCAD comes later.

## Facts checked on this machine (2026-12-15)

- FreeCAD 26.3 portable is at `D:\FreeCAD`. `bin\FreeCADCmd.exe -c "..."` runs headless. Its Python is 3.13.18 and `bin\python3.dll` (the stable ABI library abi3 modules link to) is present.
- FreeCAD adds every `Mod/<name>` folder to `sys.path`, so a `joinwright_freecad.pyd` next to `InitGui.py` imports by name. I install into `D:\FreeCAD\Mod\Joinwright`, FreeCAD's own Mod folder, so nothing goes into `%APPDATA%`.
- FreeCAD's `PySide` module maps to PySide6 in 26.3, and `QtCore.QTimer` runs its callback on the main thread.
- `Part.makeBox(l, w, h, Vector)`, `Part.makeCylinder(r, h, Vector base, Vector dir)`, `Part.makeCompound([...])` and `shape.cut(compound)` exist. One `cut` per board with a compound of all its holes and grooves is far faster than one cut per hole.
- `doc.openTransaction(name)`, `commitTransaction()` and `abortTransaction()` make one undo step. 26.3 has a separate undo stack per document, so always call them on the Joinwright document, not on `ActiveDocument`.
- `obj.Name` is the fixed internal id and must be ASCII; `obj.Label` is what the user sees and may be anything.

## File structure

- `crates/joinwright-scene/` (new, pure Rust, fully unit tested)
  - `src/lib.rs`: module list and re-exports.
  - `src/scene.rs`: turns engine pieces into a `Scene`: blocks, cylinders and groove blocks in millimeters, laid out side by side, with FreeCAD-safe names, labels and colors.
  - `src/watch.rs`: `DesignWatcher`, which polls the design file and returns a new `Scene` only when the file really changed.
- `crates/joinwright-freecad/` (new, `cdylib`, PyO3)
  - `src/lib.rs`: the Python module `joinwright_freecad` with `install()`, `tick()` and `selftest()`.
  - `src/draw.rs`: draws a `Scene` into a FreeCAD document through FreeCAD's Python API.
- `addon/Joinwright/` (new): `InitGui.py` (two lines), `package.xml`, `Resources/icons/Joinwright.svg`.
- `xtask/` (new): `cargo xtask freecad-install` and `cargo xtask freecad-check`, so building, installing and testing the add-on are Rust commands.
- `.cargo/config.toml` (new): the `xtask` alias.
- `crates/joinwright-mcp/src/lib.rs`: create the project file's folder before saving.
- `README.md`, `docs/plans/2026-11-29-phase-1-roadmap.md`: docs.

`joinwright-freecad` has no Rust tests of its own (`test = false`), because a test binary linking PyO3 would need FreeCAD's Python to start. Its logic lives in `joinwright-scene`, which is tested normally, and the module itself is tested inside real FreeCAD by `cargo xtask freecad-check`.

---

### Task 1: The scene

**Files:**
- Create: `crates/joinwright-scene/Cargo.toml`, `crates/joinwright-scene/src/lib.rs`, `crates/joinwright-scene/src/scene.rs`
- Modify: `Cargo.toml` (workspace members and `joinwright-scene` in `[workspace.dependencies]`)
- Test: `crates/joinwright-scene/tests/scene.rs`

- [ ] **Step 1: Create the crate**

`crates/joinwright-scene/Cargo.toml`:

```toml
[package]
name = "joinwright-scene"
description = "A drawable picture of a Joinwright design, for FreeCAD and other viewers"
version.workspace = true
edition.workspace = true
rust-version.workspace = true
license.workspace = true
repository.workspace = true
authors.workspace = true

[dependencies]
joinwright-core.workspace = true
joinwright-engine.workspace = true

[lints]
workspace = true
```

`crates/joinwright-scene/src/lib.rs`:

```rust
//! A drawable picture of a Joinwright design: one block per board minus its holes and
//! grooves, in millimeters, laid out ready for FreeCAD or any other viewer.

pub mod scene;

pub use scene::{Block, Cut, Group, OVERCUT, PIECE_GAP_MM, Scene, Solid, build};
```

Add `"crates/joinwright-scene"` to `members` and `joinwright-scene = { path = "crates/joinwright-scene" }` to `[workspace.dependencies]` in the root `Cargo.toml`.

- [ ] **Step 2: Write the failing tests**

`crates/joinwright-scene/tests/scene.rs`:

```rust
use joinwright_core::catalog::Catalog;
use joinwright_core::hardware::HardwareId;
use joinwright_core::material::{EdgeBandId, MaterialId};
use joinwright_core::part::Role;
use joinwright_core::template::{BackStyle, CarcassParams, Connector, Template, TopBottomStyle};
use joinwright_core::units::Length;
use joinwright_engine::{Command, Engine};
use joinwright_scene::{Cut, OVERCUT, PIECE_GAP_MM, build};

fn bookcase(width: i64) -> CarcassParams {
    CarcassParams {
        width: Length::mm(width),
        height: Length::mm(2000),
        depth: Length::mm(300),
        material: MaterialId::new("melamine-white-18"),
        top_bottom: TopBottomStyle::BetweenSides,
        back: BackStyle::Grooved { material: MaterialId::new("hdf-3") },
        connector: Connector::CamDowel {
            cam: HardwareId::new("cam-15"),
            dowel: HardwareId::new("dowel-8x30"),
        },
        front_edge_band: Some(EdgeBandId::new("pvc-2")),
        fixed_shelves: vec![Length::mm(1000)],
        adjustable_shelves: vec![Length::mm(400), Length::mm(1500)],
        shelf_pin: None,
    }
}

fn engine_with(widths: &[i64]) -> Engine {
    let mut engine = Engine::new(Catalog::builtin());
    for (index, width) in widths.iter().enumerate() {
        engine
            .apply(Command::AddPiece {
                name: format!("Bookcase {}", index + 1),
                template: Template::Carcass(bookcase(*width)),
            })
            .expect("the bookcase is valid");
    }
    engine
}

#[test]
fn every_board_becomes_one_solid_with_a_readable_label() {
    let engine = engine_with(&[800]);
    let scene = build(engine.pieces());
    assert_eq!(scene.groups.len(), 1);
    let group = &scene.groups[0];
    assert_eq!(group.key, "jw0");
    assert_eq!(group.name, "Bookcase 1");
    assert_eq!(group.solids.len(), engine.pieces()[0].parts.len());
    let side = &group.solids[0];
    assert_eq!(side.key, "jw0_A");
    assert_eq!(side.label, "A side");
    assert_eq!(side.role, Role::Side);
    assert_eq!(side.block.size, [18.0, 300.0, 2000.0]);
    let shelf = group.solids.iter().find(|s| s.role == Role::AdjustableShelf).unwrap();
    assert!(shelf.label.ends_with(" adjustable shelf"), "{}", shelf.label);
}

#[test]
fn holes_become_cylinders_that_start_just_outside_the_face() {
    let engine = engine_with(&[800]);
    let piece = &engine.pieces()[0];
    let scene = build(engine.pieces());
    for (part, solid) in piece.parts.iter().zip(&scene.groups[0].solids) {
        assert_eq!(part.features.len(), solid.cuts.len(), "part {}", part.label);
    }
    let cylinders: Vec<_> = scene.groups[0]
        .solids
        .iter()
        .flat_map(|s| &s.cuts)
        .filter_map(|c| match c {
            Cut::Cylinder { base, axis, radius, height } => Some((*base, *axis, *radius, *height)),
            Cut::Block(_) => None,
        })
        .collect();
    assert!(!cylinders.is_empty());
    for (_, axis, radius, height) in &cylinders {
        let length: f64 = axis.iter().map(|a| a * a).sum();
        assert_eq!(length, 1.0, "the drilling direction is a unit vector");
        assert!(*radius > 0.0 && *height > 0.0);
    }
    // A cam housing is 15 mm across, so radius 7.5, and drilled one overcut deeper.
    assert!(cylinders.iter().any(|(_, _, r, _)| *r == 7.5));
}

#[test]
fn a_groove_reaching_the_board_edge_cuts_past_it() {
    let engine = engine_with(&[800]);
    let scene = build(engine.pieces());
    let overcut = OVERCUT.um() as f64 / 1000.0;
    let side = &scene.groups[0].solids[0];
    let groove = side
        .cuts
        .iter()
        .find_map(|c| match c {
            Cut::Block(b) => Some(*b),
            Cut::Cylinder { .. } => None,
        })
        .expect("a grooved back puts a groove in the side");
    let low = side.block.origin;
    let high = [low[0] + side.block.size[0], low[1] + side.block.size[1], low[2] + side.block.size[2]];
    let groove_high = [
        groove.origin[0] + groove.size[0],
        groove.origin[1] + groove.size[1],
        groove.origin[2] + groove.size[2],
    ];
    // Along the side's height the groove runs the full length, so it pokes out at both ends.
    assert_eq!(groove.origin[2], low[2] - overcut);
    assert_eq!(groove_high[2], high[2] + overcut);
}

#[test]
fn pieces_stand_side_by_side_with_a_gap() {
    let engine = engine_with(&[800, 600]);
    let scene = build(engine.pieces());
    let lowest_x = |g: &joinwright_scene::Group| {
        g.solids.iter().map(|s| s.block.origin[0]).fold(f64::INFINITY, f64::min)
    };
    assert_eq!(lowest_x(&scene.groups[0]), 0.0);
    assert_eq!(lowest_x(&scene.groups[1]), 800.0 + PIECE_GAP_MM);
    assert_eq!(scene.groups[1].key, "jw1");
}

#[test]
fn an_empty_design_is_an_empty_scene() {
    let engine = Engine::new(Catalog::builtin());
    assert!(build(engine.pieces()).groups.is_empty());
}
```

The import paths (`joinwright_core::template::...`, `joinwright_core::hardware::HardwareId`, `joinwright_core::material::...`) follow `crates/joinwright-engine/tests/engine.rs`; copy that file's `use` lines if any path differs.

- [ ] **Step 3: Run them and watch them fail**

Run: `cargo test -p joinwright-scene`
Expected: FAIL to compile with "unresolved import `joinwright_scene::Cut`" (the module is empty).

- [ ] **Step 4: Write the scene**

`crates/joinwright-scene/src/scene.rs`:

```rust
//! Engine pieces turned into simple solids: a block per board, minus a cylinder per
//! hole and a block per groove. Coordinates are millimeters as `f64`, the unit FreeCAD
//! works in, converted from the engine's exact micrometers only here, at the edge.

use joinwright_core::feature::Feature;
use joinwright_core::geometry::{Aabb, Axis, Direction, Vec3};
use joinwright_core::part::{Part, Role};
use joinwright_core::piece::Piece;
use joinwright_core::units::Length;

/// Space between pieces laid out side by side, in millimeters.
pub const PIECE_GAP_MM: f64 = 300.0;

/// How far a cutting tool reaches past a face it is flush with. A cut that stops exactly
/// at a face can leave a skin of zero thickness, so tools go 10 micrometers further.
pub const OVERCUT: Length = Length::from_um(10);

/// An axis-aligned box: its lowest corner and its size, in millimeters.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Block {
    pub origin: [f64; 3],
    pub size: [f64; 3],
}

/// Material to remove from a board.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Cut {
    /// A drilled hole: `base` is the center of the circle the drill starts from, `axis`
    /// a unit vector along the drilling direction.
    Cylinder { base: [f64; 3], axis: [f64; 3], radius: f64, height: f64 },
    /// A groove or rebate.
    Block(Block),
}

/// One board, ready to draw.
#[derive(Debug, Clone, PartialEq)]
pub struct Solid {
    /// Unique and ASCII, so it can be a FreeCAD object name: `jw<piece id>_<label>`.
    pub key: String,
    /// What the user sees, such as "A side".
    pub label: String,
    pub role: Role,
    pub material: String,
    /// Red, green and blue from 0 to 1.
    pub color: (f32, f32, f32),
    pub block: Block,
    pub cuts: Vec<Cut>,
}

/// One piece of furniture.
#[derive(Debug, Clone, PartialEq)]
pub struct Group {
    /// `jw<piece id>`, a FreeCAD object name.
    pub key: String,
    pub name: String,
    pub solids: Vec<Solid>,
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct Scene {
    pub groups: Vec<Group>,
}

/// Builds the scene for a design. Each piece is moved along X so the pieces stand side
/// by side, `PIECE_GAP_MM` apart, in the order the engine keeps them. Moving is only for
/// showing them; the design itself is untouched.
pub fn build(pieces: &[Piece]) -> Scene {
    let mut groups = Vec::new();
    let mut next_x = 0.0;
    for piece in pieces {
        let Some(bounds) = piece.bounds() else { continue };
        let shift = next_x - mm(bounds.min.x);
        groups.push(Group {
            key: format!("jw{}", piece.id.0),
            name: piece.name.clone(),
            solids: piece.parts.iter().map(|part| solid(piece, part, shift)).collect(),
        });
        next_x += mm(bounds.max.x - bounds.min.x) + PIECE_GAP_MM;
    }
    Scene { groups }
}

fn solid(piece: &Piece, part: &Part, shift: f64) -> Solid {
    let cuts = part
        .features
        .iter()
        .map(|feature| match feature {
            Feature::Hole(hole) => {
                let back = hole.direction.opposite();
                let start = hole.entry.moved(back, OVERCUT);
                let extra = if hole.through { OVERCUT * 2 } else { OVERCUT };
                Cut::Cylinder {
                    base: point(start, shift),
                    axis: unit(hole.direction),
                    radius: mm(hole.diameter) / 2.0,
                    height: mm(hole.depth + extra),
                }
            }
            Feature::Groove(groove) => Cut::Block(block(&overcut(&groove.region, &part.bounds), shift)),
        })
        .collect();
    Solid {
        key: format!("jw{}_{}", piece.id.0, ascii(&part.label)),
        label: format!("{} {}", part.label, part.role.as_str().replace('_', " ")),
        role: part.role,
        material: part.material.to_string(),
        color: color(part.role),
        block: block(&part.bounds, shift),
        cuts,
    }
}

/// Extends a groove past every face of the board it is flush with.
fn overcut(region: &Aabb, board: &Aabb) -> Aabb {
    let mut grown = *region;
    for axis in Axis::ALL {
        if region.min.get(axis) <= board.min.get(axis) {
            grown.min = grown.min.with(axis, grown.min.get(axis) - OVERCUT);
        }
        if region.max.get(axis) >= board.max.get(axis) {
            grown.max = grown.max.with(axis, grown.max.get(axis) + OVERCUT);
        }
    }
    grown
}

fn color(role: Role) -> (f32, f32, f32) {
    match role {
        Role::Back => (0.78, 0.72, 0.62),
        _ => (0.94, 0.93, 0.90),
    }
}

fn mm(length: Length) -> f64 {
    length.um() as f64 / 1000.0
}

fn point(v: Vec3, shift: f64) -> [f64; 3] {
    [mm(v.x) + shift, mm(v.y), mm(v.z)]
}

fn block(b: &Aabb, shift: f64) -> Block {
    let size = b.size();
    Block { origin: point(b.min, shift), size: [mm(size.x), mm(size.y), mm(size.z)] }
}

fn unit(direction: Direction) -> [f64; 3] {
    let sign = if direction.is_positive() { 1.0 } else { -1.0 };
    match direction.axis() {
        Axis::X => [sign, 0.0, 0.0],
        Axis::Y => [0.0, sign, 0.0],
        Axis::Z => [0.0, 0.0, sign],
    }
}

/// Keeps ASCII letters and digits, and turns anything else into `_`.
fn ascii(label: &str) -> String {
    label.chars().map(|c| if c.is_ascii_alphanumeric() { c } else { '_' }).collect()
}
```

If `MaterialId` has no `Display`, use its accessor for the id text (check `crates/joinwright-core/src/material.rs`). If `Piece::bounds` or `Aabb::size` differ in name, use what `crates/joinwright-core/src/piece.rs` and `geometry.rs` provide; both exist today.

- [ ] **Step 5: Run the tests**

Run: `cargo test -p joinwright-scene`
Expected: PASS, 5 tests. If the groove test finds the groove in a different part, pick the part whose role is `Side` explicitly rather than `solids[0]`.

- [ ] **Step 6: Gates and commit**

Run: `cargo fmt --all -- --check`, `cargo clippy --workspace --all-targets --all-features -- -D warnings`, `cargo test --workspace --all-features`
Expected: all pass.

```
git add Cargo.toml Cargo.lock crates/joinwright-scene
git commit -m "Turn a design into a drawable scene"
```

---

### Task 2: Watching the design file

**Files:**
- Create: `crates/joinwright-scene/src/watch.rs`
- Modify: `crates/joinwright-scene/src/lib.rs`
- Test: `crates/joinwright-scene/tests/watch.rs`

- [ ] **Step 1: Write the failing tests**

`crates/joinwright-scene/tests/watch.rs`:

```rust
use joinwright_core::catalog::Catalog;
use joinwright_core::project::Project;
use joinwright_scene::watch::{DesignWatcher, Poll, default_design_path};
use std::path::PathBuf;
use std::sync::atomic::{AtomicU32, Ordering};

fn scratch(name: &str) -> PathBuf {
    static NEXT: AtomicU32 = AtomicU32::new(0);
    let dir = std::env::temp_dir().join(format!(
        "joinwright-watch-{}-{}",
        std::process::id(),
        NEXT.fetch_add(1, Ordering::Relaxed)
    ));
    std::fs::create_dir_all(&dir).unwrap();
    dir.join(name)
}

fn empty_project() -> String {
    Project::new(&Catalog::builtin()).to_json()
}

#[test]
fn a_missing_file_is_reported_once_and_then_quietly() {
    let mut watcher = DesignWatcher::new(scratch("design.json"), Catalog::builtin());
    assert!(matches!(watcher.poll(), Poll::Missing));
    assert!(matches!(watcher.poll(), Poll::Unchanged));
}

#[test]
fn a_new_file_gives_a_scene_and_the_same_file_gives_nothing() {
    let path = scratch("design.json");
    std::fs::write(&path, empty_project()).unwrap();
    let mut watcher = DesignWatcher::new(path.clone(), Catalog::builtin());
    match watcher.poll() {
        Poll::Changed(scene) => assert!(scene.groups.is_empty()),
        other => panic!("expected a scene, got {other:?}"),
    }
    assert!(matches!(watcher.poll(), Poll::Unchanged));
    // Rewriting the same bytes is not a change, even though the file was touched.
    std::fs::write(&path, empty_project()).unwrap();
    assert!(matches!(watcher.poll(), Poll::Unchanged));
}

#[test]
fn a_broken_file_is_reported_with_the_reason_and_the_last_scene_is_kept() {
    let path = scratch("design.json");
    std::fs::write(&path, "{ not json").unwrap();
    let mut watcher = DesignWatcher::new(path.clone(), Catalog::builtin());
    match watcher.poll() {
        Poll::Invalid(reason) => assert!(reason.contains("design.json"), "{reason}"),
        other => panic!("expected Invalid, got {other:?}"),
    }
    assert!(matches!(watcher.poll(), Poll::Unchanged), "the same broken file is reported once");
    std::fs::write(&path, empty_project()).unwrap();
    assert!(matches!(watcher.poll(), Poll::Changed(_)));
}

#[test]
fn the_default_path_is_in_documents_unless_overridden() {
    let path = default_design_path(None, Some("C:/Users/someone".into()));
    assert_eq!(path, PathBuf::from("C:/Users/someone/Documents/Joinwright/design.json"));
    let path = default_design_path(Some("D:/jobs/kitchen.json".into()), Some("C:/Users/someone".into()));
    assert_eq!(path, PathBuf::from("D:/jobs/kitchen.json"));
}
```

- [ ] **Step 2: Run them and watch them fail**

Run: `cargo test -p joinwright-scene --test watch`
Expected: FAIL to compile, "could not find `watch` in `joinwright_scene`".

- [ ] **Step 3: Write the watcher**

Add `pub mod watch;` to `crates/joinwright-scene/src/lib.rs`.

`crates/joinwright-scene/src/watch.rs`:

```rust
//! Polls the design file the MCP server saves, and rebuilds the scene when it changes.
//! Polling is cheap: a metadata call each time, and the file is read only when its size
//! or modification time moved. The bytes are compared too, so a rewrite of the same
//! design doesn't redraw anything.

use crate::scene::{Scene, build};
use joinwright_core::catalog::Catalog;
use joinwright_core::project::Project;
use joinwright_engine::Engine;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

#[derive(Debug)]
pub enum Poll {
    /// Nothing new since the last poll.
    Unchanged,
    /// The file doesn't exist. Reported once until it appears.
    Missing,
    /// The file changed and this is the new design.
    Changed(Scene),
    /// The file changed but can't be used; the reason names the file. Reported once per
    /// version of the file. The last good scene stays on screen.
    Invalid(String),
}

pub struct DesignWatcher {
    path: PathBuf,
    catalog: Catalog,
    stamp: Option<(u64, SystemTime)>,
    bytes: Option<Vec<u8>>,
    missing_reported: bool,
}

impl DesignWatcher {
    pub fn new(path: PathBuf, catalog: Catalog) -> Self {
        DesignWatcher { path, catalog, stamp: None, bytes: None, missing_reported: false }
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    pub fn poll(&mut self) -> Poll {
        let Ok(meta) = std::fs::metadata(&self.path) else {
            self.stamp = None;
            self.bytes = None;
            if self.missing_reported {
                return Poll::Unchanged;
            }
            self.missing_reported = true;
            return Poll::Missing;
        };
        self.missing_reported = false;
        let stamp = (meta.len(), meta.modified().unwrap_or(SystemTime::UNIX_EPOCH));
        if self.stamp == Some(stamp) {
            return Poll::Unchanged;
        }
        let Ok(bytes) = std::fs::read(&self.path) else {
            // The server may be renaming the file over this one right now; try next poll.
            return Poll::Unchanged;
        };
        self.stamp = Some(stamp);
        if self.bytes.as_deref() == Some(&bytes[..]) {
            return Poll::Unchanged;
        }
        self.bytes = Some(bytes.clone());
        match self.load(&bytes) {
            Ok(scene) => Poll::Changed(scene),
            Err(reason) => Poll::Invalid(format!("{}: {reason}", self.path.display())),
        }
    }

    fn load(&self, bytes: &[u8]) -> Result<Scene, String> {
        let text = std::str::from_utf8(bytes).map_err(|_| "the file isn't UTF-8 text".to_string())?;
        let project = Project::from_json(text).map_err(|error| error.to_string())?;
        let mut engine = Engine::new(self.catalog.clone());
        engine.load(project).map_err(|rejection| rejection.to_string())?;
        Ok(build(engine.pieces()))
    }
}

/// Where the design lives when nothing else is said: `JOINWRIGHT_DESIGN` if set,
/// otherwise `Documents/Joinwright/design.json` in the home folder. The caller passes
/// the two environment values so this stays a pure function.
pub fn default_design_path(override_path: Option<String>, home: Option<String>) -> PathBuf {
    if let Some(path) = override_path.filter(|p| !p.trim().is_empty()) {
        return PathBuf::from(path);
    }
    let home = home.unwrap_or_else(|| ".".to_string());
    PathBuf::from(home).join("Documents").join("Joinwright").join("design.json")
}

/// `default_design_path` with the real environment: `JOINWRIGHT_DESIGN`, then
/// `USERPROFILE` on Windows or `HOME` elsewhere.
pub fn design_path_from_env() -> PathBuf {
    let home = std::env::var("USERPROFILE").ok().or_else(|| std::env::var("HOME").ok());
    default_design_path(std::env::var("JOINWRIGHT_DESIGN").ok(), home)
}
```

`Catalog` must be `Clone`; it is today (the engine clones it). If `PathBuf::join` produces backslashes on Windows, compare in the test with `PathBuf::from("C:/Users/someone").join("Documents").join("Joinwright").join("design.json")` instead of the literal.

- [ ] **Step 4: Run the tests**

Run: `cargo test -p joinwright-scene`
Expected: PASS, 9 tests.

- [ ] **Step 5: Gates and commit**

Run the three gates as in Task 1.

```
git add crates/joinwright-scene
git commit -m "Watch the design file and rebuild the scene"
```

---

### Task 3: The FreeCAD module, drawing, and installing it

**Files:**
- Create: `crates/joinwright-freecad/Cargo.toml`, `crates/joinwright-freecad/src/lib.rs`, `crates/joinwright-freecad/src/draw.rs`
- Create: `addon/Joinwright/InitGui.py`, `addon/Joinwright/package.xml`, `addon/Joinwright/Resources/icons/Joinwright.svg`
- Create: `xtask/Cargo.toml`, `xtask/src/main.rs`, `.cargo/config.toml`
- Modify: `Cargo.toml` (members `crates/joinwright-freecad` and `xtask`, `pyo3` in workspace dependencies)

- [ ] **Step 1: Check the PyO3 API once**

Read https://pyo3.rs/v0.30.1/building-and-distribution.html and the 0.30 migration guide for: the `abi3-py311` feature, whether `extension-module` is still needed on Windows, `Python::attach`, `Bound`, `PyModule::import`, `wrap_pyfunction!`, and `PyOnceLock` (or `GILOnceCell`). The code below uses those names; adjust to what 0.30.1 actually exports, and note any change in the report.

- [ ] **Step 2: Create the crate**

Root `Cargo.toml`: add `"crates/joinwright-freecad"` and `"xtask"` to `members`, and to `[workspace.dependencies]`:

```toml
joinwright-scene = { path = "crates/joinwright-scene" }
pyo3 = { version = "0.30", features = ["abi3-py311"] }
```

`crates/joinwright-freecad/Cargo.toml`:

```toml
[package]
name = "joinwright-freecad"
description = "Joinwright for FreeCAD: shows the design live in a FreeCAD document"
version.workspace = true
edition.workspace = true
rust-version.workspace = true
license.workspace = true
repository.workspace = true
authors.workspace = true

[lib]
name = "joinwright_freecad"
crate-type = ["cdylib"]
# A test binary would link FreeCAD's Python, which isn't there outside FreeCAD. The
# logic is tested in joinwright-scene, and this module inside FreeCAD by
# `cargo xtask freecad-check`.
test = false
doctest = false

[dependencies]
joinwright-core.workspace = true
joinwright-engine.workspace = true
joinwright-scene.workspace = true
pyo3.workspace = true
serde_json.workspace = true

[lints]
workspace = true
```

`unsafe_code = "forbid"` stays: PyO3's macros generate their unsafe code inside PyO3, and the module itself needs none. If a macro expansion trips the lint, add `#![allow(unsafe_code)]` only in `lib.rs` with a comment naming the macro, and say so in the report.

- [ ] **Step 3: Write the drawing code**

`crates/joinwright-freecad/src/draw.rs`:

```rust
//! Draws a scene into a FreeCAD document through FreeCAD's Python API. Each board is one
//! `Part::Feature`: a box with all its holes and grooves cut in a single boolean, which
//! is far faster than one cut per hole. Each piece is a group. A redraw replaces every
//! object Joinwright made before, in one transaction, so it is one undo step.

use joinwright_scene::{Block, Cut, Scene};
use pyo3::prelude::*;
use pyo3::types::PyList;

/// Marks objects Joinwright owns, so a redraw removes only those.
const PART_PROPERTY: &str = "JoinwrightPart";
const PIECE_PROPERTY: &str = "JoinwrightPiece";

pub struct Drawn {
    pub boards: usize,
    pub groups: usize,
}

pub fn draw(py: Python<'_>, doc: &Bound<'_, PyAny>, scene: &Scene) -> PyResult<Drawn> {
    doc.call_method1("openTransaction", ("Joinwright",))?;
    match draw_inside(py, doc, scene) {
        Ok(drawn) => {
            doc.call_method0("commitTransaction")?;
            Ok(drawn)
        }
        Err(error) => {
            doc.call_method0("abortTransaction")?;
            Err(error)
        }
    }
}

fn draw_inside(py: Python<'_>, doc: &Bound<'_, PyAny>, scene: &Scene) -> PyResult<Drawn> {
    let app = py.import("FreeCAD")?;
    let part = py.import("Part")?;
    let gui_up: bool = app.getattr("GuiUp")?.extract()?;
    clear(doc)?;
    let mut drawn = Drawn { boards: 0, groups: 0 };
    for group in &scene.groups {
        let folder = doc.call_method1("addObject", ("App::DocumentObjectGroup", &group.key))?;
        folder.setattr("Label", &group.name)?;
        mark(&folder, PIECE_PROPERTY, &group.key)?;
        drawn.groups += 1;
        for solid in &group.solids {
            let mut shape = make_box(&app, &part, &solid.block)?;
            if !solid.cuts.is_empty() {
                let tools = PyList::empty(py);
                for cut in &solid.cuts {
                    tools.append(make_cut(&app, &part, cut)?)?;
                }
                let compound = part.call_method1("makeCompound", (tools,))?;
                shape = shape.call_method1("cut", (compound,))?;
            }
            let object = doc.call_method1("addObject", ("Part::Feature", &solid.key))?;
            object.setattr("Label", &solid.label)?;
            object.setattr("Shape", shape)?;
            mark(&object, PART_PROPERTY, &solid.key)?;
            folder.call_method1("addObject", (&object,))?;
            if gui_up {
                object.getattr("ViewObject")?.setattr("ShapeColor", solid.color)?;
            }
            drawn.boards += 1;
        }
    }
    doc.call_method0("recompute")?;
    Ok(drawn)
}

/// Removes every object an earlier draw made: boards first, then their groups.
fn clear(doc: &Bound<'_, PyAny>) -> PyResult<()> {
    for property in [PART_PROPERTY, PIECE_PROPERTY] {
        let mut names = Vec::new();
        for object in doc.getattr("Objects")?.try_iter()? {
            let object = object?;
            if object.hasattr(property)? {
                names.push(object.getattr("Name")?.extract::<String>()?);
            }
        }
        for name in names {
            doc.call_method1("removeObject", (name,))?;
        }
    }
    Ok(())
}

fn mark(object: &Bound<'_, PyAny>, property: &str, value: &str) -> PyResult<()> {
    object.call_method1(
        "addProperty",
        ("App::PropertyString", property, "Joinwright", "Made by Joinwright; redrawn from the design"),
    )?;
    object.setattr(property, value)
}

fn vector<'py>(app: &Bound<'py, PyModule>, p: [f64; 3]) -> PyResult<Bound<'py, PyAny>> {
    app.getattr("Vector")?.call1((p[0], p[1], p[2]))
}

fn make_box<'py>(app: &Bound<'py, PyModule>, part: &Bound<'py, PyModule>, block: &Block) -> PyResult<Bound<'py, PyAny>> {
    part.call_method1(
        "makeBox",
        (block.size[0], block.size[1], block.size[2], vector(app, block.origin)?),
    )
}

fn make_cut<'py>(app: &Bound<'py, PyModule>, part: &Bound<'py, PyModule>, cut: &Cut) -> PyResult<Bound<'py, PyAny>> {
    match cut {
        Cut::Cylinder { base, axis, radius, height } => part.call_method1(
            "makeCylinder",
            (*radius, *height, vector(app, *base)?, vector(app, *axis)?),
        ),
        Cut::Block(block) => make_box(app, part, block),
    }
}
```

- [ ] **Step 4: Write the module with `selftest`**

`crates/joinwright-freecad/src/lib.rs`:

```rust
//! The `joinwright_freecad` Python module FreeCAD loads. All of it is Rust; FreeCAD's
//! two-line `InitGui.py` imports it and calls `install()`.

mod draw;

use joinwright_core::catalog::Catalog;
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
        "millis": started.elapsed().as_millis() as u64,
    });
    app.call_method1("closeDocument", ("JoinwrightSelftest",))?;
    Ok(report.to_string())
}

/// The reference bookcase: 800 x 2000 x 300, grooved back, cam and dowel, one fixed and
/// two adjustable shelves.
fn sample_pieces() -> Result<Vec<joinwright_core::piece::Piece>, String> {
    let text = r#"{"name":"Bookcase","template":{"template":"carcass","width":800,"height":2000,"depth":300,
        "material":"melamine-white-18","top_bottom":"between_sides","back":{"style":"grooved","material":"hdf-3"},
        "connector":{"type":"cam_dowel","cam":"cam-15","dowel":"dowel-8x30"},"front_edge_band":"pvc-2",
        "fixed_shelves":[1000],"adjustable_shelves":[400,1500]}}"#;
    #[derive(serde::Deserialize)]
    struct Add {
        name: String,
        template: joinwright_core::template::Template,
    }
    let add: Add = serde_json::from_str(text).map_err(|e| e.to_string())?;
    let mut engine = joinwright_engine::Engine::new(Catalog::builtin());
    engine
        .apply(joinwright_engine::Command::AddPiece { name: add.name, template: add.template })
        .map_err(|e| e.to_string())?;
    Ok(engine.pieces().to_vec())
}

#[pymodule]
fn joinwright_freecad(module: &Bound<'_, PyModule>) -> PyResult<()> {
    module.add_function(wrap_pyfunction!(selftest, module)?)?;
    Ok(())
}
```

Add `serde = { workspace = true }` to the crate's dependencies for the `Deserialize` derive.

- [ ] **Step 5: The add-on folder**

`addon/Joinwright/InitGui.py`, exactly two lines:

```python
import joinwright_freecad
joinwright_freecad.install()
```

`addon/Joinwright/package.xml`:

```xml
<?xml version="1.0" encoding="UTF-8" standalone="no" ?>
<package format="1" xmlns="https://wiki.freecad.org/Package_Metadata">
  <name>Joinwright</name>
  <description>Design furniture with any AI and watch it build up live in FreeCAD: exact boards, holes and grooves, a cut list and a hardware list.</description>
  <version>0.1.0</version>
  <date>2026-12-15</date>
  <maintainer email="95769464+bader-a-tech@users.noreply.github.com">Bader Aldoseri</maintainer>
  <license file="LICENSE-MIT">MIT OR Apache-2.0</license>
  <url type="repository" branch="main">https://github.com/bader-a-tech/joinwright</url>
  <icon>Resources/icons/Joinwright.svg</icon>
  <freecadmin>1.1.0</freecadmin>
  <pythonmin>3.11</pythonmin>
  <content>
    <other>
      <name>Joinwright</name>
      <subdirectory>./</subdirectory>
    </other>
  </content>
</package>
```

`addon/Joinwright/Resources/icons/Joinwright.svg`: a simple 64 by 64 icon of a panel with two dowel holes:

```xml
<svg xmlns="http://www.w3.org/2000/svg" width="64" height="64" viewBox="0 0 64 64">
  <rect x="6" y="10" width="52" height="44" rx="3" fill="#efe9dc" stroke="#6b5a3e" stroke-width="3"/>
  <circle cx="20" cy="32" r="5" fill="#6b5a3e"/>
  <circle cx="44" cy="32" r="5" fill="#6b5a3e"/>
</svg>
```

- [ ] **Step 6: The xtask**

`.cargo/config.toml`:

```toml
[alias]
xtask = "run --quiet --package xtask --"
```

`xtask/Cargo.toml`:

```toml
[package]
name = "xtask"
description = "Build, install and check Joinwright for FreeCAD"
version.workspace = true
edition.workspace = true
rust-version.workspace = true
license.workspace = true
publish = false

[dependencies]
serde_json.workspace = true

[lints]
workspace = true
```

`xtask/src/main.rs`:

```rust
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
    let at = args.iter().position(|a| a == "--freecad").ok_or("missing --freecad DIR")?;
    let dir = PathBuf::from(args.get(at + 1).ok_or("--freecad needs a folder")?);
    if !dir.join("bin").is_dir() {
        return Err(format!("{} doesn't look like a FreeCAD folder (no bin)", dir.display()));
    }
    Ok(dir)
}

fn root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).parent().unwrap().to_path_buf()
}

fn run(command: &mut Command) -> Result<String, String> {
    let output = command.output().map_err(|e| format!("couldn't start {command:?}: {e}"))?;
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

fn install(freecad: &Path) -> Result<PathBuf, String> {
    let root = root();
    run(Command::new(env!("CARGO")).current_dir(&root).args([
        "build", "--release", "-p", "joinwright-freecad", "-p", "joinwright-mcp",
    ]))?;
    let target = freecad.join("Mod").join("Joinwright");
    let icons = target.join("Resources").join("icons");
    std::fs::create_dir_all(&icons).map_err(|e| format!("{}: {e}", icons.display()))?;
    let addon = root.join("addon").join("Joinwright");
    for file in ["InitGui.py", "package.xml"] {
        copy(&addon.join(file), &target.join(file))?;
    }
    copy(&addon.join("Resources/icons/Joinwright.svg"), &icons.join("Joinwright.svg"))?;
    copy(&root.join("LICENSE-MIT"), &target.join("LICENSE-MIT"))?;
    let (built, installed) = module_files();
    copy(&root.join("target/release").join(built), &target.join(installed))?;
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
    let exe = freecad.join("bin").join(if cfg!(windows) { "FreeCADCmd.exe" } else { "FreeCADCmd" });
    // The one line of glue FreeCAD needs: put the add-on on the path, import, run.
    let script = format!(
        "import sys; sys.path.insert(0, r'{}'); import joinwright_freecad; print('JOINWRIGHT ' + joinwright_freecad.selftest())",
        target.display()
    );
    let stdout = run(Command::new(&exe).args(["-c", &script]))?;
    let line = stdout
        .lines()
        .find_map(|l| l.strip_prefix("JOINWRIGHT "))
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
        return Err(format!("side A volume {side} is not just under {full}: holes didn't cut"));
    }
    println!("FreeCAD drew {boards} boards in {} ms; side A volume {side:.0} mm3", report["millis"]);
    Ok(())
}
```

The expected 8 boards are the 8 cut list rows of the reference bookcase from plan 1D (two sides, top, bottom, back, one fixed and two adjustable shelves). If the real count differs, take it from `engine.pieces()[0].parts.len()` in the scene test and use that, saying so in the report.

- [ ] **Step 7: Build, install and check in FreeCAD**

Run: `cargo xtask freecad-check --freecad D:\FreeCAD`
Expected: `installed Joinwright into D:\FreeCAD\Mod\Joinwright`, then `FreeCAD drew 8 boards in N ms; side A volume ... mm3`, exit 0.

`install()` isn't written yet, so the installed `InitGui.py` would fail in the GUI; that's fine until Task 4, because `FreeCADCmd` doesn't run `InitGui.py`. If the module fails to import, check with `dumpbin /dependents target\release\joinwright_freecad.dll` (from the VS developer prompt) that it depends only on `python3.dll` and system DLLs.

- [ ] **Step 8: Gates and commit**

Run the three gates as in Task 1. `cargo test --workspace` builds the cdylib but runs no test binary for it.

```
git add Cargo.toml Cargo.lock .cargo/config.toml xtask crates/joinwright-freecad addon
git commit -m "Draw the design in FreeCAD from a Rust module"
```

---

### Task 4: Live in FreeCAD

**Files:**
- Modify: `crates/joinwright-freecad/src/lib.rs`
- Modify: `crates/joinwright-mcp/src/lib.rs` (create the project folder before saving), `crates/joinwright-mcp/tests/design.rs`
- Modify: `xtask/src/main.rs` (copy `joinwright-mcp` into the add-on)

- [ ] **Step 1: The server creates the design folder (test first)**

In `crates/joinwright-mcp/tests/design.rs` add:

```rust
#[tokio::test]
async fn autosave_creates_the_folder_for_the_project_file() {
    let dir = scratch_dir();
    let path = dir.join("not-yet").join("design.json");
    let server = joinwright_mcp::JoinwrightServer::with_project_file(Catalog::builtin(), &path).unwrap();
    let client = common::start(server).await;
    let result = common::ok(common::call(&client, "add_carcass", json!({"name": "Bookcase", "carcass": common::bookcase()})).await);
    assert_eq!(result["saved"], true, "{result}");
    assert!(path.exists());
    common::stop(client).await;
}
```

Use the scratch directory helper and imports the file's other autosave tests already use; match their names. Run `cargo test -p joinwright-mcp --test design autosave_creates` and see it fail with `saved: false`. Then in `save()` in `crates/joinwright-mcp/src/lib.rs`, before writing the `.tmp` file:

```rust
if let Some(parent) = path.parent().filter(|p| !p.as_os_str().is_empty()) {
    std::fs::create_dir_all(parent)
        .map_err(|error| format!("couldn't create {}: {error}", parent.display()))?;
}
```

Run it again: PASS.

- [ ] **Step 2: `install()` and `tick()`**

Add to `crates/joinwright-freecad/src/lib.rs`:

```rust
use joinwright_scene::watch::{DesignWatcher, Poll, design_path_from_env};
use pyo3::sync::PyOnceLock;
use std::sync::Mutex;

/// How often FreeCAD looks at the design file, in milliseconds.
const POLL_MS: u32 = 300;
const DOCUMENT: &str = "Joinwright";

static WATCHER: Mutex<Option<DesignWatcher>> = Mutex::new(None);
/// Keeps the timer alive for the life of FreeCAD.
static TIMER: PyOnceLock<Py<PyAny>> = PyOnceLock::new();

/// Called once by `InitGui.py` when FreeCAD's GUI starts. Starts watching the design
/// file and says where it is in the Report view.
#[pyfunction]
fn install(py: Python<'_>, module: &Bound<'_, PyModule>) -> PyResult<()> {
    let path = design_path_from_env();
    *WATCHER.lock().unwrap() = Some(DesignWatcher::new(path.clone(), Catalog::builtin()));
    let qtcore = py.import("PySide.QtCore")?;
    let timer = qtcore.getattr("QTimer")?.call0()?;
    timer.call_method1("setInterval", (POLL_MS,))?;
    timer.getattr("timeout")?.call_method1("connect", (module.getattr("tick")?,))?;
    timer.call_method0("start")?;
    let _ = TIMER.set(py, timer.unbind());
    message(py, &format!("Joinwright: showing the design in {}\n", path.display()))
}

/// Runs on FreeCAD's main thread from the timer. Redraws when the design changed.
/// Errors go to the Report view; nothing here may raise into Qt.
#[pyfunction]
fn tick(py: Python<'_>) {
    let polled = match WATCHER.lock().unwrap().as_mut() {
        Some(watcher) => watcher.poll(),
        None => return,
    };
    let result = match polled {
        Poll::Unchanged => Ok(()),
        Poll::Missing => message(py, "Joinwright: no design yet; ask your AI to add some furniture\n"),
        Poll::Invalid(reason) => warning(py, &format!("Joinwright: can't show the design: {reason}\n")),
        Poll::Changed(scene) => show(py, &scene),
    };
    if let Err(error) = result {
        let _ = warning(py, &format!("Joinwright: drawing failed: {error}\n"));
    }
}

fn show(py: Python<'_>, scene: &joinwright_scene::Scene) -> PyResult<()> {
    let app = py.import("FreeCAD")?;
    let existing = app.call_method1("listDocuments", ())?.get_item(DOCUMENT).ok();
    let (doc, fresh) = match existing {
        Some(doc) => (doc, false),
        None => (app.call_method1("newDocument", (DOCUMENT,))?, true),
    };
    let drawn = draw::draw(py, &doc, scene)?;
    if fresh && drawn.boards > 0 {
        let gui = py.import("FreeCADGui")?;
        gui.call_method1("SendMsgToActiveView", ("ViewFit",))?;
        gui.call_method1("SendMsgToActiveView", ("ViewAxo",))?;
    }
    message(py, &format!("Joinwright: drew {} boards in {} pieces\n", drawn.boards, drawn.groups))
}

fn message(py: Python<'_>, text: &str) -> PyResult<()> {
    py.import("FreeCAD")?.getattr("Console")?.call_method1("PrintMessage", (text,))?;
    Ok(())
}

fn warning(py: Python<'_>, text: &str) -> PyResult<()> {
    py.import("FreeCAD")?.getattr("Console")?.call_method1("PrintWarning", (text,))?;
    Ok(())
}
```

`listDocuments()` returns a dict keyed by document name; `get_item` is on `Bound<PyAny>` through `PyAnyMethods`. If the user closed the Joinwright document, the next change opens a new one, which is what I want. `install` takes the module as a parameter: register it with `#[pyfunction(pass_module)]` if 0.30 needs that for a `&Bound<PyModule>` first argument, and `InitGui.py` still calls `joinwright_freecad.install()` with no arguments.

Register both in the `#[pymodule]`:

```rust
module.add_function(wrap_pyfunction!(install, module)?)?;
module.add_function(wrap_pyfunction!(tick, module)?)?;
```

- [ ] **Step 3: Ship the server with the add-on**

In `xtask/src/main.rs` `install()`, after copying the module, also copy the server so one install gives both:

```rust
let server = if cfg!(windows) { "joinwright-mcp.exe" } else { "joinwright-mcp" };
copy(&root.join("target/release").join(server), &target.join(server))?;
```

- [ ] **Step 4: Check headless, then by hand in the GUI**

Run: `cargo xtask freecad-check --freecad D:\FreeCAD`. Expected: passes as in Task 3.

By hand (stop only processes you start, by id):

1. Set `JOINWRIGHT_DESIGN` to a scratch file for the FreeCAD process, start `D:\FreeCAD\bin\freecad.exe`, and confirm the Report view says "Joinwright: showing the design in ..." and "no design yet".
2. Run `D:\FreeCAD\Mod\Joinwright\joinwright-mcp.exe --project <same file>` and send it `initialize`, `notifications/initialized` and a `tools/call` of `add_carcass` with the reference bookcase on stdin, as in plan 1D's stdio check.
3. Within a second FreeCAD shows a "Joinwright" document with the bookcase: 8 boards in a "Bookcase" group, labels like "A side", holes visible on the sides. A screenshot of the FreeCAD window is the evidence.
4. Call `update_carcass` with width 900. FreeCAD redraws to 900 wide, and Ctrl+Z in FreeCAD returns to the previous drawing in one step.
5. Close FreeCAD and stop the server.

Paste the Report view lines and describe the screenshot in the report.

- [ ] **Step 5: Gates and commit**

```
git add crates/joinwright-freecad crates/joinwright-mcp xtask
git commit -m "Show the design live in FreeCAD"
```

---

### Task 5: Docs

**Files:**
- Modify: `README.md`, `docs/plans/2026-11-29-phase-1-roadmap.md`, this plan's checkboxes

- [ ] **Step 1: README "Use it in FreeCAD" section**

Before "Use it with an AI", add a section in my voice: install FreeCAD 1.1 or later; build and install with `cargo xtask freecad-install --freecad <FreeCAD folder>`; restart FreeCAD; point the AI app at the server that comes with the add-on, `<FreeCAD folder>/Mod/Joinwright/joinwright-mcp.exe`, with `--project` set to `Documents/Joinwright/design.json` (the file FreeCAD watches); then ask for furniture and watch the "Joinwright" document. Update the status paragraph: plan 1C adds FreeCAD. Update "How it will work": FreeCAD shows the design live instead of my own desktop app.

- [ ] **Step 2: Roadmap progress**

"Progress: plans 1A, 1B1, 1B2, 1D and 1C are done." Add notes for later: hand edits in FreeCAD flowing back into the design; drawing only the pieces that changed instead of everything; publishing to the Addon Manager with a prebuilt module per platform, which needs CI builds for Windows, Linux and macOS (the Addon Manager doesn't pick binaries per platform, so the add-on must ship all of them or download the right one); a TechDraw sheet per board.

- [ ] **Step 3: Tick this plan's checkboxes and commit**

```
git add README.md docs/plans
git commit -m "Document Joinwright for FreeCAD"
```
