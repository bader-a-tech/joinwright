# Phase 1B2: validators and the command engine

> Work through the tasks in order. Each step is a checkbox; I tick it when it's done. Every task ends with a commit.

**Goal:** Every design is checked before it is kept, and every change goes through one command layer that rebuilds, compiles and validates, keeps the change with undo, or rejects it with the model untouched.

**Architecture:** Two new crates. `joinwright-check` validates compiled pieces and returns a `Report` of `Issue`s with stable codes. `joinwright-engine` owns the project: each `Command` edits a copy of the project, every piece is rebuilt from its template, compiled by `joinwright-joinery` and validated, and only a fully valid result replaces the current state. Outputs (cut list, hardware list) are read only from the engine's freshly compiled pieces.

**Tech stack:** Rust 2024 edition, `serde`, `thiserror`, `proptest`. No new external dependencies.

**Conventions used throughout:**

- Everything from plans 1A and 1B1 still holds. The code is the source of truth where it differs from older plan text.
- Validators run on **compiled** pieces: grooves must exist before a back panel sitting in one counts as allowed.
- Every issue in this plan is an error. `Severity::Warning` exists for later checks such as shelf sag.
- Write files with the editor tools, not PowerShell `Set-Content` or `Out-File`, which add a byte order mark.
- Commit messages are short and in my voice. No co-author lines.

---

## File structure

```
Cargo.toml                                      add the check and engine crates
crates/joinwright-check/
  Cargo.toml
  src/lib.rs                                    validate()
  src/report.rs                                 Severity, Code, Issue, Report
  src/structure.rs                              sizes, ids, labels, banding, thickness, grain, references
  src/sheets.rs                                 cut sizes against sheet sizes
  src/connectivity.rs                           every part joined to the rest
  src/collisions.rs                             parts overlapping, except a panel in its groove
  src/holes.rs                                  holes running into each other or meeting
  tests/common/mod.rs
  tests/structure.rs
  tests/placement.rs
  tests/validate_props.rs
crates/joinwright-engine/
  Cargo.toml
  src/lib.rs                                    Engine, Command, Applied, Rejection
  src/changes.rs                                Change, ChangeKind, diff
  tests/engine.rs
```

---

### Task 1: The check crate, reports and structure checks

**Files:**
- Modify: `Cargo.toml`
- Create: `crates/joinwright-check/Cargo.toml`
- Create: `crates/joinwright-check/src/lib.rs`
- Create: `crates/joinwright-check/src/report.rs`
- Create: `crates/joinwright-check/src/structure.rs`
- Create: `crates/joinwright-check/tests/common/mod.rs`
- Test: `crates/joinwright-check/tests/structure.rs`

- [x] **Step 1: Add the crate**

In the root `Cargo.toml`, add `"crates/joinwright-check"` to `members` (alphabetical) and under `[workspace.dependencies]`:

```toml
joinwright-check = { path = "crates/joinwright-check" }
joinwright-output = { path = "crates/joinwright-output" }
```

`crates/joinwright-check/Cargo.toml`:

```toml
[package]
name = "joinwright-check"
description = "Validators for Joinwright designs"
version.workspace = true
edition.workspace = true
rust-version.workspace = true
license.workspace = true
repository.workspace = true
authors.workspace = true

[dependencies]
joinwright-core.workspace = true
joinwright-output.workspace = true
serde.workspace = true

[dev-dependencies]
joinwright-joinery.workspace = true
proptest.workspace = true

[lints]
workspace = true
```

- [x] **Step 2: Write the shared test helpers**

`crates/joinwright-check/tests/common/mod.rs`:

```rust
#![allow(dead_code)]

use joinwright_check::{Code, Report};
use joinwright_core::catalog::Catalog;
use joinwright_core::hardware::HardwareId;
use joinwright_core::material::{EdgeBandId, MaterialId};
use joinwright_core::piece::{Piece, PieceId};
use joinwright_core::template::{BackStyle, CarcassParams, Connector, Template, TopBottomStyle};
use joinwright_core::units::Length;
use joinwright_joinery::compile;

/// The reference bookcase from plan 1A.
pub fn bookcase() -> CarcassParams {
    CarcassParams {
        width: Length::mm(800),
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
        shelf_pin: HardwareId::new("shelf-pin-5"),
    }
}

/// A carcass built from `params` and compiled with the built-in catalog.
pub fn compiled(params: CarcassParams) -> Piece {
    let catalog = Catalog::builtin();
    let piece = Template::Carcass(params).build(PieceId(0), "Bookcase", &catalog).expect("a valid carcass");
    compile(&piece, &catalog).expect("the carcass compiles")
}

pub fn codes(report: &Report) -> Vec<Code> {
    report.codes()
}
```

- [x] **Step 3: Write the failing tests**

`crates/joinwright-check/tests/structure.rs`:

```rust
mod common;

use common::{bookcase, codes, compiled};
use joinwright_check::{Code, Severity, validate};
use joinwright_core::catalog::Catalog;
use joinwright_core::geometry::{Axis, Direction};
use joinwright_core::material::{EdgeBandId, MaterialId};
use joinwright_core::part::PartId;

#[test]
fn the_reference_bookcase_has_no_issues() {
    let report = validate(&[compiled(bookcase())], &Catalog::builtin());
    assert_eq!(report.issues, vec![]);
    assert!(!report.has_errors());
}

#[test]
fn issues_name_the_piece_and_parts() {
    let mut piece = compiled(bookcase());
    piece.parts[1].label = "A".to_string();
    let report = validate(&[piece], &Catalog::builtin());
    let issue = &report.issues[0];
    assert_eq!((issue.code, issue.severity), (Code::DuplicateLabel, Severity::Error));
    assert_eq!(issue.piece, "Bookcase");
    assert_eq!(issue.parts, vec!["A".to_string()]);
    assert!(report.has_errors());
}

#[test]
fn reports_bad_sizes_ids_and_references() {
    let catalog = Catalog::builtin();

    let mut piece = compiled(bookcase());
    piece.parts[0].bounds.max.x = piece.parts[0].bounds.min.x;
    assert!(codes(&validate(&[piece], &catalog)).contains(&Code::PartSize));

    let mut piece = compiled(bookcase());
    piece.parts[1].id = PartId(0);
    assert!(codes(&validate(&[piece], &catalog)).contains(&Code::DuplicateId));

    let mut piece = compiled(bookcase());
    piece.connections[0].guest = PartId(99);
    assert!(codes(&validate(&[piece], &catalog)).contains(&Code::MissingPart));

    let mut piece = compiled(bookcase());
    piece.connections[0].guest = piece.connections[0].host;
    assert!(codes(&validate(&[piece], &catalog)).contains(&Code::SelfConnection));
}

#[test]
fn reports_banding_thickness_and_grain_problems() {
    let catalog = Catalog::builtin();

    let mut piece = compiled(bookcase());
    piece.parts[0].edge_banding.insert(Direction::PosX, EdgeBandId::new("pvc-2"));
    assert!(codes(&validate(&[piece], &catalog)).contains(&Code::BandOnFace));

    let mut piece = compiled(bookcase());
    piece.parts[0].material = MaterialId::new("hdf-3");
    assert!(codes(&validate(&[piece], &catalog)).contains(&Code::ThicknessMismatch));

    let mut piece = compiled(bookcase());
    piece.parts[0].material = MaterialId::new("oak-40");
    assert!(codes(&validate(&[piece], &catalog)).contains(&Code::UnknownMaterial));

    let mut piece = compiled(bookcase());
    piece.parts[0].thickness_axis = Axis::Y;
    assert!(codes(&validate(&[piece], &catalog)).contains(&Code::ThicknessAxis));

    let mut piece = compiled(bookcase());
    piece.parts[0].grain_axis = Some(Axis::X);
    assert!(codes(&validate(&[piece], &catalog)).contains(&Code::GrainAxis));
}

#[test]
fn reports_serialize_with_stable_codes() {
    let mut piece = compiled(bookcase());
    piece.parts[1].label = "A".to_string();
    let json = serde_json::to_value(validate(&[piece], &Catalog::builtin())).unwrap();
    assert_eq!(json["issues"][0]["code"], "DUPLICATE_LABEL");
    assert_eq!(json["issues"][0]["severity"], "error");
}
```

