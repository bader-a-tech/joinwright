# Phase 1B1: joinery and the hardware list

> Work through the tasks in order. Each step is a checkbox; I tick it when it's done. Every task ends with a commit.

**Goal:** Every connection of a carcass becomes exact holes and grooves on the right parts, and the drilled holes give a counted hardware list.

**Architecture:** Machining features (`Hole`, `Groove`) join the core model and live on each `Part`. A new crate, `joinwright-joinery`, derives them from the parts' boxes: a joint frame says where a guest's edge meets a host's face, connector stations sit on the 32 mm grid along that joint, and one function per joint type drills the holes. `compile` runs every connection of a piece and returns the piece with its features. `joinwright-output` counts fittings from the holes.

**Tech stack:** Rust 2024 edition, `serde`, `thiserror`, `proptest`. No new external dependencies.

**Conventions used throughout:**

- Everything from plan 1A still holds: lengths are `Length` (whole micrometers, JSON millimeter strings), the piece frame is X left to right, Y front to back (front at 0), Z up.
- A connection's **host** is the part whose face receives the joint; the **guest** is the part whose edge meets that face. The grooved back is the guest of its frame parts; an applied back is the host of its screws.
- Features are derived, never stored in the project file. `compile` replaces every part's features, so compiling twice gives the same piece.
- Hole positions are the center of the hole where the drill enters the board. A hole's `direction` is the way the drill travels, into the board.
- Write files with the editor tools, not PowerShell `Set-Content` or `Out-File`, which add a byte order mark.
- Commit messages are short and in my voice. No co-author lines.

**Reference bookcase** (the same one as plan 1A): 800 x 2000 x 300, 18 mm melamine, top and bottom between the sides, 3 mm grooved back, cam and dowel connectors, a fixed shelf at 1000 and adjustable shelves snapped to 404.5 and 1492.5. Parts: A and B sides, C bottom, D top, E back, F fixed shelf, G and H adjustable shelves. Connections, in order: 0 A to C, 1 A to D, 2 B to C, 3 B to D (cams), 4 to 7 A, B, C, D to E (grooves), 8 A to F, 9 B to F (cams), 10 A to G, 11 B to G, 12 A to H, 13 B to H (shelf pins).

The numbers the tests pin, worked out by hand from the built-in catalog:

- **Stations** start 37 from the front, step on the 32 mm grid, keep 37 clear of the back end, and no gap exceeds 288 (nine pitches, the largest multiple of 32 within the 300 mm limit). A 300 deep joint gets stations at 37 and 261; a 286 deep shelf at 37 and 229.
- **Cam and dowel** (side A, bottom C): bolt holes in the side at x 18, y 37 and 261, z 9 (5 mm, 11 deep); bolt edge holes into the bottom (8 mm, 24 deep); cam housings 24 mm in from the side at x 42, on the bottom's top face z 18, drilled down (15 mm, 12 deep); dowels one pitch inward at y 69 and 229 (8 mm, 12 deep in the side, 19 in the bottom).
- **Housings go on the face that looks toward the middle of the piece:** the bottom's top face, the top's underside, and the underside of the fixed shelf (its center, 1009, is above the piece center, 1000).
- **Grooves:** side A gets x 10 to 18, y 286 to 290, z 10 to 1990, which is 8 deep and 4 wide.
- **Shelf pins:** at the row a shelf rests on, front and back columns at y 37 and 229. Shelf G sits at 404.5, so its pin holes are at z 402 (5 mm, 10 deep).
- **Hardware:** 12 cams, 12 dowels and 8 shelf pins.

---

## File structure

```
Cargo.toml                                        add the joinery crate to the workspace
crates/joinwright-core/
  src/feature.rs                                  Hole, HoleKind, Groove, Feature
  src/geometry.rs                                 add Vec3::moved and Aabb::intersection
  src/part.rs                                     add Part::features
  src/template/carcass.rs                         new parts start with no features
  src/piece.rs                                    test helper builds parts with no features
  src/lib.rs                                      pub mod feature
crates/joinwright-joinery/
  Cargo.toml
  src/lib.rs                                      compile, JoineryError, Placed, drilling helpers
  src/frame.rs                                    JointFrame, edge_to_face, facing
  src/stations.rs                                 stations and dowels on the 32 mm grid
  src/connectors.rs                               cam and dowel, confirmat, back screws
  src/panels.rs                                   back grooves, shelf pins
  tests/common/mod.rs                             shared test helpers
  tests/frame.rs
  tests/connectors.rs
  tests/panels.rs
  tests/compile.rs
  tests/compile_props.rs
crates/joinwright-output/
  Cargo.toml                                      dev-dependency on the joinery crate
  src/hardware.rs                                 hardware list and CSV
  src/cutlist.rs                                  csv_field shared with the hardware list
  src/lib.rs                                      pub mod hardware
  tests/hardware.rs
```

---

### Task 1: Machining features in the core model

**Files:**
- Create: `crates/joinwright-core/src/feature.rs`
- Modify: `crates/joinwright-core/src/geometry.rs`
- Modify: `crates/joinwright-core/src/part.rs`
- Modify: `crates/joinwright-core/src/template/carcass.rs`
- Modify: `crates/joinwright-core/src/piece.rs`
- Modify: `crates/joinwright-core/src/lib.rs`

- [ ] **Step 1: Write the failing tests**

Add to `crates/joinwright-core/src/lib.rs`, in alphabetical order:

```rust
pub mod feature;
```

Add these tests to the test module in `crates/joinwright-core/src/geometry.rs`:

```rust
    #[test]
    fn moved_goes_along_a_direction() {
        let p = Vec3::mm(18, 37, 9);
        assert_eq!(p.moved(Direction::PosX, Length::mm(24)), Vec3::mm(42, 37, 9));
        assert_eq!(p.moved(Direction::NegZ, Length::mm(9)), Vec3::mm(18, 37, 0));
    }

    #[test]
    fn intersection_is_the_shared_volume() {
        let side = bx((0, 0, 0), (18, 300, 2000));
        let envelope = bx((10, 286, 10), (790, 290, 1990));
        assert_eq!(side.intersection(&envelope), Some(bx((10, 286, 10), (18, 290, 1990))));
        let shelf = bx((18, 0, 1000), (782, 286, 1018));
        assert_eq!(shelf.intersection(&envelope), None);
    }
```

Create `crates/joinwright-core/src/feature.rs` with its tests:

```rust
#[cfg(test)]
mod tests {
    use super::*;

    fn bolt() -> Hole {
        Hole {
            connection: ConnectionId(0),
            kind: HoleKind::CamBoltFace,
            entry: Vec3::mm(18, 37, 9),
            direction: Direction::NegX,
            diameter: Length::mm(5),
            depth: Length::mm(11),
            through: false,
        }
    }

    #[test]
    fn a_hole_ends_one_depth_along_its_direction() {
        assert_eq!(bolt().end(), Vec3::mm(7, 37, 9));
    }

    #[test]
    fn a_hole_envelope_spans_its_depth_and_diameter() {
        assert_eq!(
            bolt().envelope(),
            Aabb::from_corners(
                Vec3::new(Length::mm(7), Length::tenth_mm(345), Length::tenth_mm(65)),
                Vec3::new(Length::mm(18), Length::tenth_mm(395), Length::tenth_mm(115)),
            )
        );
    }

    #[test]
    fn features_serialize_with_a_feature_tag() {
        let json = serde_json::to_value(Feature::Hole(bolt())).unwrap();
        assert_eq!(json["feature"], "hole");
        assert_eq!(json["kind"], "cam_bolt_face");
        assert_eq!(json["direction"], "neg_x");
        let back: Feature = serde_json::from_value(json).unwrap();
        assert_eq!(back, Feature::Hole(bolt()));
        assert_eq!(back.connection(), ConnectionId(0));
    }

    #[test]
    fn features_reject_unknown_keys() {
        let mut json = serde_json::to_value(Feature::Hole(bolt())).unwrap();
        json["dept"] = serde_json::json!("11");
        assert!(serde_json::from_value::<Feature>(json).is_err());
    }
}
```

- [ ] **Step 2: Run the tests to verify they fail**

Run: `cargo test -p joinwright-core -- feature moved intersection`
Expected: compile errors, for example `cannot find type Hole in this scope` and `no method named moved`.

- [ ] **Step 3: Add the geometry helpers**

In `crates/joinwright-core/src/geometry.rs`, add to `impl Vec3`:

```rust
    /// This point moved `by` along `direction`.
    pub fn moved(self, direction: Direction, by: Length) -> Vec3 {
        let axis = direction.axis();
        let delta = if direction.is_positive() { by } else { -by };
        self.with(axis, self.get(axis) + delta)
    }
```

and add to `impl Aabb`:

```rust
    /// The volume two boxes share, or `None` when they don't overlap.
    pub fn intersection(&self, other: &Aabb) -> Option<Aabb> {
        if !self.overlaps(other) {
            return None;
        }
        Some(Aabb::from_corners(
            Vec3::new(
                self.min.x.max(other.min.x),
                self.min.y.max(other.min.y),
                self.min.z.max(other.min.z),
            ),
            Vec3::new(
                self.max.x.min(other.max.x),
                self.max.y.min(other.max.y),
                self.max.z.min(other.max.z),
            ),
        ))
    }
```

- [ ] **Step 4: Write the feature types**

Add above the test module in `crates/joinwright-core/src/feature.rs`:

```rust
//! Machining features: the holes and grooves joinery places on parts, in the piece frame.

use crate::connection::ConnectionId;
use crate::geometry::{Aabb, Axis, Direction, Vec3};
use crate::units::Length;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum HoleKind {
    /// The large bore in the guest's face that holds a cam.
    CamHousing,
    /// The hole in the host's face that a cam bolt screws into.
    CamBoltFace,
    /// The hole in the guest's edge that a cam bolt passes through.
    CamBoltEdge,
    DowelFace,
    DowelEdge,
    /// The hole right through the host for a confirmat screw.
    ConfirmatClearance,
    /// The pilot hole in the guest's edge for a confirmat screw.
    ConfirmatPilot,
    ShelfPin,
    /// The hole right through a back panel for a screw.
    ScrewClearance,
    /// The pilot hole in a frame part's edge for a back screw.
    ScrewPilot,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Hole {
    pub connection: ConnectionId,
    pub kind: HoleKind,
    /// Center of the hole where the drill enters the board.
    pub entry: Vec3,
    /// The way the drill travels, into the board.
    pub direction: Direction,
    pub diameter: Length,
    pub depth: Length,
    /// True when the hole goes right through the board.
    pub through: bool,
}

impl Hole {
    /// The center of the hole's bottom, or its exit point for a through hole.
    pub fn end(&self) -> Vec3 {
        self.entry.moved(self.direction, self.depth)
    }

    /// The box the hole occupies: its depth along the drilling axis and its diameter across.
    pub fn envelope(&self) -> Aabb {
        let axis = self.direction.axis();
        let radius = self.diameter / 2;
        let (mut low, mut high) = (self.entry, self.end());
        for other in Axis::ALL {
            if other != axis {
                low = low.with(other, low.get(other) - radius);
                high = high.with(other, high.get(other) + radius);
            }
        }
        Aabb::from_corners(low, high)
    }
}

/// Material removed along a part, such as the groove a back panel slides into.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Groove {
    pub connection: ConnectionId,
    pub region: Aabb,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "feature", rename_all = "snake_case")]
pub enum Feature {
    Hole(Hole),
    Groove(Groove),
}

impl Feature {
    /// The connection that made this feature.
    pub fn connection(&self) -> ConnectionId {
        match self {
            Feature::Hole(hole) => hole.connection,
            Feature::Groove(groove) => groove.connection,
        }
    }
}
```

- [ ] **Step 5: Give parts their features**

In `crates/joinwright-core/src/part.rs`, add `use crate::feature::Feature;` and this field at the end of `Part`:

```rust
    /// Holes and grooves placed by joinery. They are derived, so project files never
    /// store them, and compiling a piece replaces them.
    #[serde(default)]
    pub features: Vec<Feature>,
```

Then add `features: Vec::new(),` to every `Part { ... }` literal in the workspace. Find them with a search for `Part {` under `crates/`. At the time of writing they are in `Builder::panel` in `crates/joinwright-core/src/template/carcass.rs` and in the `part(...)` test helper in `crates/joinwright-core/src/piece.rs`.

- [ ] **Step 6: Run the tests to verify they pass**

Run: `cargo test --workspace`
Expected: PASS. The 6 new tests pass and every earlier test still passes, including the reference cut list.

Run: `cargo clippy --workspace --all-targets -- -D warnings` and `cargo fmt --all -- --check`
Expected: both clean (run `cargo fmt --all` first if the check lists files).

- [ ] **Step 7: Commit**

```bash
git add crates/joinwright-core/
git commit -m "Add holes and grooves to the core model"
```

---

### Task 2: The joinery crate and joint frames

A joint frame describes where two parts meet: which host face, which way is into the host, which axis the joint runs along, and where the guest sits. Every joint type below places its features in a frame.

**Files:**
- Modify: `Cargo.toml`
- Create: `crates/joinwright-joinery/Cargo.toml`
- Create: `crates/joinwright-joinery/src/lib.rs`
- Create: `crates/joinwright-joinery/src/frame.rs`
- Create: `crates/joinwright-joinery/tests/common/mod.rs`
- Test: `crates/joinwright-joinery/tests/frame.rs`

- [ ] **Step 1: Add the crate to the workspace**

In the root `Cargo.toml`, add `"crates/joinwright-joinery"` to `members` (keep the list alphabetical) and add this line under `[workspace.dependencies]`:

```toml
joinwright-joinery = { path = "crates/joinwright-joinery" }
```

`crates/joinwright-joinery/Cargo.toml`:

```toml
[package]
name = "joinwright-joinery"
description = "Turns Joinwright connections into exact holes and grooves"
version.workspace = true
edition.workspace = true
rust-version.workspace = true
license.workspace = true
repository.workspace = true
authors.workspace = true

[dependencies]
joinwright-core.workspace = true
thiserror.workspace = true

[dev-dependencies]
proptest.workspace = true

[lints]
workspace = true
```

`crates/joinwright-joinery/src/lib.rs`:

```rust
//! Joinery: turns each connection of a piece into exact holes and grooves.

mod frame;

pub use frame::{FrameError, JointFrame, edge_to_face, facing};
```

- [ ] **Step 2: Write the shared test helpers**

`crates/joinwright-joinery/tests/common/mod.rs`:

```rust
#![allow(dead_code)]

use joinwright_core::catalog::Catalog;
use joinwright_core::geometry::Vec3;
use joinwright_core::hardware::HardwareId;
use joinwright_core::material::{EdgeBandId, MaterialId};
use joinwright_core::part::Part;
use joinwright_core::piece::{Piece, PieceId};
use joinwright_core::template::{BackStyle, CarcassParams, Connector, Template, TopBottomStyle};
use joinwright_core::units::Length;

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

/// The reference bookcase with a 3 mm back screwed over the rear instead of grooved.
pub fn applied_back() -> CarcassParams {
    let mut params = bookcase();
    params.back = BackStyle::Applied {
        material: MaterialId::new("hdf-3"),
        screw: HardwareId::new("screw-3.5x16"),
    };
    params
}

pub fn build(params: &CarcassParams) -> Piece {
    Template::Carcass(params.clone())
        .build(PieceId(0), "Bookcase", &Catalog::builtin())
        .expect("a valid carcass")
}

pub fn part<'a>(piece: &'a Piece, label: &str) -> &'a Part {
    piece.part_by_label(label).unwrap_or_else(|| panic!("no part {label}"))
}

pub fn at(x: i64, y: i64, z: i64) -> Vec3 {
    Vec3::mm(x, y, z)
}
```

- [ ] **Step 3: Write the failing tests**

`crates/joinwright-joinery/tests/frame.rs`:

```rust
mod common;

use common::{applied_back, bookcase, build, part};
use joinwright_core::geometry::{Axis, Direction};
use joinwright_core::template::TopBottomStyle;
use joinwright_core::units::Length;
use joinwright_joinery::{FrameError, JointFrame, edge_to_face, facing};

fn mm(value: i64) -> Length {
    Length::mm(value)
}

#[test]
fn side_and_bottom_meet_edge_to_face() {
    let piece = build(&bookcase());
    let frame = edge_to_face(part(&piece, "A"), part(&piece, "C")).unwrap();
    assert_eq!(
        frame,
        JointFrame {
            face_axis: Axis::X,
            face: mm(18),
            into_host: Direction::NegX,
            guest_axis: Axis::Z,
            line_axis: Axis::Y,
            guest_center: mm(9),
            span: (mm(0), mm(300)),
        }
    );
}

#[test]
fn the_right_side_faces_the_other_way() {
    let piece = build(&bookcase());
    let frame = edge_to_face(part(&piece, "B"), part(&piece, "C")).unwrap();
    assert_eq!((frame.face, frame.into_host), (mm(782), Direction::PosX));
}

#[test]
fn the_top_is_centered_near_the_top() {
    let piece = build(&bookcase());
    let frame = edge_to_face(part(&piece, "A"), part(&piece, "D")).unwrap();
    assert_eq!(frame.guest_center, mm(1991));
}

#[test]
fn over_sides_makes_the_bottom_the_host() {
    let mut params = bookcase();
    params.top_bottom = TopBottomStyle::OverSides;
    let piece = build(&params);
    let frame = edge_to_face(part(&piece, "C"), part(&piece, "A")).unwrap();
    assert_eq!(
        frame,
        JointFrame {
            face_axis: Axis::Z,
            face: mm(18),
            into_host: Direction::NegZ,
            guest_axis: Axis::X,
            line_axis: Axis::Y,
            guest_center: mm(9),
            span: (mm(0), mm(300)),
        }
    );
}

#[test]
fn an_applied_back_is_the_host_of_its_screws() {
    let piece = build(&applied_back());
    let frame = edge_to_face(part(&piece, "E"), part(&piece, "A")).unwrap();
    assert_eq!(
        frame,
        JointFrame {
            face_axis: Axis::Y,
            face: mm(297),
            into_host: Direction::PosY,
            guest_axis: Axis::X,
            line_axis: Axis::Z,
            guest_center: mm(9),
            span: (mm(0), mm(2000)),
        }
    );
}

#[test]
fn a_shelf_on_pins_faces_the_side_across_its_clearance() {
    let piece = build(&bookcase());
    let (side, shelf) = (part(&piece, "A"), part(&piece, "G"));
    let frame = facing(side, shelf).unwrap();
    assert_eq!((frame.face, frame.into_host, frame.line_axis), (mm(18), Direction::NegX, Axis::Y));
    assert_eq!(frame.span, (mm(0), mm(286)));
    assert_eq!(edge_to_face(side, shelf), Err(FrameError::NotTouching));
}

#[test]
fn rejects_parts_that_do_not_meet_edge_to_face() {
    let piece = build(&bookcase());
    assert_eq!(edge_to_face(part(&piece, "A"), part(&piece, "B")), Err(FrameError::FaceToFace));
    assert_eq!(facing(part(&piece, "A"), part(&piece, "E")), Err(FrameError::Overlapping));
}

#[test]
fn rejects_an_edge_that_runs_off_the_face() {
    let mut piece = build(&bookcase());
    piece.parts[0].bounds.max.y = mm(200);
    assert_eq!(edge_to_face(&piece.parts[0], part(&piece, "C")), Err(FrameError::EdgeOffFace));
}
```

- [ ] **Step 4: Run the tests to verify they fail**

Run: `cargo test -p joinwright-joinery --test frame`
Expected: compile error, `file not found for module frame`.

- [ ] **Step 5: Write the frames**

`crates/joinwright-joinery/src/frame.rs`:

```rust
//! Where two parts meet: the geometry every joint is placed in.

use joinwright_core::geometry::{Axis, Direction};
use joinwright_core::part::Part;
use joinwright_core::units::Length;

/// The geometry of a joint between a host's face and a guest.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct JointFrame {
    /// The host's thickness axis, across the joint.
    pub face_axis: Axis,
    /// Where the host face that receives the joint lies on `face_axis`.
    pub face: Length,
    /// The direction from that face into the host.
    pub into_host: Direction,
    /// The guest's thickness axis.
    pub guest_axis: Axis,
    /// The axis the joint runs along: neither `face_axis` nor `guest_axis`.
    pub line_axis: Axis,
    /// The middle of the guest's thickness, on `guest_axis`.
    pub guest_center: Length,
    /// Where the guest starts and ends along `line_axis`.
    pub span: (Length, Length),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FrameError {
    /// Both parts have their thickness along the same axis, so they meet face to face.
    FaceToFace,
    /// The guest's edge doesn't touch the host's face.
    NotTouching,
    /// The guest overlaps the host across the joint.
    Overlapping,
    /// The guest runs past the edges of the host's face.
    EdgeOffFace,
}

/// A guest whose end edge sits flat against the host's face, as in cam, confirmat and
/// back screw joints.
pub fn edge_to_face(host: &Part, guest: &Part) -> Result<JointFrame, FrameError> {
    let frame = facing(host, guest)?;
    let axis = frame.face_axis;
    let touching = if frame.into_host.is_positive() {
        guest.bounds.max.get(axis) == host.bounds.min.get(axis)
    } else {
        guest.bounds.min.get(axis) == host.bounds.max.get(axis)
    };
    if touching { Ok(frame) } else { Err(FrameError::NotTouching) }
}

/// A guest beside the host's face, touching it or not, as with a shelf on pins.
pub fn facing(host: &Part, guest: &Part) -> Result<JointFrame, FrameError> {
    let face_axis = host.thickness_axis;
    let guest_axis = guest.thickness_axis;
    if guest_axis == face_axis {
        return Err(FrameError::FaceToFace);
    }
    let (h, g) = (&host.bounds, &guest.bounds);
    let (face, into_host) = if g.min.get(face_axis) >= h.max.get(face_axis) {
        (h.max.get(face_axis), Direction::along(face_axis, false))
    } else if g.max.get(face_axis) <= h.min.get(face_axis) {
        (h.min.get(face_axis), Direction::along(face_axis, true))
    } else {
        return Err(FrameError::Overlapping);
    };
    let line_axis = Axis::ALL
        .into_iter()
        .find(|&axis| axis != face_axis && axis != guest_axis)
        .expect("two different axes leave a third");
    for axis in [guest_axis, line_axis] {
        if g.min.get(axis) < h.min.get(axis) || g.max.get(axis) > h.max.get(axis) {
            return Err(FrameError::EdgeOffFace);
        }
    }
    let (low, high) = (g.min.get(guest_axis), g.max.get(guest_axis));
    Ok(JointFrame {
        face_axis,
        face,
        into_host,
        guest_axis,
        line_axis,
        guest_center: low + (high - low) / 2,
        span: (g.min.get(line_axis), g.max.get(line_axis)),
    })
}
```