Add `serde_json.workspace = true` under `[dev-dependencies]` in `crates/joinwright-check/Cargo.toml` for the last test.

- [x] **Step 4: Run the tests to verify they fail**

Run: `cargo test -p joinwright-check --test structure`
Expected: compile errors, for example `unresolved import joinwright_check::validate`.

- [x] **Step 5: Write the report types**

`crates/joinwright-check/src/report.rs`:

```rust
//! What validation finds: issues with stable codes an AI client can act on.

use joinwright_core::piece::Piece;
use serde::Serialize;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Severity {
    Error,
    Warning,
}

/// Stable issue codes. Never rename one: clients match on them.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum Code {
    PartSize,
    DuplicateId,
    DuplicateLabel,
    MissingPart,
    SelfConnection,
    BandOnFace,
    UnknownMaterial,
    ThicknessMismatch,
    ThicknessAxis,
    GrainAxis,
    CutList,
    PanelExceedsSheet,
    Unconnected,
    Collision,
    HolesCollide,
    HolesMeet,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Issue {
    pub code: Code,
    pub severity: Severity,
    /// The name of the piece the issue is in.
    pub piece: String,
    /// The labels of the parts involved, if any.
    pub parts: Vec<String>,
    pub message: String,
}

impl Issue {
    pub(crate) fn error(code: Code, piece: &Piece, parts: &[&str], message: String) -> Issue {
        Issue {
            code,
            severity: Severity::Error,
            piece: piece.name.clone(),
            parts: parts.iter().map(|label| label.to_string()).collect(),
            message,
        }
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
pub struct Report {
    pub issues: Vec<Issue>,
}

impl Report {
    pub fn has_errors(&self) -> bool {
        self.issues.iter().any(|issue| issue.severity == Severity::Error)
    }

    /// The distinct codes in the report, sorted.
    pub fn codes(&self) -> Vec<Code> {
        let mut codes: Vec<Code> = self.issues.iter().map(|issue| issue.code).collect();
        codes.sort();
        codes.dedup();
        codes
    }
}
```

- [x] **Step 6: Write the structure checks**

`crates/joinwright-check/src/structure.rs`:

```rust
//! Checks that a piece is well formed before anything measures it: sane sizes, unique
//! ids and labels, real references, banding only on edges, the right thickness, and
//! grain across the face.

use crate::report::{Code, Issue};
use joinwright_core::catalog::Catalog;
use joinwright_core::geometry::Axis;
use joinwright_core::piece::Piece;
use joinwright_core::units::Length;
use std::collections::BTreeSet;

/// No coordinate may lie further than 100 m from the origin, so sizes never overflow.
const MAX_COORDINATE: Length = Length::mm(100_000);
/// No part may be longer than 10 m on any axis.
const MAX_EXTENT: Length = Length::mm(10_000);

pub(crate) fn check(piece: &Piece, catalog: &Catalog, out: &mut Vec<Issue>) {
    let mut ids = BTreeSet::new();
    let mut labels = BTreeSet::new();
    for part in &piece.parts {
        let label = part.label.as_str();
        if !ids.insert(part.id) {
            out.push(Issue::error(Code::DuplicateId, piece, &[label], format!("part id {} is used twice", part.id.0)));
        }
        if !labels.insert(label) {
            out.push(Issue::error(Code::DuplicateLabel, piece, &[label], format!("label {label} is used twice")));
        }
        let coordinates = [part.bounds.min, part.bounds.max];
        let sane = coordinates
            .iter()
            .all(|corner| Axis::ALL.iter().all(|&a| corner.get(a) >= -MAX_COORDINATE && corner.get(a) <= MAX_COORDINATE));
        if !sane {
            out.push(Issue::error(Code::PartSize, piece, &[label], format!("part {label} lies more than 100 m from the origin")));
            continue;
        }
        for axis in Axis::ALL {
            let extent = part.bounds.extent(axis);
            if extent <= Length::ZERO || extent > MAX_EXTENT {
                out.push(Issue::error(
                    Code::PartSize,
                    piece,
                    &[label],
                    format!("part {label} is {extent} mm along {axis:?}; it must be above 0 and at most 10000 mm"),
                ));
            }
        }
        for &direction in part.edge_banding.keys() {
            if !part.is_edge(direction) {
                out.push(Issue::error(
                    Code::BandOnFace,
                    piece,
                    &[label],
                    format!("part {label} has edge banding on a face ({direction:?}); only edges can be banded"),
                ));
            }
        }
        match catalog.material(&part.material) {
            None => out.push(Issue::error(
                Code::UnknownMaterial,
                piece,
                &[label],
                format!("part {label} uses unknown material {:?}", part.material.0),
            )),
            Some(material) if part.thickness() != material.thickness => out.push(Issue::error(
                Code::ThicknessMismatch,
                piece,
                &[label],
                format!("part {label} is {} mm thick, but {:?} is {} mm", part.thickness(), material.id.0, material.thickness),
            )),
            Some(_) => {}
        }
        let [a, b] = part.face_axes();
        if part.thickness() > part.bounds.extent(a) || part.thickness() > part.bounds.extent(b) {
            out.push(Issue::error(
                Code::ThicknessAxis,
                piece,
                &[label],
                format!("part {label}'s thickness axis is not its thinnest direction"),
            ));
        }
        if part.grain_axis == Some(part.thickness_axis) {
            out.push(Issue::error(
                Code::GrainAxis,
                piece,
                &[label],
                format!("part {label} has its grain running through its thickness"),
            ));
        }
    }
    for connection in &piece.connections {
        let (host, guest) = (piece.part(connection.host), piece.part(connection.guest));
        let known: Vec<&str> = [host, guest].iter().flatten().map(|p| p.label.as_str()).collect();
        if host.is_none() || guest.is_none() {
            out.push(Issue::error(
                Code::MissingPart,
                piece,
                &known,
                format!("connection {} refers to a part that does not exist", connection.id.0),
            ));
        } else if connection.host == connection.guest {
            out.push(Issue::error(
                Code::SelfConnection,
                piece,
                &known[..1],
                format!("connection {} joins a part to itself", connection.id.0),
            ));
        }
    }
}
```

- [x] **Step 7: Write `validate`**

`crates/joinwright-check/src/lib.rs`:

```rust
//! Validators: check compiled pieces against the catalog and report every problem.

mod report;
mod structure;

pub use report::{Code, Issue, Report, Severity};

use joinwright_core::catalog::Catalog;
use joinwright_core::piece::Piece;

/// Checks compiled pieces. Later checks measure parts, so they run only on pieces
/// whose structure is sound.
pub fn validate(pieces: &[Piece], catalog: &Catalog) -> Report {
    let mut issues = Vec::new();
    for piece in pieces {
        let before = issues.len();
        structure::check(piece, catalog, &mut issues);
        if issues.len() > before {
            continue;
        }
    }
    Report { issues }
}
```

The `continue` looks redundant now; Task 2 adds the checks after it.

- [x] **Step 8: Run the tests to verify they pass**

Run: `cargo test -p joinwright-check`
Expected: PASS, 5 tests.

Run: `cargo test --workspace`, `cargo clippy --workspace --all-targets -- -D warnings` and `cargo fmt --all -- --check`
Expected: all pass and clean (run `cargo fmt --all` first). If clippy flags the trailing `continue` as needless, replace the loop body with a plain call for now and restore the check in Task 2.

- [x] **Step 9: Commit**

```bash
git add Cargo.toml Cargo.lock crates/joinwright-check/
git commit -m "Add the check crate with structure checks"
```

---

### Task 2: Sheets and connectivity

**Files:**
- Create: `crates/joinwright-check/src/sheets.rs`
- Create: `crates/joinwright-check/src/connectivity.rs`
- Modify: `crates/joinwright-check/src/lib.rs`
- Test: `crates/joinwright-check/tests/placement.rs`

- [x] **Step 1: Write the failing tests**

`crates/joinwright-check/tests/placement.rs`:

```rust
mod common;

use common::{bookcase, codes, compiled};
use joinwright_check::{Code, validate};
use joinwright_core::catalog::Catalog;
use joinwright_core::material::MaterialId;
use joinwright_core::units::Length;

#[test]
fn a_side_taller_than_its_sheet_is_reported() {
    let mut params = bookcase();
    params.material = MaterialId::new("birch-ply-18");
    params.height = Length::mm(2600);
    let report = validate(&[compiled(params)], &Catalog::builtin());
    let sheet: Vec<_> = report.issues.iter().filter(|i| i.code == Code::PanelExceedsSheet).collect();
    assert_eq!(sheet.len(), 2, "{report:?}");
    assert_eq!(sheet[0].parts, vec!["A".to_string()]);
}

#[test]
fn a_part_joined_to_nothing_is_reported() {
    let mut piece = compiled(bookcase());
    let shelf = piece.part_by_label("H").unwrap().id;
    piece.connections.retain(|c| c.guest != shelf);
    let kept: Vec<_> = piece.connections.iter().map(|c| c.id).collect();
    for part in &mut piece.parts {
        part.features.retain(|f| kept.contains(&f.connection()));
    }
    let report = validate(&[piece], &Catalog::builtin());
    assert_eq!(codes(&report), vec![Code::Unconnected]);
    assert_eq!(report.issues[0].parts, vec!["H".to_string()]);
}
```

- [x] **Step 2: Run the tests to verify they fail**

Run: `cargo test -p joinwright-check --test placement`
Expected: both tests FAIL, because no sheet or connectivity checks exist yet.

- [x] **Step 3: Write the sheet check**

`crates/joinwright-check/src/sheets.rs`:

```rust
//! Every part must be cut from one sheet of its material. Grained parts keep their
//! length along the sheet's length; plain parts may turn.

use crate::report::{Code, Issue};
use joinwright_core::catalog::Catalog;
use joinwright_core::piece::Piece;
use joinwright_output::cutlist::cut_list;

pub(crate) fn check(piece: &Piece, catalog: &Catalog, out: &mut Vec<Issue>) {
    let rows = match cut_list(std::slice::from_ref(piece), catalog) {
        Ok(rows) => rows,
        Err(error) => {
            out.push(Issue::error(Code::CutList, piece, &[], error.to_string()));
            return;
        }
    };
    for row in rows {
        let Some(material) = catalog.material(&row.material) else { continue };
        let (sheet_length, sheet_width) = (material.sheet_length, material.sheet_width);
        let lengthwise = row.length <= sheet_length && row.width <= sheet_width;
        let turned = row.length <= sheet_width && row.width <= sheet_length;
        if !(lengthwise || (!row.grain && turned)) {
            out.push(Issue::error(
                Code::PanelExceedsSheet,
                piece,
                &[row.label.as_str()],
                format!(
                    "part {} is cut {} x {} mm, larger than the {} x {} mm sheet of {:?}",
                    row.label, row.length, row.width, sheet_length, sheet_width, material.id.0
                ),
            ));
        }
    }
}
```

- [x] **Step 4: Write the connectivity check**

`crates/joinwright-check/src/connectivity.rs`:

```rust
//! Every part must be joined, directly or through others, to the first part.

use crate::report::{Code, Issue};
use joinwright_core::piece::Piece;
use std::collections::BTreeSet;

pub(crate) fn check(piece: &Piece, out: &mut Vec<Issue>) {
    let Some(first) = piece.parts.first() else { return };
    let mut reached = BTreeSet::from([first.id]);
    loop {
        let before = reached.len();
        for c in &piece.connections {
            if reached.contains(&c.host) || reached.contains(&c.guest) {
                reached.insert(c.host);
                reached.insert(c.guest);
            }
        }
        if reached.len() == before {
            break;
        }
    }
    let loose: Vec<&str> = piece
        .parts
        .iter()
        .filter(|p| !reached.contains(&p.id))
        .map(|p| p.label.as_str())
        .collect();
    if !loose.is_empty() {
        out.push(Issue::error(
            Code::Unconnected,
            piece,
            &loose,
            format!("parts {} are not joined to part {}", loose.join(", "), first.label),
        ));
    }
}
```

- [x] **Step 5: Run them from `validate`**

In `crates/joinwright-check/src/lib.rs`, add `mod connectivity;` and `mod sheets;` (alphabetical) and run them after the structure check, only when it found nothing:

```rust
    for piece in pieces {
        let before = issues.len();
        structure::check(piece, catalog, &mut issues);
        if issues.len() > before {
            continue;
        }
        sheets::check(piece, catalog, &mut issues);
        connectivity::check(piece, &mut issues);
    }
```

- [x] **Step 6: Run the tests to verify they pass**

Run: `cargo test -p joinwright-check`
Expected: PASS, including both new tests and the earlier structure tests. The reference bookcase still has no issues.

Run: `cargo clippy --workspace --all-targets -- -D warnings` and `cargo fmt --all -- --check`
Expected: both clean.

- [x] **Step 7: Commit**

```bash
git add crates/joinwright-check/
git commit -m "Check sheet sizes and that every part is joined"
```

---

### Task 3: Collisions and holes

Two parts may share volume only where a panel sits in a groove cut for it by a connection between them. Within one part, holes from different connections must not run into each other, and two blind holes drilled toward each other from opposite faces must leave `min_material_behind_hole` between them. Holes from the same connection may meet on purpose: a cam bolt passes through its housing.

**Files:**
- Create: `crates/joinwright-check/src/collisions.rs`
- Create: `crates/joinwright-check/src/holes.rs`
- Modify: `crates/joinwright-check/src/lib.rs`
- Modify: `crates/joinwright-check/tests/placement.rs`

- [x] **Step 1: Write the failing tests**

Add to `crates/joinwright-check/tests/placement.rs` (merge the imports):