- [ ] **Step 6: Run the tests to verify they pass**

Run: `cargo test -p joinwright-joinery --test frame`
Expected: PASS, 8 tests.

Run: `cargo clippy --workspace --all-targets -- -D warnings` and `cargo fmt --all -- --check`
Expected: both clean. Cargo may warn that `thiserror` is unused in the new crate until Task 6; that warning is expected.

- [ ] **Step 7: Commit**

```bash
git add Cargo.toml Cargo.lock crates/joinwright-joinery/
git commit -m "Add the joinery crate and joint frames"
```

---

### Task 3: Stations and dowels on the 32 mm grid

Stations are where connectors go along a joint. The first sits one setback (37 mm) in from the start, the rest follow on the 32 mm grid, the last stays a setback from the end, and they are spread so no gap is longer than the largest whole number of pitches within `max_connector_spacing` (nine pitches, 288 mm, with the built-in catalog). Dowels sit one pitch beside each station, toward the middle of the joint.

**Files:**
- Create: `crates/joinwright-joinery/src/stations.rs`
- Modify: `crates/joinwright-joinery/src/lib.rs`

- [ ] **Step 1: Write the failing tests**

In `crates/joinwright-joinery/src/lib.rs`, add `mod stations;` after `mod frame;` and add:

```rust
pub use stations::{TooShort, dowels, stations};
```

Create `crates/joinwright-joinery/src/stations.rs` with its tests:

```rust
#[cfg(test)]
mod tests {
    use super::*;
    use joinwright_core::catalog::Catalog;

    fn mm(value: i64) -> Length {
        Length::mm(value)
    }

    fn mms(values: &[i64]) -> Vec<Length> {
        values.iter().map(|&value| mm(value)).collect()
    }

    fn run(start: i64, end: i64) -> Result<Vec<Length>, TooShort> {
        stations(mm(start), mm(end), &Catalog::builtin().rules)
    }

    #[test]
    fn a_carcass_depth_gets_two_stations() {
        assert_eq!(run(0, 300), Ok(mms(&[37, 261])));
        assert_eq!(run(0, 286), Ok(mms(&[37, 229])));
    }

    #[test]
    fn long_joints_are_spread_under_the_maximum_spacing() {
        assert_eq!(run(0, 2000), Ok(mms(&[37, 325, 581, 869, 1125, 1413, 1669, 1957])));
        assert_eq!(run(18, 782), Ok(mms(&[55, 279, 503, 727])));
    }

    #[test]
    fn every_gap_is_on_the_grid_and_within_the_spacing() {
        for end in (74..3000).step_by(7) {
            let found = run(0, end).unwrap();
            assert_eq!(found[0], mm(37), "end {end}");
            assert!(*found.last().unwrap() <= mm(end - 37), "end {end}");
            for pair in found.windows(2) {
                let gap = pair[1] - pair[0];
                assert!(gap > Length::ZERO && gap <= mm(300), "end {end}: gap {gap}");
                assert_eq!(gap.um() % 32_000, 0, "end {end}: gap {gap}");
            }
        }
    }

    #[test]
    fn short_joints_get_one_station_or_an_error() {
        assert_eq!(run(0, 100), Ok(mms(&[37])));
        assert_eq!(run(0, 74), Ok(mms(&[37])));
        assert_eq!(run(0, 73), Err(TooShort { length: mm(73), min: mm(74) }));
    }

    #[test]
    fn dowels_sit_a_pitch_inward_from_each_station() {
        let pitch = mm(32);
        assert_eq!(dowels(&mms(&[37, 261]), pitch), mms(&[69, 229]));
        assert_eq!(dowels(&mms(&[37, 229]), pitch), mms(&[69, 197]));
        assert_eq!(dowels(&mms(&[55, 279, 503, 727]), pitch), mms(&[87, 311, 471, 695]));
    }

    #[test]
    fn dowels_are_skipped_where_they_would_crowd_a_station() {
        let pitch = mm(32);
        assert_eq!(dowels(&mms(&[37]), pitch), Vec::<Length>::new());
        assert_eq!(dowels(&mms(&[37, 69]), pitch), Vec::<Length>::new());
        assert_eq!(dowels(&[], pitch), Vec::<Length>::new());
    }
}
```

- [ ] **Step 2: Run the tests to verify they fail**

Run: `cargo test -p joinwright-joinery --lib`
Expected: compile error, `cannot find function stations in this scope`.

- [ ] **Step 3: Write the stations**

Add above the test module in `crates/joinwright-joinery/src/stations.rs`:

```rust
//! Where connectors go along a joint, on the 32 mm grid.

use joinwright_core::catalog::Rules;
use joinwright_core::units::Length;

/// A joint too short for even one connector.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TooShort {
    pub length: Length,
    pub min: Length,
}

/// Connector stations along a joint from `start` to `end`. The first sits one setback
/// in from `start` and the others follow on the pitch grid. The last stays at least a
/// setback from `end`, and no gap is longer than the largest whole number of pitches
/// within `max_connector_spacing` (one pitch if the spacing is smaller than a pitch).
pub fn stations(start: Length, end: Length, rules: &Rules) -> Result<Vec<Length>, TooShort> {
    let setback = rules.system32_front_setback;
    let pitch = rules.system32_pitch.um();
    let first = start + setback;
    let limit = end - setback;
    if limit < first {
        return Err(TooShort { length: end - start, min: setback * 2 });
    }
    let steps = (limit - first).um() / pitch;
    if steps == 0 {
        return Ok(vec![first]);
    }
    let steps_per_gap = (rules.max_connector_spacing.um() / pitch).max(1);
    let gaps = steps / steps_per_gap + i64::from(steps % steps_per_gap != 0);
    let mut found: Vec<Length> = (0..=gaps)
        .map(|i| first + Length::from_um(pitch * ((2 * i * steps + gaps) / (2 * gaps))))
        .collect();
    found.dedup();
    Ok(found)
}

/// Dowel positions: one beside each station, a pitch toward the middle of the joint.
/// A dowel is kept only if it stays between the outer stations and a full pitch away
/// from every station and every other dowel.
pub fn dowels(stations: &[Length], pitch: Length) -> Vec<Length> {
    let (Some(&first), Some(&last)) = (stations.first(), stations.last()) else {
        return Vec::new();
    };
    let middle = first + (last - first) / 2;
    let apart = |a: Length, b: Length| a.max(b) - a.min(b) >= pitch;
    let mut found: Vec<Length> = Vec::new();
    for &station in stations {
        let dowel = if station <= middle { station + pitch } else { station - pitch };
        let clear = stations.iter().all(|&s| apart(dowel, s)) && found.iter().all(|&d| apart(dowel, d));
        if (first..=last).contains(&dowel) && clear {
            found.push(dowel);
        }
    }
    found
}
```

- [ ] **Step 4: Run the tests to verify they pass**

Run: `cargo test -p joinwright-joinery --lib`
Expected: PASS, 6 tests.

Run: `cargo clippy --workspace --all-targets -- -D warnings` and `cargo fmt --all -- --check`
Expected: both clean.

- [ ] **Step 5: Commit**

```bash
git add crates/joinwright-joinery/src/
git commit -m "Place connector stations and dowels on the 32 mm grid"
```

---

### Task 4: Cam and dowel, confirmat and back screw holes

**Files:**
- Create: `crates/joinwright-joinery/src/connectors.rs`
- Modify: `crates/joinwright-joinery/src/lib.rs`
- Modify: `crates/joinwright-joinery/tests/common/mod.rs`
- Test: `crates/joinwright-joinery/tests/connectors.rs`

- [ ] **Step 1: Add the shared drilling helpers**

In `crates/joinwright-joinery/src/lib.rs`, add `mod connectors;` (keep the `mod` lines alphabetical) and add below the existing `pub use` lines:

```rust
pub use connectors::{JointContext, back_screws, cam_dowel, confirmat};

use joinwright_core::connection::ConnectionId;
use joinwright_core::feature::{Feature, Hole, HoleKind};
use joinwright_core::geometry::{Direction, Vec3};
use joinwright_core::part::PartId;
use joinwright_core::units::Length;

/// A feature and the part it belongs to.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Placed {
    pub part: PartId,
    pub feature: Feature,
}

/// What to drill: the kind of hole, its size, and whether it goes right through.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Bore {
    kind: HoleKind,
    diameter: Length,
    depth: Length,
    through: bool,
}

pub(crate) fn blind(kind: HoleKind, diameter: Length, depth: Length) -> Bore {
    Bore { kind, diameter, depth, through: false }
}

pub(crate) fn through(kind: HoleKind, diameter: Length, depth: Length) -> Bore {
    Bore { kind, diameter, depth, through: true }
}

/// A hole in `part`, entering at `entry` and drilled along `direction`.
pub(crate) fn drill(connection: ConnectionId, part: PartId, entry: Vec3, direction: Direction, bore: Bore) -> Placed {
    Placed {
        part,
        feature: Feature::Hole(Hole {
            connection,
            kind: bore.kind,
            entry,
            direction,
            diameter: bore.diameter,
            depth: bore.depth,
            through: bore.through,
        }),
    }
}
```

- [ ] **Step 2: Extend the shared test helpers**

Add to `crates/joinwright-joinery/tests/common/mod.rs` (merge the imports with the existing ones):

```rust
use joinwright_core::catalog::Rules;
use joinwright_core::connection::ConnectionId;
use joinwright_core::feature::{Feature, Hole, HoleKind};
use joinwright_core::hardware::HardwareKind;
use joinwright_joinery::{JointContext, Placed, edge_to_face, facing};

/// The middle of the piece's bounding box.
pub fn center(piece: &Piece) -> Vec3 {
    let b = piece.bounds().expect("a piece with parts");
    Vec3::new(
        b.min.x + (b.max.x - b.min.x) / 2,
        b.min.y + (b.max.y - b.min.y) / 2,
        b.min.z + (b.max.z - b.min.z) / 2,
    )
}

/// The joint between two parts that meet edge to face.
pub fn edge_context<'a>(piece: &'a Piece, host: &str, guest: &str, rules: &'a Rules) -> JointContext<'a> {
    let (h, g) = (part(piece, host), part(piece, guest));
    JointContext {
        connection: ConnectionId(0),
        host: h,
        guest: g,
        frame: edge_to_face(h, g).expect("parts meet edge to face"),
        rules,
        piece_center: center(piece),
    }
}

/// The joint between a host and a guest beside its face.
pub fn facing_context<'a>(piece: &'a Piece, host: &str, guest: &str, rules: &'a Rules) -> JointContext<'a> {
    let (h, g) = (part(piece, host), part(piece, guest));
    JointContext {
        connection: ConnectionId(0),
        host: h,
        guest: g,
        frame: facing(h, g).expect("guest faces the host"),
        rules,
        piece_center: center(piece),
    }
}

pub fn kind<'a>(catalog: &'a Catalog, id: &str) -> &'a HardwareKind {
    &catalog.hardware(&HardwareId::new(id)).expect("built-in hardware").kind
}

pub fn holes(placed: &[Placed], kind: HoleKind) -> Vec<Hole> {
    placed
        .iter()
        .filter_map(|p| match &p.feature {
            Feature::Hole(hole) if hole.kind == kind => Some(hole.clone()),
            _ => None,
        })
        .collect()
}

pub fn entries(holes: &[Hole]) -> Vec<Vec3> {
    holes.iter().map(|hole| hole.entry).collect()
}
```

- [ ] **Step 3: Write the failing tests**

`crates/joinwright-joinery/tests/connectors.rs`:

```rust
mod common;

use common::{applied_back, at, bookcase, build, edge_context, entries, holes, kind, part};
use joinwright_core::catalog::Catalog;
use joinwright_core::feature::{Feature, HoleKind};
use joinwright_core::geometry::{Direction, Vec3};
use joinwright_core::hardware::{CamLockSpec, DowelSpec, HardwareKind};
use joinwright_core::units::Length;
use joinwright_joinery::{JointContext, back_screws, cam_dowel, confirmat, stations};

fn mm(value: i64) -> Length {
    Length::mm(value)
}

fn cam_and_dowel(catalog: &Catalog) -> (&CamLockSpec, &DowelSpec) {
    let (HardwareKind::CamLock(cam), HardwareKind::Dowel(dowel)) =
        (kind(catalog, "cam-15"), kind(catalog, "dowel-8x30"))
    else {
        panic!("the built-in cam and dowel");
    };
    (cam, dowel)
}

fn along(ctx: &JointContext, catalog: &Catalog) -> Vec<Length> {
    stations(ctx.frame.span.0, ctx.frame.span.1, &catalog.rules).unwrap()
}

#[test]
fn cam_and_dowel_holes_join_the_left_side_and_bottom() {
    let catalog = Catalog::builtin();
    let piece = build(&bookcase());
    let ctx = edge_context(&piece, "A", "C", &catalog.rules);
    let (cam, dowel) = cam_and_dowel(&catalog);
    let placed = cam_dowel(&ctx, cam, dowel, &along(&ctx, &catalog));

    let bolts = holes(&placed, HoleKind::CamBoltFace);
    assert_eq!(entries(&bolts), vec![at(18, 37, 9), at(18, 261, 9)]);
    assert!(bolts.iter().all(|h| h.direction == Direction::NegX && h.diameter == mm(5) && h.depth == mm(11) && !h.through));

    let bolt_edges = holes(&placed, HoleKind::CamBoltEdge);
    assert_eq!(entries(&bolt_edges), vec![at(18, 37, 9), at(18, 261, 9)]);
    assert!(bolt_edges.iter().all(|h| h.direction == Direction::PosX && h.diameter == mm(8) && h.depth == mm(24)));

    let housings = holes(&placed, HoleKind::CamHousing);
    assert_eq!(entries(&housings), vec![at(42, 37, 18), at(42, 261, 18)]);
    assert!(housings.iter().all(|h| h.direction == Direction::NegZ && h.diameter == mm(15) && h.depth == mm(12)));

    let dowel_faces = holes(&placed, HoleKind::DowelFace);
    assert_eq!(entries(&dowel_faces), vec![at(18, 69, 9), at(18, 229, 9)]);
    assert!(dowel_faces.iter().all(|h| h.direction == Direction::NegX && h.diameter == mm(8) && h.depth == mm(12)));

    let dowel_edges = holes(&placed, HoleKind::DowelEdge);
    assert_eq!(entries(&dowel_edges), vec![at(18, 69, 9), at(18, 229, 9)]);
    assert!(dowel_edges.iter().all(|h| h.direction == Direction::PosX && h.depth == mm(19)));

    assert_eq!(placed.len(), 10);
    let (side, bottom) = (part(&piece, "A").id, part(&piece, "C").id);
    for p in &placed {
        let Feature::Hole(hole) = &p.feature else { panic!("cam joints only drill") };
        let in_host = matches!(hole.kind, HoleKind::CamBoltFace | HoleKind::DowelFace);
        assert_eq!(p.part, if in_host { side } else { bottom }, "{:?}", hole.kind);
    }
}

#[test]
fn housings_sit_on_the_inside_face_set_back_from_the_host() {
    let catalog = Catalog::builtin();
    let piece = build(&bookcase());
    let (cam, dowel) = cam_and_dowel(&catalog);
    let housings = |host: &str, guest: &str| -> Vec<(Vec3, Direction)> {
        let ctx = edge_context(&piece, host, guest, &catalog.rules);
        let placed = cam_dowel(&ctx, cam, dowel, &along(&ctx, &catalog));
        holes(&placed, HoleKind::CamHousing).iter().map(|h| (h.entry, h.direction)).collect()
    };
    assert_eq!(housings("B", "C"), vec![(at(758, 37, 18), Direction::NegZ), (at(758, 261, 18), Direction::NegZ)]);
    assert_eq!(housings("A", "D"), vec![(at(42, 37, 1982), Direction::PosZ), (at(42, 261, 1982), Direction::PosZ)]);
    assert_eq!(housings("A", "F"), vec![(at(42, 37, 1000), Direction::PosZ), (at(42, 229, 1000), Direction::PosZ)]);
}

#[test]
fn confirmat_screws_through_the_side_into_the_bottom() {
    let catalog = Catalog::builtin();
    let piece = build(&bookcase());
    let ctx = edge_context(&piece, "A", "C", &catalog.rules);
    let HardwareKind::Confirmat(screw) = kind(&catalog, "confirmat-7x50") else { panic!("the built-in confirmat") };
    let placed = confirmat(&ctx, screw, &along(&ctx, &catalog));

    let clearances = holes(&placed, HoleKind::ConfirmatClearance);
    assert_eq!(entries(&clearances), vec![at(0, 37, 9), at(0, 261, 9)]);
    assert!(clearances.iter().all(|h| h.direction == Direction::PosX && h.diameter == mm(7) && h.depth == mm(18) && h.through));

    let pilots = holes(&placed, HoleKind::ConfirmatPilot);
    assert_eq!(entries(&pilots), vec![at(18, 37, 9), at(18, 261, 9)]);
    assert!(pilots.iter().all(|h| h.direction == Direction::PosX && h.diameter == mm(5) && h.depth == mm(34) && !h.through));

    assert_eq!(placed.len(), 4);
    assert!(placed.iter().all(|p| {
        let Feature::Hole(hole) = &p.feature else { return false };
        let in_host = hole.kind == HoleKind::ConfirmatClearance;
        p.part == if in_host { part(&piece, "A").id } else { part(&piece, "C").id }
    }));
}

#[test]
fn back_screws_hold_an_applied_back_to_the_frame() {
    let catalog = Catalog::builtin();
    let piece = build(&applied_back());
    let HardwareKind::Screw(screw) = kind(&catalog, "screw-3.5x16") else { panic!("the built-in screw") };

    let side = edge_context(&piece, "E", "A", &catalog.rules);
    let placed = back_screws(&side, screw, &along(&side, &catalog));
    let heights = [37, 325, 581, 869, 1125, 1413, 1669, 1957];
    let clearances = holes(&placed, HoleKind::ScrewClearance);
    assert_eq!(entries(&clearances), heights.iter().map(|&z| at(9, 300, z)).collect::<Vec<_>>());
    assert!(clearances.iter().all(|h| h.direction == Direction::NegY && h.diameter == Length::tenth_mm(35) && h.depth == mm(3) && h.through));
    let pilots = holes(&placed, HoleKind::ScrewPilot);
    assert_eq!(entries(&pilots), heights.iter().map(|&z| at(9, 297, z)).collect::<Vec<_>>());
    assert!(pilots.iter().all(|h| h.direction == Direction::NegY && h.diameter == mm(2) && h.depth == mm(13)));

    let bottom = edge_context(&piece, "E", "C", &catalog.rules);
    let placed = back_screws(&bottom, screw, &along(&bottom, &catalog));
    assert_eq!(
        entries(&holes(&placed, HoleKind::ScrewPilot)),
        vec![at(55, 297, 9), at(279, 297, 9), at(503, 297, 9), at(727, 297, 9)]
    );
}
```

- [ ] **Step 4: Run the tests to verify they fail**

Run: `cargo test -p joinwright-joinery --test connectors`
Expected: compile error, `file not found for module connectors`.

- [ ] **Step 5: Write the connectors**

`crates/joinwright-joinery/src/connectors.rs`:

```rust
//! Joints where a guest's edge meets a host's face: cam and dowel, confirmat, and the
//! screws that hold an applied back.

use crate::frame::JointFrame;
use crate::stations::dowels;
use crate::{Bore, Placed, blind, drill, through};
use joinwright_core::catalog::Rules;
use joinwright_core::connection::ConnectionId;
use joinwright_core::feature::HoleKind;
use joinwright_core::geometry::{Direction, Vec3};
use joinwright_core::hardware::{CamLockSpec, ConfirmatSpec, DowelSpec, ScrewSpec};
use joinwright_core::part::Part;
use joinwright_core::units::Length;

/// Everything a joint needs to place its features.
#[derive(Debug, Clone, Copy)]
pub struct JointContext<'a> {
    pub connection: ConnectionId,
    pub host: &'a Part,
    pub guest: &'a Part,
    pub frame: JointFrame,
    pub rules: &'a Rules,
    /// The middle of the whole piece. Cam housings go on the guest face that looks toward it.
    pub piece_center: Vec3,
}

impl JointContext<'_> {
    /// The point on the joint at `along` on the line axis: on the host face, at the
    /// middle of the guest's thickness.
    pub fn on_joint(&self, along: Length) -> Vec3 {
        let f = &self.frame;
        Vec3::ZERO
            .with(f.face_axis, f.face)
            .with(f.guest_axis, f.guest_center)
            .with(f.line_axis, along)
    }

    /// The host face on the far side from the joint.
    pub fn outer_face(&self) -> Length {
        let (bounds, axis) = (&self.host.bounds, self.frame.face_axis);
        if self.frame.into_host.is_positive() { bounds.max.get(axis) } else { bounds.min.get(axis) }
    }

    /// The guest face that looks toward the middle of the piece, and the direction that
    /// drills into the guest from it. A guest exactly at the middle uses its high face.
    pub fn inside_face(&self) -> (Length, Direction) {
        let axis = self.frame.guest_axis;
        let bounds = &self.guest.bounds;
        if self.frame.guest_center > self.piece_center.get(axis) {
            (bounds.min.get(axis), Direction::along(axis, true))
        } else {
            (bounds.max.get(axis), Direction::along(axis, false))
        }
    }

    fn hole(&self, part: &Part, entry: Vec3, direction: Direction, bore: Bore) -> Placed {
        drill(self.connection, part.id, entry, direction, bore)
    }
}

/// A cam and dowel joint. At each station a bolt screws into the host's face and passes
/// through the guest's edge, where a cam in a housing on the guest's inside face pulls
/// it tight. A dowel sits beside each station where there is room.
pub fn cam_dowel(ctx: &JointContext, cam: &CamLockSpec, dowel: &DowelSpec, stations: &[Length]) -> Vec<Placed> {
    let into_host = ctx.frame.into_host;
    let into_guest = into_host.opposite();
    let (inside, into_inside) = ctx.inside_face();
    let mut placed = Vec::new();
    for &station in stations {
        let at = ctx.on_joint(station);
        placed.push(ctx.hole(ctx.host, at, into_host, blind(HoleKind::CamBoltFace, cam.bolt_face_hole_diameter, cam.bolt_face_hole_depth)));
        placed.push(ctx.hole(ctx.guest, at, into_guest, blind(HoleKind::CamBoltEdge, cam.bolt_edge_hole_diameter, cam.housing_setback)));
        let housing = at.moved(into_guest, cam.housing_setback).with(ctx.frame.guest_axis, inside);
        placed.push(ctx.hole(ctx.guest, housing, into_inside, blind(HoleKind::CamHousing, cam.housing_diameter, cam.housing_depth)));
    }
    for position in dowels(stations, ctx.rules.system32_pitch) {
        let at = ctx.on_joint(position);
        placed.push(ctx.hole(ctx.host, at, into_host, blind(HoleKind::DowelFace, dowel.diameter, dowel.face_hole_depth)));
        placed.push(ctx.hole(ctx.guest, at, into_guest, blind(HoleKind::DowelEdge, dowel.diameter, dowel.edge_hole_depth)));
    }
    placed
}

/// Confirmat screws: right through the host from its outer face, into a pilot hole in
/// the guest's edge. The caller checks that the screw is longer than the host is thick.
pub fn confirmat(ctx: &JointContext, screw: &ConfirmatSpec, stations: &[Length]) -> Vec<Placed> {
    let thickness = ctx.host.thickness();
    let pilot = screw.screw_length - thickness + screw.edge_hole_extra;
    screw_joint(
        ctx,
        stations,
        through(HoleKind::ConfirmatClearance, screw.face_hole_diameter, thickness),
        blind(HoleKind::ConfirmatPilot, screw.edge_hole_diameter, pilot),
    )
}

/// Screws through an applied back into the edges of the frame behind it. The caller
/// checks that the screw is longer than the back is thick.
pub fn back_screws(ctx: &JointContext, screw: &ScrewSpec, stations: &[Length]) -> Vec<Placed> {
    let thickness = ctx.host.thickness();
    screw_joint(
        ctx,
        stations,
        through(HoleKind::ScrewClearance, screw.diameter, thickness),
        blind(HoleKind::ScrewPilot, screw.pilot_diameter, screw.length - thickness),
    )
}

/// A screw at each station: a clearance hole right through the host from its outer
/// face, and a pilot hole into the guest's edge, both drilled toward the guest.
fn screw_joint(ctx: &JointContext, stations: &[Length], clearance: Bore, pilot: Bore) -> Vec<Placed> {
    let toward_guest = ctx.frame.into_host.opposite();
    let mut placed = Vec::new();
    for &station in stations {
        let at = ctx.on_joint(station);
        let outside = at.with(ctx.frame.face_axis, ctx.outer_face());
        placed.push(ctx.hole(ctx.host, outside, toward_guest, clearance));
        placed.push(ctx.hole(ctx.guest, at, toward_guest, pilot));
    }
    placed
}
```

- [ ] **Step 6: Run the tests to verify they pass**

Run: `cargo test -p joinwright-joinery`
Expected: PASS: 4 connector tests, plus the frame and station tests.

Run: `cargo clippy --workspace --all-targets -- -D warnings` and `cargo fmt --all -- --check`
Expected: both clean after `cargo fmt --all`.

- [ ] **Step 7: Commit**

```bash
git add crates/joinwright-joinery/
git commit -m "Drill cam and dowel, confirmat and back screw joints"
```

---

### Task 5: Back grooves and shelf pins

**Files:**
- Create: `crates/joinwright-joinery/src/panels.rs`
- Modify: `crates/joinwright-joinery/src/lib.rs`
- Test: `crates/joinwright-joinery/tests/panels.rs`

- [ ] **Step 1: Write the failing tests**

In `crates/joinwright-joinery/src/lib.rs`, add `mod panels;` (alphabetical) and:

```rust
pub use panels::{back_groove, shelf_pins};
```

`crates/joinwright-joinery/tests/panels.rs`:

```rust
mod common;

use common::{at, bookcase, build, center, entries, facing_context, holes, kind, part};
use joinwright_core::catalog::Catalog;
use joinwright_core::connection::ConnectionId;
use joinwright_core::feature::{Feature, Groove, HoleKind};
use joinwright_core::geometry::{Aabb, Axis, Direction};
use joinwright_core::hardware::{HardwareKind, ShelfPinSpec};
use joinwright_core::units::Length;
use joinwright_joinery::{Placed, TooShort, back_groove, shelf_pins};

fn mm(value: i64) -> Length {
    Length::mm(value)
}

fn region(min: (i64, i64, i64), max: (i64, i64, i64)) -> Aabb {
    Aabb::from_corners(at(min.0, min.1, min.2), at(max.0, max.1, max.2))
}

fn pin(catalog: &Catalog) -> &ShelfPinSpec {
    let HardwareKind::ShelfPin(pin) = kind(catalog, "shelf-pin-5") else { panic!("the built-in shelf pin") };
    pin
}

#[test]
fn a_grooved_back_gets_a_groove_in_every_frame_part() {
    let catalog = Catalog::builtin();
    let piece = build(&bookcase());
    let back = part(&piece, "E");
    let groove = |host: &str| back_groove(ConnectionId(4), part(&piece, host), back, &catalog.rules, center(&piece));
    assert_eq!(
        groove("A"),
        Some(Placed {
            part: part(&piece, "A").id,
            feature: Feature::Groove(Groove { connection: ConnectionId(4), region: region((10, 286, 10), (18, 290, 1990)) }),
        })
    );
    let region_of = |host: &str| match groove(host) {
        Some(Placed { feature: Feature::Groove(g), .. }) => g.region,
        other => panic!("expected a groove in {host}, got {other:?}"),
    };
    assert_eq!(region_of("B"), region((782, 286, 10), (790, 290, 1990)));
    assert_eq!(region_of("C"), region((18, 286, 10), (782, 290, 18)));
    assert_eq!(region_of("D"), region((18, 286, 1982), (782, 290, 1990)));
}

#[test]
fn every_groove_is_eight_deep_and_four_wide() {
    let catalog = Catalog::builtin();
    let piece = build(&bookcase());
    for host in ["A", "B", "C", "D"] {
        let host = part(&piece, host);
        let placed = back_groove(ConnectionId(4), host, part(&piece, "E"), &catalog.rules, center(&piece)).unwrap();
        let Feature::Groove(groove) = placed.feature else { panic!("a groove") };
        assert_eq!(groove.region.extent(host.thickness_axis), mm(8), "{}", host.label);
        assert_eq!(groove.region.extent(Axis::Y), mm(4), "{}", host.label);
    }
}

#[test]
fn no_groove_where_the_back_does_not_reach() {
    let catalog = Catalog::builtin();
    let piece = build(&bookcase());
    let shelf = part(&piece, "F");
    assert_eq!(back_groove(ConnectionId(4), shelf, part(&piece, "E"), &catalog.rules, center(&piece)), None);
}

#[test]
fn shelf_pins_hold_each_adjustable_shelf() {
    let catalog = Catalog::builtin();
    let piece = build(&bookcase());

    let left = facing_context(&piece, "A", "G", &catalog.rules);
    let placed = shelf_pins(&left, pin(&catalog)).unwrap();
    let pins = holes(&placed, HoleKind::ShelfPin);
    assert_eq!(entries(&pins), vec![at(18, 37, 402), at(18, 229, 402)]);
    assert!(pins.iter().all(|h| h.direction == Direction::NegX && h.diameter == mm(5) && h.depth == mm(10)));
    assert!(placed.iter().all(|p| p.part == part(&piece, "A").id));

    let right = facing_context(&piece, "B", "H", &catalog.rules);
    let pins = holes(&shelf_pins(&right, pin(&catalog)).unwrap(), HoleKind::ShelfPin);
    assert_eq!(entries(&pins), vec![at(782, 37, 1490), at(782, 229, 1490)]);
    assert!(pins.iter().all(|h| h.direction == Direction::PosX));
}

#[test]
fn shallow_shelves_get_one_column_and_too_shallow_ones_fail() {
    let catalog = Catalog::builtin();
    for (depth, expected) in [(100, Ok(vec![at(18, 37, 402)])), (73, Err(TooShort { length: mm(73), min: mm(74) }))] {
        let mut piece = build(&bookcase());
        let shelf = piece.parts.iter_mut().find(|p| p.label == "G").unwrap();
        shelf.bounds.max.y = mm(depth);
        let ctx = facing_context(&piece, "A", "G", &catalog.rules);
        let found = shelf_pins(&ctx, pin(&catalog)).map(|placed| entries(&holes(&placed, HoleKind::ShelfPin)));
        assert_eq!(found, expected, "shelf {depth} deep");
    }
}
```