```rust
use joinwright_core::template::TopBottomStyle;

#[test]
fn overlapping_shelves_collide() {
    let mut params = bookcase();
    params.fixed_shelves = vec![Length::mm(1000), Length::mm(1005)];
    let report = validate(&[compiled(params)], &Catalog::builtin());
    let collision = report.issues.iter().find(|i| i.code == Code::Collision).expect("a collision");
    assert_eq!(collision.parts, vec!["F".to_string(), "G".to_string()]);
}

#[test]
fn a_shelf_pin_row_through_a_cam_housing_is_reported() {
    let mut params = bookcase();
    params.top_bottom = TopBottomStyle::OverSides;
    params.fixed_shelves.clear();
    params.adjustable_shelves = vec![Length::mm(60)];
    let report = validate(&[compiled(params)], &Catalog::builtin());
    let clash = report.issues.iter().find(|i| i.code == Code::HolesCollide).expect("holes collide");
    assert_eq!(clash.parts, vec!["A".to_string()]);
}
```

In the over-sides bookcase the bottom is the host, so a cam housing sits in each side at z 42 (18 plus the 24 mm setback), 15 mm wide and drilled 12 mm in from x 18. A shelf requested at 60 snaps to the lowest row, 52.5, so its pin holes sit at z 50, 5 mm wide and 10 deep. The two overlap from z 47.5 to 49.5.

I worked these numbers out by hand. Before relying on them, print the side's compiled features once. If the housing and the lowest pin row don't overlap as described, pick the shelf height that puts a pin hole into a cam housing and update the comment. The point of the test is that a pin row running into another connection's hole is caught, not these exact numbers. If the template refuses every such height, say so in the report and test `HolesCollide` by moving a hole in a compiled piece instead.

Add unit tests at the bottom of `crates/joinwright-check/src/holes.rs` (create the file with just these for now):

```rust
#[cfg(test)]
mod tests {
    use super::*;
    use joinwright_core::connection::ConnectionId;
    use joinwright_core::feature::HoleKind;
    use joinwright_core::geometry::{Direction, Vec3};

    fn hole(x: i64, direction: Direction, depth: i64) -> Hole {
        Hole {
            connection: ConnectionId(0),
            kind: HoleKind::DowelFace,
            entry: Vec3::mm(x, 100, 100),
            direction,
            diameter: Length::mm(8),
            depth: Length::mm(depth),
            through: false,
        }
    }

    #[test]
    fn holes_from_opposite_faces_meet_when_too_little_is_left() {
        let behind = Length::mm(4);
        assert!(meet(&hole(0, Direction::PosX, 8), &hole(18, Direction::NegX, 8), behind));
        assert!(!meet(&hole(0, Direction::PosX, 6), &hole(18, Direction::NegX, 6), behind));
        assert!(!meet(&hole(0, Direction::PosX, 8), &hole(0, Direction::PosX, 8), behind));
        let mut offset = hole(18, Direction::NegX, 8);
        offset.entry.y = Length::mm(120);
        assert!(!meet(&hole(0, Direction::PosX, 8), &offset, behind));
    }
}
```

- [x] **Step 2: Run the tests to verify they fail**

Run: `cargo test -p joinwright-check`
Expected: compile errors in `holes.rs` (`cannot find type Hole`), and once it compiles, the two placement tests fail.

- [x] **Step 3: Write the collision check**

`crates/joinwright-check/src/collisions.rs`:

```rust
//! Parts must not share volume, except a panel sitting in a groove cut for it.

use crate::report::{Code, Issue};
use joinwright_core::feature::Feature;
use joinwright_core::geometry::Aabb;
use joinwright_core::part::Part;
use joinwright_core::piece::Piece;

pub(crate) fn check(piece: &Piece, out: &mut Vec<Issue>) {
    for (i, a) in piece.parts.iter().enumerate() {
        for b in &piece.parts[i + 1..] {
            let Some(shared) = a.bounds.intersection(&b.bounds) else { continue };
            if !in_a_groove(piece, a, b, &shared) {
                out.push(Issue::error(
                    Code::Collision,
                    piece,
                    &[a.label.as_str(), b.label.as_str()],
                    format!("parts {} and {} overlap", a.label, b.label),
                ));
            }
        }
    }
}

/// True when the shared volume lies inside a groove in one of the parts, cut by a
/// connection between the two.
fn in_a_groove(piece: &Piece, a: &Part, b: &Part, shared: &Aabb) -> bool {
    let joins = |c: &&joinwright_core::connection::Connection| {
        (c.host == a.id && c.guest == b.id) || (c.host == b.id && c.guest == a.id)
    };
    let joined: Vec<_> = piece.connections.iter().filter(joins).map(|c| c.id).collect();
    [a, b].iter().any(|part| {
        part.features.iter().any(|f| match f {
            Feature::Groove(groove) => joined.contains(&groove.connection) && groove.region.contains(shared),
            Feature::Hole(_) => false,
        })
    })
}
```

- [x] **Step 4: Write the hole checks**

Add above the test module in `crates/joinwright-check/src/holes.rs`:

```rust
//! Holes in one part must not run into each other, and blind holes drilled toward
//! each other from opposite faces must leave enough material between them.

use crate::report::{Code, Issue};
use joinwright_core::catalog::Rules;
use joinwright_core::feature::{Feature, Hole};
use joinwright_core::geometry::Axis;
use joinwright_core::piece::Piece;
use joinwright_core::units::Length;

pub(crate) fn check(piece: &Piece, rules: &Rules, out: &mut Vec<Issue>) {
    for part in &piece.parts {
        let holes: Vec<&Hole> = part
            .features
            .iter()
            .filter_map(|f| match f {
                Feature::Hole(hole) => Some(hole),
                Feature::Groove(_) => None,
            })
            .collect();
        for (i, a) in holes.iter().enumerate() {
            for b in &holes[i + 1..] {
                if a.connection == b.connection {
                    continue;
                }
                let label = part.label.as_str();
                if a.envelope().overlaps(&b.envelope()) {
                    out.push(Issue::error(
                        Code::HolesCollide,
                        piece,
                        &[label],
                        format!("in part {label}, a {:?} hole runs into a {:?} hole", a.kind, b.kind),
                    ));
                } else if meet(a, b, rules.min_material_behind_hole) {
                    out.push(Issue::error(
                        Code::HolesMeet,
                        piece,
                        &[label],
                        format!(
                            "in part {label}, a {:?} hole and a {:?} hole drilled from opposite faces leave less than {} mm between them",
                            a.kind, b.kind, rules.min_material_behind_hole
                        ),
                    ));
                }
            }
        }
    }
}

/// Two blind holes on one line, drilled toward each other from opposite faces, whose
/// ends are closer than `behind`.
fn meet(a: &Hole, b: &Hole, behind: Length) -> bool {
    if a.through || b.through || a.direction != b.direction.opposite() {
        return false;
    }
    let axis = a.direction.axis();
    let (ea, eb) = (a.envelope(), b.envelope());
    let across = Axis::ALL
        .into_iter()
        .filter(|&other| other != axis)
        .all(|other| ea.min.get(other) < eb.max.get(other) && eb.min.get(other) < ea.max.get(other));
    if !across {
        return false;
    }
    let gap = if ea.max.get(axis) <= eb.min.get(axis) {
        eb.min.get(axis) - ea.max.get(axis)
    } else {
        ea.min.get(axis) - eb.max.get(axis)
    };
    gap < behind
}
```