- [ ] **Step 2: Run the tests to verify they fail**

Run: `cargo test -p joinwright-joinery --test panels`
Expected: compile error, `file not found for module panels`.

- [ ] **Step 3: Write the panel joints**

`crates/joinwright-joinery/src/panels.rs`:

```rust
//! Joints where a panel sits in or rests on the host: back grooves and shelf pins.

use crate::connectors::JointContext;
use crate::stations::TooShort;
use crate::{Placed, blind, drill};
use joinwright_core::catalog::Rules;
use joinwright_core::connection::ConnectionId;
use joinwright_core::feature::{Feature, Groove, HoleKind};
use joinwright_core::geometry::{Aabb, Axis, Vec3};
use joinwright_core::hardware::ShelfPinSpec;
use joinwright_core::part::Part;
use joinwright_core::units::Length;

/// The groove a back panel sits in: the part of the host the back reaches into,
/// widened by the panel clearance around the back's edges and by the extra groove
/// width on the side that faces into the piece. `None` when the back doesn't reach
/// the host.
pub fn back_groove(
    connection: ConnectionId,
    host: &Part,
    back: &Part,
    rules: &Rules,
    piece_center: Vec3,
) -> Option<Placed> {
    let bounds = &back.bounds;
    let across = back.thickness_axis;
    let middle = bounds.min.get(across) + bounds.extent(across) / 2;
    let widen_low = middle > piece_center.get(across);
    let (mut low, mut high) = (bounds.min, bounds.max);
    for axis in Axis::ALL {
        let (down, up) = if axis != across {
            (rules.back_panel_clearance, rules.back_panel_clearance)
        } else if widen_low {
            (rules.back_groove_extra_width, Length::ZERO)
        } else {
            (Length::ZERO, rules.back_groove_extra_width)
        };
        low = low.with(axis, low.get(axis) - down);
        high = high.with(axis, high.get(axis) + up);
    }
    let region = host.bounds.intersection(&Aabb::from_corners(low, high))?;
    Some(Placed { part: host.id, feature: Feature::Groove(Groove { connection, region }) })
}

/// The pin holes on one side of a shelf: front and back columns on the 32 mm grid, at
/// the row the shelf rests on. A shelf too shallow for two columns gets one.
pub fn shelf_pins(ctx: &JointContext, pin: &ShelfPinSpec) -> Result<Vec<Placed>, TooShort> {
    let frame = &ctx.frame;
    let rules = ctx.rules;
    let (start, end) = frame.span;
    let setback = rules.system32_front_setback;
    let front = start + setback;
    let limit = end - setback;
    if limit < front {
        return Err(TooShort { length: end - start, min: setback * 2 });
    }
    let pitch = rules.system32_pitch.um();
    let back = front + Length::from_um(pitch * ((limit - front).um() / pitch));
    let mut columns = vec![front];
    if back != front {
        columns.push(back);
    }
    let height = ctx.guest.bounds.min.get(frame.guest_axis) - pin.hole_diameter / 2;
    Ok(columns
        .into_iter()
        .map(|column| {
            let entry = Vec3::ZERO
                .with(frame.face_axis, frame.face)
                .with(frame.guest_axis, height)
                .with(frame.line_axis, column);
            drill(ctx.connection, ctx.host.id, entry, frame.into_host, blind(HoleKind::ShelfPin, pin.hole_diameter, pin.hole_depth))
        })
        .collect())
}
```

- [ ] **Step 4: Run the tests to verify they pass**

Run: `cargo test -p joinwright-joinery`
Expected: PASS: 5 panel tests, plus the earlier joinery tests.

Run: `cargo clippy --workspace --all-targets -- -D warnings` and `cargo fmt --all -- --check`
Expected: both clean after `cargo fmt --all`.

- [ ] **Step 5: Commit**

```bash
git add crates/joinwright-joinery/
git commit -m "Cut back grooves and drill shelf pin holes"
```

---

### Task 6: Compile a whole piece

`compile` runs every connection, checks that no blind hole or groove leaves less than `min_material_behind_hole` behind it, and returns the piece with every part's features replaced.

**Files:**
- Modify: `crates/joinwright-joinery/src/lib.rs`
- Test: `crates/joinwright-joinery/tests/compile.rs`
- Test: `crates/joinwright-joinery/tests/compile_props.rs`

- [ ] **Step 1: Write the failing tests**

`crates/joinwright-joinery/tests/compile.rs`:

```rust
mod common;

use common::{applied_back, at, bookcase, build, part};
use joinwright_core::catalog::Catalog;
use joinwright_core::connection::{ConnectionId, Joint};
use joinwright_core::feature::{Feature, HoleKind};
use joinwright_core::geometry::{Aabb, Direction, Vec3};
use joinwright_core::hardware::{HardwareId, HardwareKind};
use joinwright_core::part::{Part, PartId};
use joinwright_core::piece::Piece;
use joinwright_core::template::Connector;
use joinwright_core::units::Length;
use joinwright_joinery::{FrameError, JoineryError, compile};
use std::collections::BTreeMap;

fn mm(value: i64) -> Length {
    Length::mm(value)
}

fn summary(part: &Part) -> BTreeMap<String, usize> {
    let mut counts = BTreeMap::new();
    for feature in &part.features {
        let name = match feature {
            Feature::Hole(hole) => format!("{:?}", hole.kind),
            Feature::Groove(_) => "Groove".to_string(),
        };
        *counts.entry(name).or_insert(0) += 1;
    }
    counts
}

fn expect(pairs: &[(&str, usize)]) -> BTreeMap<String, usize> {
    pairs.iter().map(|&(name, count)| (name.to_string(), count)).collect()
}

fn total(piece: &Piece) -> BTreeMap<String, usize> {
    let mut counts = BTreeMap::new();
    for part in &piece.parts {
        for (name, count) in summary(part) {
            *counts.entry(name).or_insert(0) += count;
        }
    }
    counts
}

#[test]
fn reference_bookcase_features_per_part() {
    let piece = compile(&build(&bookcase()), &Catalog::builtin()).unwrap();
    let side = expect(&[("CamBoltFace", 6), ("DowelFace", 6), ("Groove", 1), ("ShelfPin", 4)]);
    let panel = expect(&[("CamBoltEdge", 4), ("CamHousing", 4), ("DowelEdge", 4), ("Groove", 1)]);
    assert_eq!(summary(part(&piece, "A")), side);
    assert_eq!(summary(part(&piece, "B")), side);
    assert_eq!(summary(part(&piece, "C")), panel);
    assert_eq!(summary(part(&piece, "D")), panel);
    assert_eq!(summary(part(&piece, "F")), expect(&[("CamBoltEdge", 4), ("CamHousing", 4), ("DowelEdge", 4)]));
    for label in ["E", "G", "H"] {
        assert!(part(&piece, label).features.is_empty(), "{label}");
    }
}

#[test]
fn spot_checks_on_the_reference_bookcase() {
    let piece = compile(&build(&bookcase()), &Catalog::builtin()).unwrap();
    let holes_of = |label: &str, kind: HoleKind| -> Vec<(Vec3, Direction)> {
        part(&piece, label)
            .features
            .iter()
            .filter_map(|f| match f {
                Feature::Hole(hole) if hole.kind == kind => Some((hole.entry, hole.direction)),
                _ => None,
            })
            .collect()
    };
    let pins = [at(18, 37, 402), at(18, 229, 402), at(18, 37, 1490), at(18, 229, 1490)];
    assert_eq!(holes_of("A", HoleKind::ShelfPin), pins.map(|p| (p, Direction::NegX)).to_vec());
    let housings = [at(42, 37, 18), at(42, 261, 18), at(758, 37, 18), at(758, 261, 18)];
    assert_eq!(holes_of("C", HoleKind::CamHousing), housings.map(|p| (p, Direction::NegZ)).to_vec());
    let grooves: Vec<Aabb> = part(&piece, "A")
        .features
        .iter()
        .filter_map(|f| match f {
            Feature::Groove(groove) => Some(groove.region),
            _ => None,
        })
        .collect();
    assert_eq!(grooves, vec![Aabb::from_corners(at(10, 286, 10), at(18, 290, 1990))]);
}

#[test]
fn compiling_twice_gives_the_same_piece() {
    let catalog = Catalog::builtin();
    let once = compile(&build(&bookcase()), &catalog).unwrap();
    assert_eq!(compile(&once, &catalog).unwrap(), once);
}

#[test]
fn confirmat_and_an_applied_back_compile() {
    let mut params = applied_back();
    params.connector = Connector::Confirmat { screw: HardwareId::new("confirmat-7x50") };
    let piece = compile(&build(&params), &Catalog::builtin()).unwrap();
    assert_eq!(
        total(&piece),
        expect(&[
            ("ConfirmatClearance", 12),
            ("ConfirmatPilot", 12),
            ("ScrewClearance", 24),
            ("ScrewPilot", 24),
            ("ShelfPin", 8),
        ])
    );
}

#[test]
fn reports_missing_parts_and_bad_hardware() {
    let catalog = Catalog::builtin();

    let mut piece = build(&bookcase());
    piece.connections[0].guest = PartId(99);
    assert_eq!(compile(&piece, &catalog), Err(JoineryError::MissingPart { connection: ConnectionId(0) }));

    let mut piece = build(&bookcase());
    piece.connections[0].joint = Joint::CamDowel {
        cam: HardwareId::new("dowel-8x30"),
        dowel: HardwareId::new("dowel-8x30"),
    };
    assert_eq!(
        compile(&piece, &catalog),
        Err(JoineryError::WrongHardwareKind {
            connection: ConnectionId(0),
            id: "dowel-8x30".to_string(),
            expected: "cam_lock"
        })
    );

    let mut piece = build(&bookcase());
    piece.connections[0].joint = Joint::Confirmat { screw: HardwareId::new("confirmat-9x90") };
    assert_eq!(
        compile(&piece, &catalog),
        Err(JoineryError::UnknownHardware { connection: ConnectionId(0), id: "confirmat-9x90".to_string() })
    );
}

#[test]
fn reports_parts_that_do_not_meet() {
    let mut piece = build(&bookcase());
    let bottom = piece.parts.iter_mut().find(|p| p.label == "C").unwrap();
    bottom.bounds.min.x = mm(19);
    assert_eq!(
        compile(&piece, &Catalog::builtin()),
        Err(JoineryError::BadFrame {
            connection: ConnectionId(0),
            host: "A".to_string(),
            guest: "C".to_string(),
            problem: FrameError::NotTouching
        })
    );
}

#[test]
fn reports_holes_too_deep_and_screws_too_short() {
    let mut catalog = Catalog::builtin();
    let dowel = catalog.hardware.iter_mut().find(|h| h.id == HardwareId::new("dowel-8x30")).unwrap();
    if let HardwareKind::Dowel(spec) = &mut dowel.kind {
        spec.face_hole_depth = mm(16);
    }
    assert_eq!(
        compile(&build(&bookcase()), &catalog),
        Err(JoineryError::TooDeep {
            connection: ConnectionId(0),
            label: "A".to_string(),
            depth: mm(16),
            available: mm(18),
            min_behind: mm(4)
        })
    );

    let mut catalog = Catalog::builtin();
    let screw = catalog.hardware.iter_mut().find(|h| h.id == HardwareId::new("confirmat-7x50")).unwrap();
    if let HardwareKind::Confirmat(spec) = &mut screw.kind {
        spec.screw_length = mm(18);
    }
    let mut params = bookcase();
    params.connector = Connector::Confirmat { screw: HardwareId::new("confirmat-7x50") };
    assert_eq!(
        compile(&build(&params), &catalog),
        Err(JoineryError::ScrewTooShort { connection: ConnectionId(0), label: "A".to_string() })
    );
}
```