- [x] **Step 5: Run them from `validate`**

In `crates/joinwright-check/src/lib.rs`, add `mod collisions;` and `mod holes;` (alphabetical) and, after the connectivity check:

```rust
        collisions::check(piece, &mut issues);
        holes::check(piece, &catalog.rules, &mut issues);
```

- [x] **Step 6: Run the tests to verify they pass**

Run: `cargo test -p joinwright-check`
Expected: PASS. The reference bookcase still has no issues: its back sits inside the grooves, and no two connections' holes meet.

Run: `cargo clippy --workspace --all-targets -- -D warnings` and `cargo fmt --all -- --check`
Expected: both clean.

- [x] **Step 7: Commit**

```bash
git add crates/joinwright-check/
git commit -m "Check part collisions and holes that run into each other"
```

---

### Task 4: Every accepted carcass validates

**Files:**
- Test: `crates/joinwright-check/tests/validate_props.rs`

- [x] **Step 1: Write the property test**

`crates/joinwright-check/tests/validate_props.rs`:

```rust
use joinwright_check::{Code, validate};
use joinwright_core::catalog::Catalog;
use joinwright_core::hardware::HardwareId;
use joinwright_core::material::{EdgeBandId, MaterialId};
use joinwright_core::piece::PieceId;
use joinwright_core::template::{BackStyle, CarcassParams, Connector, Template, TopBottomStyle};
use joinwright_core::units::Length;
use joinwright_joinery::compile;
use proptest::prelude::*;

const MATERIALS: [&str; 2] = ["melamine-white-18", "birch-ply-18"];

fn back(choice: u8) -> BackStyle {
    match choice {
        0 => BackStyle::Open,
        1 => BackStyle::Grooved { material: MaterialId::new("hdf-3") },
        2 => BackStyle::Grooved { material: MaterialId::new("birch-ply-18") },
        3 => BackStyle::Applied { material: MaterialId::new("hdf-3"), screw: HardwareId::new("screw-3.5x16") },
        _ => BackStyle::Applied { material: MaterialId::new("birch-ply-18"), screw: HardwareId::new("screw-4x30") },
    }
}

/// A height in the opening, `fraction` thousandths of the way between `low` and `high`
/// thousandths of it.
fn within(height: i64, low: i64, high: i64, fraction: i64) -> Length {
    let opening = Length::mm(height - 54).um();
    let at = low + (high - low) * fraction / 1000;
    Length::mm(18) + Length::from_um(opening * at / 1000)
}

proptest! {
    /// Every carcass the template accepts compiles and validates. The only issue a
    /// sound carcass may have is a part larger than its sheet, which depends on size.
    #[test]
    fn every_accepted_carcass_validates(
        width in 300i64..2400,
        height in 600i64..2400,
        depth in 150i64..700,
        material in 0usize..2,
        back_choice in 0u8..5,
        over_sides in any::<bool>(),
        confirmat in any::<bool>(),
        fixed in proptest::option::of(0i64..=1000),
        adjustable in proptest::option::of(0i64..=1000),
    ) {
        // Fixed shelves stay in the lower band and adjustable ones in the middle band,
        // so the generator never asks for two shelves in the same place.
        let params = CarcassParams {
            width: Length::mm(width),
            height: Length::mm(height),
            depth: Length::mm(depth),
            material: MaterialId::new(MATERIALS[material]),
            top_bottom: if over_sides { TopBottomStyle::OverSides } else { TopBottomStyle::BetweenSides },
            back: back(back_choice),
            connector: if confirmat {
                Connector::Confirmat { screw: HardwareId::new("confirmat-7x50") }
            } else {
                Connector::CamDowel { cam: HardwareId::new("cam-15"), dowel: HardwareId::new("dowel-8x30") }
            },
            front_edge_band: Some(EdgeBandId::new("pvc-2")),
            fixed_shelves: fixed.map(|f| vec![within(height, 150, 300, f)]).unwrap_or_default(),
            adjustable_shelves: adjustable.map(|f| vec![within(height, 450, 600, f)]).unwrap_or_default(),
            shelf_pin: HardwareId::new("shelf-pin-5"),
        };
        let catalog = Catalog::builtin();
        // The template is allowed to refuse a combination; only accepted ones must validate.
        let Ok(piece) = Template::Carcass(params).build(PieceId(0), "Prop", &catalog) else {
            return Err(TestCaseError::reject("the template refused these params"));
        };
        let piece = compile(&piece, &catalog).expect("an accepted carcass compiles");
        let report = validate(&[piece], &catalog);
        prop_assert!(
            report.issues.iter().all(|issue| issue.code == Code::PanelExceedsSheet),
            "unexpected issues: {:?}",
            report.issues
        );
    }
}
```

- [x] **Step 2: Run the property test**

Run: `cargo test -p joinwright-check --test validate_props`
Expected: PASS. If it fails, proptest prints the smallest failing input. Decide whether the template should reject that input (a real design problem the template misses), the validator is wrong, or the generator asks for something physically impossible. Fix the right one and say which in the commit. Never widen the allowed codes to make it pass.

Run: `cargo test --workspace`, `cargo clippy --workspace --all-targets -- -D warnings` and `cargo fmt --all -- --check`
Expected: all pass and clean.

- [x] **Step 3: Commit**

Delete any `*.proptest-regressions` file the run created, then:

```bash
git add crates/joinwright-check/
git commit -m "Check that every accepted carcass validates"
```

---

### Task 5: The command engine

**Files:**
- Modify: `Cargo.toml`
- Create: `crates/joinwright-engine/Cargo.toml`
- Create: `crates/joinwright-engine/src/lib.rs`
- Create: `crates/joinwright-engine/src/changes.rs`
- Test: `crates/joinwright-engine/tests/engine.rs`

- [x] **Step 1: Add the crate**

In the root `Cargo.toml`, add `"crates/joinwright-engine"` to `members` (alphabetical) and under `[workspace.dependencies]`:

```toml
joinwright-engine = { path = "crates/joinwright-engine" }
```

`crates/joinwright-engine/Cargo.toml`:

```toml
[package]
name = "joinwright-engine"
description = "The Joinwright command layer: every change rebuilt, compiled and validated"
version.workspace = true
edition.workspace = true
rust-version.workspace = true
license.workspace = true
repository.workspace = true
authors.workspace = true

[dependencies]
joinwright-check.workspace = true
joinwright-core.workspace = true
joinwright-joinery.workspace = true
joinwright-output.workspace = true
thiserror.workspace = true

[lints]
workspace = true
```

- [x] **Step 2: Write the failing tests**

`crates/joinwright-engine/tests/engine.rs`:

```rust
use joinwright_check::Code;
use joinwright_core::catalog::Catalog;
use joinwright_core::geometry::Vec3;
use joinwright_core::hardware::HardwareId;
use joinwright_core::material::{EdgeBandId, MaterialId};
use joinwright_core::piece::PieceId;
use joinwright_core::template::{BackStyle, CarcassParams, Connector, Template, TopBottomStyle};
use joinwright_core::units::Length;
use joinwright_engine::{ChangeKind, Command, Engine, Rejection};

fn bookcase() -> CarcassParams {
    CarcassParams {
        width: Length::mm(800),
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
        shelf_pin: HardwareId::new("shelf-pin-5"),
    }
}

fn add(params: CarcassParams) -> Command {
    Command::AddPiece { name: "Bookcase".to_string(), template: Template::Carcass(params) }
}

fn update(params: CarcassParams) -> Command {
    Command::UpdatePiece { piece: PieceId(0), template: Template::Carcass(params) }
}

fn with_bookcase() -> Engine {
    let mut engine = Engine::new(Catalog::builtin());
    engine.apply(add(bookcase())).unwrap();
    engine
}

#[test]
fn adding_a_piece_builds_compiles_and_reports_every_part() {
    let mut engine = Engine::new(Catalog::builtin());
    let applied = engine.apply(add(bookcase())).unwrap();
    assert_eq!((applied.revision, applied.added), (1, Some(PieceId(0))));
    let labels: Vec<&str> = applied.changes.iter().map(|c| c.label.as_str()).collect();
    assert_eq!(labels, ["A", "B", "C", "D", "E", "F", "G", "H"]);
    assert!(applied.changes.iter().all(|c| c.kind == ChangeKind::Added && c.piece == PieceId(0)));
    assert!(applied.warnings.is_empty());
    assert!(!engine.pieces()[0].part_by_label("A").unwrap().features.is_empty(), "pieces are compiled");
}

#[test]
fn moving_a_shelf_reports_only_that_shelf() {
    let mut engine = with_bookcase();
    let mut params = bookcase();
    params.fixed_shelves = vec![Length::mm(1064)];
    let applied = engine.apply(update(params)).unwrap();
    assert_eq!(applied.changes.len(), 1);
    assert_eq!(applied.changes[0].label, "F");
    assert_eq!(applied.changes[0].kind, ChangeKind::Moved { by: Vec3::mm(0, 0, 64) });
}

#[test]
fn widening_moves_the_right_side_and_resizes_the_panels() {
    let mut engine = with_bookcase();
    let mut params = bookcase();
    params.width = Length::mm(900);
    let applied = engine.apply(update(params)).unwrap();
    assert_eq!(applied.changes.len(), 7);
    let change = |label: &str| applied.changes.iter().find(|c| c.label == label).unwrap().kind.clone();
    assert_eq!(change("B"), ChangeKind::Moved { by: Vec3::mm(100, 0, 0) });
    assert_eq!(change("C"), ChangeKind::Resized { from: Vec3::mm(764, 300, 18), to: Vec3::mm(864, 300, 18) });
}

#[test]
fn a_rejected_change_leaves_everything_untouched() {
    let mut engine = with_bookcase();
    let project = engine.project().clone();
    let pieces = engine.pieces().to_vec();

    let mut overlapping = bookcase();
    overlapping.fixed_shelves = vec![Length::mm(1000), Length::mm(1005)];
    match engine.apply(update(overlapping)) {
        Err(Rejection::Invalid(report)) => assert!(report.codes().contains(&Code::Collision)),
        other => panic!("expected an invalid design, got {other:?}"),
    }

    let mut narrow = bookcase();
    narrow.width = Length::mm(100);
    assert!(matches!(engine.apply(update(narrow)), Err(Rejection::Template { .. })));

    assert_eq!(
        engine.apply(Command::RemovePiece { piece: PieceId(7) }),
        Err(Rejection::UnknownPiece(PieceId(7)))
    );

    assert_eq!(engine.revision(), 1);
    assert_eq!(engine.project(), &project);
    assert_eq!(engine.pieces(), pieces.as_slice());
}

#[test]
fn renaming_and_removing() {
    let mut engine = with_bookcase();
    let applied = engine.apply(Command::RenamePiece { piece: PieceId(0), name: "Hall".to_string() }).unwrap();
    assert!(applied.changes.is_empty());
    assert_eq!(engine.pieces()[0].name, "Hall");

    let applied = engine.apply(Command::RemovePiece { piece: PieceId(0) }).unwrap();
    assert_eq!(applied.changes.len(), 8);
    assert!(applied.changes.iter().all(|c| c.kind == ChangeKind::Removed));
    assert!(engine.pieces().is_empty());
}

#[test]
fn new_pieces_get_fresh_ids() {
    let mut engine = with_bookcase();
    let applied = engine.apply(add(bookcase())).unwrap();
    assert_eq!(applied.added, Some(PieceId(1)));
}
```

- [x] **Step 3: Run the tests to verify they fail**

Run: `cargo test -p joinwright-engine`
Expected: compile errors, for example `unresolved import joinwright_engine::Engine`.

- [x] **Step 4: Write the change summary**

`crates/joinwright-engine/src/changes.rs`:

```rust
//! What a change did to the parts, matched by piece and label: added, removed, moved
//! or resized.

use joinwright_core::geometry::{Aabb, Vec3};
use joinwright_core::piece::{Piece, PieceId};
use std::collections::BTreeMap;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ChangeKind {
    Added,
    Removed,
    Moved { by: Vec3 },
    Resized { from: Vec3, to: Vec3 },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Change {
    pub piece: PieceId,
    pub label: String,
    pub kind: ChangeKind,
}

type Index = BTreeMap<(PieceId, String), Aabb>;

fn index(pieces: &[Piece]) -> Index {
    pieces
        .iter()
        .flat_map(|piece| piece.parts.iter().map(move |part| ((piece.id, part.label.clone()), part.bounds)))
        .collect()
}

/// Every part that was added, removed, moved or resized, ordered by piece and label,
/// with removals last.
pub(crate) fn diff(before: &[Piece], after: &[Piece]) -> Vec<Change> {
    let (old, new) = (index(before), index(after));
    let mut changes = Vec::new();
    for ((piece, label), bounds) in &new {
        let kind = match old.get(&(*piece, label.clone())) {
            None => Some(ChangeKind::Added),
            Some(was) if was.size() != bounds.size() => Some(ChangeKind::Resized { from: was.size(), to: bounds.size() }),
            Some(was) if was.min != bounds.min => Some(ChangeKind::Moved { by: bounds.min - was.min }),
            Some(_) => None,
        };
        if let Some(kind) = kind {
            changes.push(Change { piece: *piece, label: label.clone(), kind });
        }
    }
    for (piece, label) in old.keys() {
        if !new.contains_key(&(*piece, label.clone())) {
            changes.push(Change { piece: *piece, label: label.clone(), kind: ChangeKind::Removed });
        }
    }
    changes
}
```

- [x] **Step 5: Write the engine**

`crates/joinwright-engine/src/lib.rs`:

```rust
//! The command layer. Every change is applied to a copy of the project, every piece is
//! rebuilt from its template, compiled and validated, and only a fully valid result is
//! kept. A rejected change leaves the design untouched.

mod changes;

pub use changes::{Change, ChangeKind};

use joinwright_check::{Issue, Report, validate};
use joinwright_core::catalog::Catalog;
use joinwright_core::piece::{Piece, PieceId};
use joinwright_core::project::{PieceSpec, Project};
use joinwright_core::template::{Template, TemplateError};
use joinwright_joinery::{JoineryError, compile};
use thiserror::Error;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Command {
    AddPiece { name: String, template: Template },
    UpdatePiece { piece: PieceId, template: Template },
    RenamePiece { piece: PieceId, name: String },
    RemovePiece { piece: PieceId },
}

/// What a kept change did.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Applied {
    pub revision: u64,
    /// The id given to a piece this change added.
    pub added: Option<PieceId>,
    pub changes: Vec<Change>,
    /// Issues that don't block the change.
    pub warnings: Vec<Issue>,
}

#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum Rejection {
    #[error("there is no piece {}", .0 .0)]
    UnknownPiece(PieceId),
    #[error("the project was designed with catalog {project}, but catalog {loaded} is loaded")]
    CatalogMismatch { project: String, loaded: String },
    #[error("piece {piece:?}: {source}")]
    Template {
        piece: String,
        #[source]
        source: TemplateError,
    },
    #[error("piece {piece:?}: {source}")]
    Joinery {
        piece: String,
        #[source]
        source: JoineryError,
    },
    #[error("the design has {} problem(s)", .0.issues.len())]
    Invalid(Report),
    #[error("there is nothing to undo")]
    NothingToUndo,
    #[error("there is nothing to redo")]
    NothingToRedo,
}

#[derive(Debug)]
pub struct Engine {
    catalog: Catalog,
    project: Project,
    pieces: Vec<Piece>,
    revision: u64,
    undo: Vec<Project>,
    redo: Vec<Project>,
}

impl Engine {
    /// An engine with an empty project.
    pub fn new(catalog: Catalog) -> Engine {
        let project = Project::new(&catalog);
        Engine { catalog, project, pieces: Vec::new(), revision: 0, undo: Vec::new(), redo: Vec::new() }
    }

    pub fn catalog(&self) -> &Catalog {
        &self.catalog
    }

    pub fn project(&self) -> &Project {
        &self.project
    }

    /// The current pieces, built and compiled. Outputs must read these, never stale copies.
    pub fn pieces(&self) -> &[Piece] {
        &self.pieces
    }

    /// Goes up by one for every kept change, undo and redo.
    pub fn revision(&self) -> u64 {
        self.revision
    }

    /// Applies a change, or rejects it and leaves everything as it was.
    pub fn apply(&mut self, command: Command) -> Result<Applied, Rejection> {
        let mut next = self.project.clone();
        let added = edit(&mut next, command)?;
        let (pieces, report) = evaluate(&next, &self.catalog)?;
        let previous = std::mem::replace(&mut self.project, next);
        self.undo.push(previous);
        self.redo.clear();
        Ok(self.replace(pieces, report, added))
    }

    fn replace(&mut self, pieces: Vec<Piece>, report: Report, added: Option<PieceId>) -> Applied {
        let changes = changes::diff(&self.pieces, &pieces);
        self.pieces = pieces;
        self.revision += 1;
        Applied { revision: self.revision, added, changes, warnings: report.issues }
    }
}

fn edit(project: &mut Project, command: Command) -> Result<Option<PieceId>, Rejection> {
    match command {
        Command::AddPiece { name, template } => {
            let id = PieceId(project.pieces.iter().map(|p| p.id.0 + 1).max().unwrap_or(0));
            project.pieces.push(PieceSpec { id, name, template });
            Ok(Some(id))
        }
        Command::UpdatePiece { piece, template } => {
            spec(project, piece)?.template = template;
            Ok(None)
        }
        Command::RenamePiece { piece, name } => {
            spec(project, piece)?.name = name;
            Ok(None)
        }
        Command::RemovePiece { piece } => {
            let before = project.pieces.len();
            project.pieces.retain(|s| s.id != piece);
            if project.pieces.len() == before {
                return Err(Rejection::UnknownPiece(piece));
            }
            Ok(None)
        }
    }
}

fn spec(project: &mut Project, id: PieceId) -> Result<&mut PieceSpec, Rejection> {
    project.pieces.iter_mut().find(|s| s.id == id).ok_or(Rejection::UnknownPiece(id))
}

/// Builds, compiles and validates every piece. Any error rejects the whole project.
fn evaluate(project: &Project, catalog: &Catalog) -> Result<(Vec<Piece>, Report), Rejection> {
    let mut pieces = Vec::new();
    for spec in &project.pieces {
        let built = spec
            .template
            .build(spec.id, &spec.name, catalog)
            .map_err(|source| Rejection::Template { piece: spec.name.clone(), source })?;
        let compiled = compile(&built, catalog).map_err(|source| Rejection::Joinery { piece: spec.name.clone(), source })?;
        pieces.push(compiled);
    }
    let report = validate(&pieces, catalog);
    if report.has_errors() {
        return Err(Rejection::Invalid(report));
    }
    Ok((pieces, report))
}
```

If clippy reports `result_large_err` for `Rejection`, box the large sources (`Box<JoineryError>`, `Box<TemplateError>`) and adjust the tests' patterns, and say so in the report.

- [x] **Step 6: Run the tests to verify they pass**

Run: `cargo test -p joinwright-engine`
Expected: PASS, 6 tests.

Run: `cargo test --workspace`, `cargo clippy --workspace --all-targets -- -D warnings` and `cargo fmt --all -- --check`
Expected: all pass and clean.

- [x] **Step 7: Commit**

```bash
git add Cargo.toml Cargo.lock crates/joinwright-engine/
git commit -m "Add the command engine"
```

---

### Task 6: Undo, redo, loading and outputs

The engine keeps whole projects on its undo stacks. A project is small (decisions only), so this is simple and exact. Undo and redo re-evaluate the restored project; it was valid when it was kept, so failure there is a bug, and the engine says so instead of panicking. Loading a project file goes through the same evaluation, so a file that was edited by hand into an invalid design is rejected with the same issues. Outputs are read from the engine's compiled pieces only.

**Files:**
- Modify: `crates/joinwright-engine/src/lib.rs`
- Modify: `crates/joinwright-engine/tests/engine.rs`

- [x] **Step 1: Write the failing tests**

Add to `crates/joinwright-engine/tests/engine.rs` (merge the imports):