`crates/joinwright-joinery/tests/compile_props.rs`:

```rust
use joinwright_core::catalog::Catalog;
use joinwright_core::feature::Feature;
use joinwright_core::hardware::HardwareId;
use joinwright_core::material::{EdgeBandId, MaterialId};
use joinwright_core::piece::PieceId;
use joinwright_core::template::{BackStyle, CarcassParams, Connector, Template, TopBottomStyle};
use joinwright_core::units::Length;
use joinwright_joinery::compile;
use proptest::prelude::*;
use std::collections::BTreeSet;

const MATERIALS: [&str; 2] = ["melamine-white-18", "birch-ply-18"];

fn back(choice: u8) -> BackStyle {
    let screw = HardwareId::new("screw-3.5x16");
    match choice {
        0 => BackStyle::Open,
        1 => BackStyle::Grooved { material: MaterialId::new("hdf-3") },
        2 => BackStyle::Grooved { material: MaterialId::new("birch-ply-18") },
        3 => BackStyle::Applied { material: MaterialId::new("hdf-3"), screw },
        _ => BackStyle::Applied { material: MaterialId::new("birch-ply-18"), screw },
    }
}

proptest! {
    /// Every carcass the template accepts compiles, and every feature it gets is sound.
    #[test]
    fn every_accepted_carcass_compiles_into_sound_features(
        width in 300i64..2400,
        height in 300i64..2600,
        depth in 150i64..700,
        material in 0usize..2,
        back_choice in 0u8..5,
        over_sides in any::<bool>(),
        confirmat in any::<bool>(),
        fixed in proptest::option::of(0i64..=1000),
        adjustable in proptest::option::of(0i64..=1000),
    ) {
        let fixed_shelves = fixed
            .map(|f| vec![Length::mm(18) + Length::from_um(Length::mm(height - 54).um() * f / 1000)])
            .unwrap_or_default();
        let adjustable_shelves = adjustable
            .map(|f| vec![Length::mm(50) + Length::from_um(Length::mm(height - 152).um() * f / 1000)])
            .unwrap_or_default();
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
            fixed_shelves,
            adjustable_shelves,
            shelf_pin: HardwareId::new("shelf-pin-5"),
        };
        let catalog = Catalog::builtin();
        let rules = &catalog.rules;
        let piece = Template::Carcass(params).build(PieceId(0), "Prop", &catalog).expect("generated params are valid");
        let compiled = compile(&piece, &catalog);
        prop_assert!(compiled.is_ok(), "compile failed: {:?}", compiled);
        let compiled = compiled.unwrap();

        let mut used = BTreeSet::new();
        for part in &compiled.parts {
            for feature in &part.features {
                used.insert(feature.connection());
                match feature {
                    Feature::Hole(hole) => {
                        prop_assert!(part.bounds.contains(&hole.envelope()), "{:?} leaves part {}", hole, part.label);
                        let axis = hole.direction.axis();
                        let surface = if hole.direction.is_positive() { part.bounds.min.get(axis) } else { part.bounds.max.get(axis) };
                        prop_assert_eq!(hole.entry.get(axis), surface, "{:?} does not start on a face of {}", hole, part.label);
                        if !hole.through {
                            prop_assert!(hole.depth + rules.min_material_behind_hole <= part.bounds.extent(axis));
                        }
                    }
                    Feature::Groove(groove) => {
                        prop_assert!(part.bounds.contains(&groove.region), "groove leaves part {}", part.label);
                        prop_assert_eq!(groove.region.extent(part.thickness_axis), rules.back_groove_depth);
                    }
                }
            }
        }
        for connection in &compiled.connections {
            prop_assert!(used.contains(&connection.id), "connection {} placed nothing", connection.id.0);
        }
        prop_assert_eq!(compile(&compiled, &catalog).unwrap(), compiled);
    }
}
```

- [ ] **Step 2: Run the tests to verify they fail**

Run: `cargo test -p joinwright-joinery --test compile --test compile_props`
Expected: compile errors, for example `cannot find function compile in crate joinwright_joinery`.

- [ ] **Step 3: Write `compile`**

Add to `crates/joinwright-joinery/src/lib.rs` (merge the imports with the existing ones):

```rust
use joinwright_core::catalog::{Catalog, Rules};
use joinwright_core::connection::{Connection, Joint};
use joinwright_core::geometry::Aabb;
use joinwright_core::hardware::{HardwareId, HardwareKind};
use joinwright_core::part::Part;
use joinwright_core::piece::Piece;
use thiserror::Error;

#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum JoineryError {
    #[error("connection {} refers to a part that does not exist", .connection.0)]
    MissingPart { connection: ConnectionId },
    #[error("connection {}: unknown hardware {id:?}", .connection.0)]
    UnknownHardware { connection: ConnectionId, id: String },
    #[error("connection {}: hardware {id:?} is not a {expected}", .connection.0)]
    WrongHardwareKind { connection: ConnectionId, id: String, expected: &'static str },
    #[error("connection {}: parts {host} and {guest} do not meet as the joint needs ({problem:?})", .connection.0)]
    BadFrame { connection: ConnectionId, host: String, guest: String, problem: FrameError },
    #[error("connection {}: the joint is {length} mm long, but needs at least {min} mm", .connection.0)]
    JointTooShort { connection: ConnectionId, length: Length, min: Length },
    #[error("connection {}: back {back} does not reach into part {host}", .connection.0)]
    NoGroove { connection: ConnectionId, host: String, back: String },
    #[error("connection {}: a {depth} mm feature in part {label} leaves less than {min_behind} mm of its {available} mm", .connection.0)]
    TooDeep { connection: ConnectionId, label: String, depth: Length, available: Length, min_behind: Length },
    #[error("connection {}: the screw is too short to reach through part {label}", .connection.0)]
    ScrewTooShort { connection: ConnectionId, label: String },
}

/// Regenerates every part's holes and grooves from the piece's connections. Existing
/// features are replaced, so compiling twice gives the same piece.
pub fn compile(piece: &Piece, catalog: &Catalog) -> Result<Piece, JoineryError> {
    let center = piece.bounds().map(|b| center_of(&b)).unwrap_or(Vec3::ZERO);
    let mut placed = Vec::new();
    for connection in &piece.connections {
        placed.extend(place(piece, connection, catalog, center)?);
    }
    let mut compiled = piece.clone();
    for part in &mut compiled.parts {
        part.features.clear();
    }
    for p in placed {
        let part = compiled
            .parts
            .iter_mut()
            .find(|part| part.id == p.part)
            .expect("features are placed on parts of the piece");
        part.features.push(p.feature);
    }
    Ok(compiled)
}

fn center_of(bounds: &Aabb) -> Vec3 {
    let size = bounds.size();
    bounds.min + Vec3::new(size.x / 2, size.y / 2, size.z / 2)
}

fn place(piece: &Piece, connection: &Connection, catalog: &Catalog, center: Vec3) -> Result<Vec<Placed>, JoineryError> {
    let id = connection.id;
    let missing = || JoineryError::MissingPart { connection: id };
    let host = piece.part(connection.host).ok_or_else(missing)?;
    let guest = piece.part(connection.guest).ok_or_else(missing)?;
    let rules = &catalog.rules;
    let bad_frame = |problem| JoineryError::BadFrame {
        connection: id,
        host: host.label.clone(),
        guest: guest.label.clone(),
        problem,
    };
    let too_short = |short: TooShort| JoineryError::JointTooShort { connection: id, length: short.length, min: short.min };
    let screw_too_short = || JoineryError::ScrewTooShort { connection: id, label: host.label.clone() };

    let placed = match &connection.joint {
        Joint::CamDowel { cam, dowel } => {
            let HardwareKind::CamLock(cam_spec) = hardware(catalog, id, cam)? else {
                return Err(wrong_kind(id, cam, "cam_lock"));
            };
            let HardwareKind::Dowel(dowel_spec) = hardware(catalog, id, dowel)? else {
                return Err(wrong_kind(id, dowel, "dowel"));
            };
            let frame = edge_to_face(host, guest).map_err(bad_frame)?;
            let at = stations(frame.span.0, frame.span.1, rules).map_err(too_short)?;
            cam_dowel(&joint(id, host, guest, frame, rules, center), cam_spec, dowel_spec, &at)
        }
        Joint::Confirmat { screw } => {
            let HardwareKind::Confirmat(spec) = hardware(catalog, id, screw)? else {
                return Err(wrong_kind(id, screw, "confirmat"));
            };
            if spec.screw_length <= host.thickness() {
                return Err(screw_too_short());
            }
            let frame = edge_to_face(host, guest).map_err(bad_frame)?;
            let at = stations(frame.span.0, frame.span.1, rules).map_err(too_short)?;
            confirmat(&joint(id, host, guest, frame, rules, center), spec, &at)
        }
        Joint::BackScrews { screw } => {
            let HardwareKind::Screw(spec) = hardware(catalog, id, screw)? else {
                return Err(wrong_kind(id, screw, "screw"));
            };
            if spec.length <= host.thickness() {
                return Err(screw_too_short());
            }
            let frame = edge_to_face(host, guest).map_err(bad_frame)?;
            let at = stations(frame.span.0, frame.span.1, rules).map_err(too_short)?;
            back_screws(&joint(id, host, guest, frame, rules, center), spec, &at)
        }
        Joint::ShelfPins { pin } => {
            let HardwareKind::ShelfPin(spec) = hardware(catalog, id, pin)? else {
                return Err(wrong_kind(id, pin, "shelf_pin"));
            };
            let frame = facing(host, guest).map_err(bad_frame)?;
            shelf_pins(&joint(id, host, guest, frame, rules, center), spec).map_err(too_short)?
        }
        Joint::BackGroove => {
            let groove = back_groove(id, host, guest, rules, center).ok_or_else(|| JoineryError::NoGroove {
                connection: id,
                host: host.label.clone(),
                back: guest.label.clone(),
            })?;
            vec![groove]
        }
    };
    for p in &placed {
        check_depth(id, piece, p, rules)?;
    }
    Ok(placed)
}

fn joint<'a>(
    connection: ConnectionId,
    host: &'a Part,
    guest: &'a Part,
    frame: JointFrame,
    rules: &'a Rules,
    piece_center: Vec3,
) -> JointContext<'a> {
    JointContext { connection, host, guest, frame, rules, piece_center }
}

fn hardware<'a>(catalog: &'a Catalog, connection: ConnectionId, id: &HardwareId) -> Result<&'a HardwareKind, JoineryError> {
    catalog
        .hardware(id)
        .map(|h| &h.kind)
        .ok_or_else(|| JoineryError::UnknownHardware { connection, id: id.0.clone() })
}

fn wrong_kind(connection: ConnectionId, id: &HardwareId, expected: &'static str) -> JoineryError {
    JoineryError::WrongHardwareKind { connection, id: id.0.clone(), expected }
}

/// Rejects a blind hole or groove that leaves less than `min_material_behind_hole`.
fn check_depth(connection: ConnectionId, piece: &Piece, placed: &Placed, rules: &Rules) -> Result<(), JoineryError> {
    let part = piece.part(placed.part).expect("features are placed on parts of the piece");
    let (depth, available) = match &placed.feature {
        Feature::Hole(hole) if hole.through => return Ok(()),
        Feature::Hole(hole) => (hole.depth, part.bounds.extent(hole.direction.axis())),
        Feature::Groove(groove) => (groove.region.extent(part.thickness_axis), part.thickness()),
    };
    if depth + rules.min_material_behind_hole > available {
        return Err(JoineryError::TooDeep {
            connection,
            label: part.label.clone(),
            depth,
            available,
            min_behind: rules.min_material_behind_hole,
        });
    }
    Ok(())
}
```