```rust
use joinwright_core::project::Project;

#[test]
fn undo_and_redo_walk_the_history() {
    let mut engine = with_bookcase();
    let mut params = bookcase();
    params.width = Length::mm(900);
    engine.apply(update(params)).unwrap();
    let wide = engine.pieces().to_vec();

    let undone = engine.undo().unwrap();
    assert_eq!(undone.revision, 3);
    assert_eq!(undone.changes.len(), 7, "undo reports what it changed back");
    assert_eq!(engine.pieces()[0].part_by_label("C").unwrap().bounds.size(), Vec3::mm(764, 300, 18));

    engine.undo().unwrap();
    assert!(engine.pieces().is_empty());
    assert_eq!(engine.undo(), Err(Rejection::NothingToUndo));

    engine.redo().unwrap();
    engine.redo().unwrap();
    assert_eq!(engine.pieces(), wide.as_slice());
    assert_eq!(engine.redo(), Err(Rejection::NothingToRedo));
}

#[test]
fn a_new_change_clears_redo_and_a_rejection_keeps_it() {
    let mut engine = with_bookcase();
    engine.undo().unwrap();

    let mut narrow = bookcase();
    narrow.width = Length::mm(100);
    assert!(engine.apply(add(narrow)).is_err());
    assert!(engine.redo().is_ok(), "a rejected change leaves redo alone");

    engine.undo().unwrap();
    engine.apply(add(bookcase())).unwrap();
    assert_eq!(engine.redo(), Err(Rejection::NothingToRedo));
}

#[test]
fn loading_a_project_evaluates_it_and_starts_a_fresh_history() {
    let engine = with_bookcase();
    let json = engine.project().to_json();

    let mut loaded = Engine::new(Catalog::builtin());
    let applied = loaded.load(Project::from_json(&json).unwrap()).unwrap();
    assert_eq!(applied.changes.len(), 8);
    assert_eq!(loaded.pieces(), engine.pieces());
    assert_eq!(loaded.undo(), Err(Rejection::NothingToUndo));
}

#[test]
fn loading_rejects_an_invalid_or_mismatched_project() {
    let mut engine = with_bookcase();
    let before = engine.pieces().to_vec();

    let mut overlapping = Engine::new(Catalog::builtin()).project().clone();
    let mut params = bookcase();
    params.fixed_shelves = vec![Length::mm(1000), Length::mm(1005)];
    overlapping.pieces.push(joinwright_core::project::PieceSpec {
        id: PieceId(0),
        name: "Bookcase".to_string(),
        template: Template::Carcass(params),
    });
    assert!(matches!(engine.load(overlapping), Err(Rejection::Invalid(_))));

    let mut other = engine.project().clone();
    other.catalog_version = "1999.1.0".to_string();
    assert!(matches!(engine.load(other), Err(Rejection::CatalogMismatch { .. })));

    let mut twice = engine.project().clone();
    twice.pieces.push(twice.pieces[0].clone());
    assert_eq!(engine.load(twice), Err(Rejection::DuplicatePieceId(PieceId(0))));

    assert_eq!(engine.pieces(), before.as_slice());
}

#[test]
fn outputs_come_from_the_compiled_pieces() {
    let engine = with_bookcase();
    let cuts = engine.cut_list().unwrap();
    assert_eq!(cuts.len(), 8);
    let hardware = engine.hardware_list().unwrap();
    let count = |id: &str| hardware.iter().find(|row| row.hardware.0 == id).map(|row| row.quantity);
    assert!(count("cam-15").is_some_and(|n| n > 0));
    assert!(count("shelf-pin-5").is_some_and(|n| n > 0));
}
```

- [x] **Step 2: Run the tests to verify they fail**

Run: `cargo test -p joinwright-engine`
Expected: compile errors, for example `no method named undo found for struct Engine`.

- [x] **Step 3: Add undo, redo, load and the outputs**

Add the two new rejections to `Rejection` in `crates/joinwright-engine/src/lib.rs`, after `CatalogMismatch`:

```rust
    #[error("two pieces share id {}", .0 .0)]
    DuplicatePieceId(PieceId),
    #[error("the saved design no longer passes its checks: {0}")]
    HistoryInvalid(String),
```

Add these methods to `impl Engine`:

```rust
    /// Steps back to the design before the last kept change.
    pub fn undo(&mut self) -> Result<Applied, Rejection> {
        let previous = self.undo.pop().ok_or(Rejection::NothingToUndo)?;
        self.restore(previous, Direction::Back)
    }

    /// Steps forward again after an undo.
    pub fn redo(&mut self) -> Result<Applied, Rejection> {
        let next = self.redo.pop().ok_or(Rejection::NothingToRedo)?;
        self.restore(next, Direction::Forward)
    }

    fn restore(&mut self, project: Project, direction: Direction) -> Result<Applied, Rejection> {
        let (pieces, report) = match evaluate(&project, &self.catalog) {
            Ok(result) => result,
            Err(rejection) => {
                // Put the entry back so the history stays as it was.
                match direction {
                    Direction::Back => self.undo.push(project),
                    Direction::Forward => self.redo.push(project),
                }
                return Err(Rejection::HistoryInvalid(rejection.to_string()));
            }
        };
        let current = std::mem::replace(&mut self.project, project);
        match direction {
            Direction::Back => self.redo.push(current),
            Direction::Forward => self.undo.push(current),
        }
        Ok(self.replace(pieces, report, None))
    }

    /// Replaces the whole design with a loaded project and clears the history.
    pub fn load(&mut self, project: Project) -> Result<Applied, Rejection> {
        if project.catalog_version != self.catalog.version {
            return Err(Rejection::CatalogMismatch {
                project: project.catalog_version,
                loaded: self.catalog.version.clone(),
            });
        }
        let mut seen = std::collections::BTreeSet::new();
        if let Some(spec) = project.pieces.iter().find(|spec| !seen.insert(spec.id)) {
            return Err(Rejection::DuplicatePieceId(spec.id));
        }
        let (pieces, report) = evaluate(&project, &self.catalog)?;
        self.project = project;
        self.undo.clear();
        self.redo.clear();
        Ok(self.replace(pieces, report, None))
    }

    pub fn cut_list(&self) -> Result<Vec<CutListRow>, CutListError> {
        cut_list(&self.pieces, &self.catalog)
    }

    pub fn hardware_list(&self) -> Result<Vec<HardwareRow>, HardwareListError> {
        hardware_list(&self.pieces, &self.catalog)
    }
```

and, outside the impl:

```rust
#[derive(Clone, Copy)]
enum Direction {
    Back,
    Forward,
}
```

with the imports:

```rust
use joinwright_output::cutlist::{CutListError, CutListRow, cut_list};
use joinwright_output::hardware::{HardwareListError, HardwareRow, hardware_list};
```

Check `hardware_list`'s real signature in `crates/joinwright-output/src/hardware.rs` and match it; if it takes other arguments, pass what it needs from the engine.

A loaded project's next piece id comes from the loaded pieces, so `AddPiece` after a load still gets a fresh id.

- [x] **Step 4: Run the tests to verify they pass**

Run: `cargo test -p joinwright-engine`
Expected: PASS, 11 tests.

Run: `cargo test --workspace`, `cargo clippy --workspace --all-targets -- -D warnings` and `cargo fmt --all -- --check`
Expected: all pass and clean.

- [x] **Step 5: Commit**

```bash
git add crates/joinwright-engine/
git commit -m "Add undo, redo, loading and outputs to the engine"
```

---

### Task 7: Docs

**Files:**
- Modify: `README.md`
- Modify: `docs/plans/2026-11-29-phase-1-roadmap.md`
- Modify: `docs/plans/2026-12-15-phase-1b2-validators-engine.md`

- [x] **Step 1: Update the docs**

- README status: add a short paragraph in my voice saying plan 1B2 adds validators with stable issue codes and a command engine where every change is rebuilt, compiled and checked, with undo and redo, and rejected changes leave the design untouched. The next step is the MCP server.
- Roadmap progress line: "plans 1A, 1B1 and 1B2 are done". Move any 1B2 notes that were handled out of "Notes for later plans"; keep the ones that weren't (hole edge distance, stale features, and anything else not covered here) and say they move to a later plan.
- Tick every checkbox in this plan.

No em or en dashes anywhere.

- [x] **Step 2: Run everything**

Run: `cargo test --workspace`, `cargo clippy --workspace --all-targets -- -D warnings` and `cargo fmt --all -- --check`
Expected: all pass and clean.

- [x] **Step 3: Commit**

```bash
git add README.md docs/
git commit -m "Update the docs for plan 1B2"
```

---

## What this plan leaves for later

- **Hole edge distance.** Holes closer to an edge than `min_hole_edge_distance` need care: the 32 mm setback rules already keep connector holes clear, so this waits until free-form parts arrive.
- **Stale features.** The engine always compiles fresh, so a stale piece can't reach an output through it. A check that saved features match a fresh compile only matters once pieces can be stored compiled.
- **Shelf sag and other warnings.** `Severity::Warning` is ready for them.