- [ ] **Step 4: Run the tests to verify they pass**

Run: `cargo test -p joinwright-joinery`
Expected: PASS: 7 compile tests and the property test, plus every earlier joinery test. If a property case fails, proptest prints the smallest input. Fix the joinery, not the test, unless you can show the test's assumption is wrong.

Run: `cargo test --workspace`, `cargo clippy --workspace --all-targets -- -D warnings` and `cargo fmt --all -- --check`
Expected: all pass and clean (run `cargo fmt --all` first if needed).

- [ ] **Step 5: Commit**

```bash
git add crates/joinwright-joinery/
git commit -m "Compile every connection of a piece into features"
```

---

### Task 7: The hardware list

The hardware list counts fittings from a compiled piece's holes: one cam per housing, one dowel per dowel edge hole, one screw per pilot hole, and one pin per pin hole. Each count goes to the hardware id named by the hole's connection.

**Files:**
- Create: `crates/joinwright-output/src/hardware.rs`
- Modify: `crates/joinwright-output/src/cutlist.rs`
- Modify: `crates/joinwright-output/src/lib.rs`
- Modify: `crates/joinwright-output/Cargo.toml`
- Test: `crates/joinwright-output/tests/hardware.rs`

- [ ] **Step 1: Write the failing tests**

In `crates/joinwright-output/Cargo.toml`, add `joinwright-joinery.workspace = true` under `[dev-dependencies]`. In `crates/joinwright-output/src/lib.rs`, add `pub mod hardware;` after `pub mod cutlist;`.

`crates/joinwright-output/tests/hardware.rs`:

```rust
use joinwright_core::catalog::Catalog;
use joinwright_core::hardware::HardwareId;
use joinwright_core::material::{EdgeBandId, MaterialId};
use joinwright_core::piece::{Piece, PieceId};
use joinwright_core::template::{BackStyle, CarcassParams, Connector, Template, TopBottomStyle};
use joinwright_core::units::Length;
use joinwright_joinery::compile;
use joinwright_output::hardware::{HardwareListError, hardware_list, to_csv};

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

fn built(params: CarcassParams) -> Piece {
    Template::Carcass(params).build(PieceId(0), "Bookcase", &Catalog::builtin()).unwrap()
}

fn compiled(params: CarcassParams) -> Piece {
    compile(&built(params), &Catalog::builtin()).unwrap()
}

#[test]
fn reference_bookcase_hardware() {
    let catalog = Catalog::builtin();
    let rows = hardware_list(&[compiled(bookcase())], &catalog).unwrap();
    assert_eq!(
        to_csv(&rows),
        "hardware,name_key,quantity\n\
         cam-15,hardware-cam-15,12\n\
         dowel-8x30,hardware-dowel-8x30,12\n\
         shelf-pin-5,hardware-shelf-pin-5,8\n"
    );
}

#[test]
fn confirmat_screws_and_back_screws_are_counted() {
    let catalog = Catalog::builtin();
    let mut params = bookcase();
    params.connector = Connector::Confirmat { screw: HardwareId::new("confirmat-7x50") };
    params.back = BackStyle::Applied {
        material: MaterialId::new("hdf-3"),
        screw: HardwareId::new("screw-3.5x16"),
    };
    params.adjustable_shelves.clear();
    let rows = hardware_list(&[compiled(params)], &catalog).unwrap();
    assert_eq!(
        to_csv(&rows),
        "hardware,name_key,quantity\n\
         confirmat-7x50,hardware-confirmat-7x50,12\n\
         screw-3.5x16,hardware-screw-3-5x16,24\n"
    );
}

#[test]
fn several_pieces_add_up() {
    let catalog = Catalog::builtin();
    let one = compiled(bookcase());
    let rows = hardware_list(&[one.clone(), one], &catalog).unwrap();
    let cams = rows.iter().find(|r| r.hardware == HardwareId::new("cam-15")).unwrap();
    assert_eq!(cams.quantity, 24);
}

#[test]
fn a_piece_without_joinery_needs_no_hardware() {
    let rows = hardware_list(&[built(bookcase())], &Catalog::builtin()).unwrap();
    assert!(rows.is_empty());
}

#[test]
fn reports_a_hole_for_a_missing_connection() {
    let mut piece = compiled(bookcase());
    piece.connections.clear();
    assert_eq!(
        hardware_list(&[piece], &Catalog::builtin()),
        Err(HardwareListError::MissingConnection { piece: "Bookcase".to_string(), connection: 0 })
    );
}
```

- [ ] **Step 2: Run the tests to verify they fail**

Run: `cargo test -p joinwright-output --test hardware`
Expected: compile error, `file not found for module hardware`.

- [ ] **Step 3: Share the CSV quoting**

In `crates/joinwright-output/src/cutlist.rs`, change `fn csv_field` to `pub(crate) fn csv_field`.

- [ ] **Step 4: Write the hardware list**

`crates/joinwright-output/src/hardware.rs`:

```rust
//! The hardware list: every fitting a piece needs, counted from its drilled holes.

use crate::cutlist::csv_field;
use joinwright_core::catalog::Catalog;
use joinwright_core::connection::Joint;
use joinwright_core::feature::{Feature, HoleKind};
use joinwright_core::hardware::HardwareId;
use joinwright_core::piece::Piece;
use std::collections::BTreeMap;
use thiserror::Error;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HardwareRow {
    pub hardware: HardwareId,
    /// Translation key for the display name.
    pub name_key: String,
    pub quantity: u32,
}

#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum HardwareListError {
    #[error("piece {piece:?} has a hole for connection {connection}, which does not exist")]
    MissingConnection { piece: String, connection: u32 },
    #[error("hardware {0:?} is not in the catalog")]
    UnknownHardware(String),
}

/// Counts the fittings in compiled pieces, sorted by hardware id. Pieces that were not
/// compiled have no holes, so they count nothing.
pub fn hardware_list(pieces: &[Piece], catalog: &Catalog) -> Result<Vec<HardwareRow>, HardwareListError> {
    let mut counts: BTreeMap<HardwareId, u32> = BTreeMap::new();
    for piece in pieces {
        for part in &piece.parts {
            for feature in &part.features {
                let Feature::Hole(hole) = feature else { continue };
                let connection = piece
                    .connections
                    .iter()
                    .find(|c| c.id == hole.connection)
                    .ok_or_else(|| HardwareListError::MissingConnection {
                        piece: piece.name.clone(),
                        connection: hole.connection.0,
                    })?;
                if let Some(id) = fitting(&connection.joint, hole.kind) {
                    *counts.entry(id.clone()).or_default() += 1;
                }
            }
        }
    }
    counts
        .into_iter()
        .map(|(hardware, quantity)| {
            let name_key = catalog
                .hardware(&hardware)
                .ok_or_else(|| HardwareListError::UnknownHardware(hardware.0.clone()))?
                .name_key
                .clone();
            Ok(HardwareRow { hardware, name_key, quantity })
        })
        .collect()
}

/// The fitting a hole stands for, when it is the one hole counted per fitting.
fn fitting(joint: &Joint, kind: HoleKind) -> Option<&HardwareId> {
    match (joint, kind) {
        (Joint::CamDowel { cam, .. }, HoleKind::CamHousing) => Some(cam),
        (Joint::CamDowel { dowel, .. }, HoleKind::DowelEdge) => Some(dowel),
        (Joint::Confirmat { screw }, HoleKind::ConfirmatPilot) => Some(screw),
        (Joint::BackScrews { screw }, HoleKind::ScrewPilot) => Some(screw),
        (Joint::ShelfPins { pin }, HoleKind::ShelfPin) => Some(pin),
        _ => None,
    }
}

/// Writes the hardware list as CSV.
pub fn to_csv(rows: &[HardwareRow]) -> String {
    let mut out = String::from("hardware,name_key,quantity\n");
    for row in rows {
        out.push_str(&format!("{},{},{}\n", csv_field(&row.hardware.0), csv_field(&row.name_key), row.quantity));
    }
    out
}
```

- [ ] **Step 5: Run the tests to verify they pass**

Run: `cargo test -p joinwright-output`
Expected: PASS: 5 hardware tests, plus the cut list tests.

Run: `cargo test --workspace`, `cargo clippy --workspace --all-targets -- -D warnings` and `cargo fmt --all -- --check`
Expected: all pass and clean.

- [ ] **Step 6: Commit**

```bash
git add crates/joinwright-output/ Cargo.lock
git commit -m "Count the hardware list from drilled holes"
```

---

## Done when

- `cargo test --workspace`, `cargo clippy --workspace --all-targets -- -D warnings` and `cargo fmt --all -- --check` all pass.
- The reference bookcase compiles into exactly the features in Task 6, and its hardware list is exactly the CSV in Task 7.
- Every carcass the template accepts compiles, with every hole inside its part and starting on a face, every groove 8 mm deep, and nothing too deep.

Next: plan 1B2 (validators and the command engine), written against this code.
