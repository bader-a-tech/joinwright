# Phase 1A: core model and carcass template

> Work through the tasks in order. Each step is a checkbox; I tick it when it's done. Every task ends with a commit.

**Goal:** A bookcase or wardrobe carcass described in JSON resolves into exact parts and connections, and produces an exact cut list.

**Architecture:** A Cargo workspace with two crates. `joinwright-core` holds exact units (integer micrometers), axis-aligned geometry, the material and hardware catalog, the furniture model, the carcass template and the project file. `joinwright-output` turns resolved pieces into a cut list and CSV. No geometry kernel, joinery or validators yet; those come in plans 1B and 1C.

**Tech stack:** Rust 2024 edition, `serde` and `serde_json`, `thiserror`, `proptest` for property tests.

**Conventions used throughout:**

- All lengths are `Length` values in whole micrometers. In JSON they are millimeter strings such as `"18"` or `"18.5"`, so files are readable and exact.
- Piece frame: X runs left to right, Y front to back (front at `y = 0`), Z upward (floor at `z = 0`).
- A connection's **host** is the part whose face receives the joint. The **guest** is the part whose edge meets that face.
- Commit messages are short and in my voice. No co-author lines.

---

## File structure

```
Cargo.toml                                   workspace manifest
crates/joinwright-core/
  Cargo.toml
  catalog/builtin.json                       built-in materials, edge bands, hardware, rules
  src/lib.rs                                 module list
  src/units.rs                               Length: exact micrometers, parsing, display
  src/geometry.rs                            Axis, Direction, Vec3, Aabb
  src/material.rs                            Material, EdgeBand and their ids
  src/hardware.rs                            Hardware and per-kind specs
  src/catalog.rs                             Catalog, Rules, loading and lookup
  src/part.rs                                Part, PartId, Role
  src/connection.rs                          Connection, ConnectionId, Joint
  src/piece.rs                               Piece, PieceId
  src/label.rs                               letter labels A, B, ... Z, AA
  src/template/mod.rs                        Template enum, TemplateError
  src/template/carcass.rs                    the carcass template
  src/project.rs                             Project file: decisions only, resolve
  tests/docs_style.rs                        fails on em or en dashes in docs
  tests/carcass.rs                           carcass template behavior
  tests/carcass_props.rs                     property tests for any carcass
  tests/project.rs                           project file round trip and errors
crates/joinwright-output/
  Cargo.toml
  src/lib.rs                                 module list
  src/cutlist.rs                             cut list rows and CSV
  tests/cutlist.rs                           reference bookcase cut list
```

---

### Task 1: Workspace scaffold and docs style guard

**Files:**
- Create: `Cargo.toml`
- Create: `crates/joinwright-core/Cargo.toml`
- Create: `crates/joinwright-core/src/lib.rs`
- Create: `crates/joinwright-output/Cargo.toml`
- Create: `crates/joinwright-output/src/lib.rs`
- Test: `crates/joinwright-core/tests/docs_style.rs`

- [x] **Step 1: Write the workspace manifest**

`Cargo.toml`:

```toml
[workspace]
resolver = "3"
members = ["crates/joinwright-core", "crates/joinwright-output"]

[workspace.package]
version = "0.1.0"
edition = "2024"
rust-version = "1.88"
license = "MIT OR Apache-2.0"
repository = "https://github.com/bader-a-tech/joinwright"
authors = ["Bader Aldoseri"]

[workspace.dependencies]
joinwright-core = { path = "crates/joinwright-core" }
serde = { version = "1", features = ["derive"] }
serde_json = "1"
thiserror = "2"
proptest = "1"
```

- [x] **Step 2: Write the two crate manifests and empty libraries**

`crates/joinwright-core/Cargo.toml`:

```toml
[package]
name = "joinwright-core"
description = "Furniture model, exact units and templates for Joinwright"
version.workspace = true
edition.workspace = true
rust-version.workspace = true
license.workspace = true
repository.workspace = true
authors.workspace = true

[dependencies]
serde.workspace = true
serde_json.workspace = true
thiserror.workspace = true

[dev-dependencies]
proptest.workspace = true
```

`crates/joinwright-core/src/lib.rs`:

```rust
//! Furniture model, exact units and templates for Joinwright.
```

`crates/joinwright-output/Cargo.toml`:

```toml
[package]
name = "joinwright-output"
description = "Cut lists and other workshop outputs for Joinwright"
version.workspace = true
edition.workspace = true
rust-version.workspace = true
license.workspace = true
repository.workspace = true
authors.workspace = true

[dependencies]
joinwright-core.workspace = true
thiserror.workspace = true
```

`crates/joinwright-output/src/lib.rs`:

```rust
//! Cut lists and other workshop outputs for Joinwright.
```

- [x] **Step 3: Write the docs style test**

`crates/joinwright-core/tests/docs_style.rs`:

```rust
use std::fs;
use std::path::{Path, PathBuf};

fn repo_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .canonicalize()
        .expect("repo root exists")
}

fn markdown_files(dir: &Path, out: &mut Vec<PathBuf>) {
    for entry in fs::read_dir(dir).expect("docs directory is readable") {
        let path = entry.expect("directory entry").path();
        if path.is_dir() {
            markdown_files(&path, out);
        } else if path.extension().is_some_and(|ext| ext == "md") {
            out.push(path);
        }
    }
}

#[test]
fn docs_contain_no_em_or_en_dashes() {
    let root = repo_root();
    let mut files = vec![root.join("README.md")];
    markdown_files(&root.join("docs"), &mut files);

    let mut offenders = Vec::new();
    for file in files {
        let text = fs::read_to_string(&file).expect("markdown is UTF-8");
        for (index, line) in text.lines().enumerate() {
            if line.contains('\u{2013}') || line.contains('\u{2014}') {
                offenders.push(format!("{}:{}", file.display(), index + 1));
            }
        }
    }
    assert!(offenders.is_empty(), "em or en dashes found:\n{}", offenders.join("\n"));
}
```

- [x] **Step 4: Build and run the test**

Run: `cargo test -p joinwright-core --test docs_style`
Expected: PASS, `1 passed`. The docs are already clean, so this test is a guard for the future.

- [x] **Step 5: Commit**

```bash
git add Cargo.toml crates/
git commit -m "Set up the Cargo workspace and a docs style check"
```

---

### Task 2: Exact lengths

**Files:**
- Create: `crates/joinwright-core/src/units.rs`
- Modify: `crates/joinwright-core/src/lib.rs`

- [x] **Step 1: Write the failing tests**

Add to `crates/joinwright-core/src/lib.rs`:

```rust
pub mod units;
```

Create `crates/joinwright-core/src/units.rs` with only the tests for now:

```rust
#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    #[test]
    fn parses_whole_and_decimal_millimeters() {
        assert_eq!(Length::parse_mm("18"), Ok(Length::from_um(18_000)));
        assert_eq!(Length::parse_mm("18.5"), Ok(Length::from_um(18_500)));
        assert_eq!(Length::parse_mm("0.4"), Ok(Length::from_um(400)));
        assert_eq!(Length::parse_mm(".5"), Ok(Length::from_um(500)));
        assert_eq!(Length::parse_mm("-2.25"), Ok(Length::from_um(-2_250)));
        assert_eq!(Length::parse_mm(" 600 "), Ok(Length::mm(600)));
    }

    #[test]
    fn rejects_bad_input() {
        assert_eq!(Length::parse_mm(""), Err(ParseLengthError::Empty));
        for bad in ["abc", "-", ".", "1.2.3", "1,5", "12mm"] {
            assert!(matches!(Length::parse_mm(bad), Err(ParseLengthError::Invalid(_))), "{bad}");
        }
        assert!(matches!(Length::parse_mm("1.2345"), Err(ParseLengthError::TooPrecise(_))));
        assert!(matches!(
            Length::parse_mm("99999999999999999"),
            Err(ParseLengthError::Invalid(_))
        ));
    }

    #[test]
    fn displays_as_trimmed_millimeters() {
        assert_eq!(Length::from_um(18_000).to_string(), "18");
        assert_eq!(Length::from_um(18_500).to_string(), "18.5");
        assert_eq!(Length::from_um(400).to_string(), "0.4");
        assert_eq!(Length::from_um(-2_250).to_string(), "-2.25");
        assert_eq!(Length::from_um(1).to_string(), "0.001");
        assert_eq!(Length::ZERO.to_string(), "0");
    }

    #[test]
    fn arithmetic_is_exact() {
        assert_eq!(Length::mm(800) - Length::mm(18) * 2, Length::mm(764));
        assert_eq!(Length::mm(5) / 2, Length::tenth_mm(25));
        assert_eq!(-Length::mm(3), Length::mm(-3));
        let mut total = Length::ZERO;
        total += Length::mm(10);
        total -= Length::mm(4);
        assert_eq!(total, Length::mm(6));
    }

    #[test]
    fn serializes_as_millimeter_strings() {
        let json = serde_json::to_string(&Length::from_um(18_500)).unwrap();
        assert_eq!(json, "\"18.5\"");
        let back: Length = serde_json::from_str("\"18.5\"").unwrap();
        assert_eq!(back, Length::from_um(18_500));
        assert!(serde_json::from_str::<Length>("18.5").is_err());
    }

    proptest! {
        #[test]
        fn display_then_parse_round_trips(um in -1_000_000_000_000i64..1_000_000_000_000i64) {
            let length = Length::from_um(um);
            prop_assert_eq!(Length::parse_mm(&length.to_string()), Ok(length));
        }
    }
}
```

- [x] **Step 2: Run the tests to verify they fail**

Run: `cargo test -p joinwright-core units`
Expected: compile error, `cannot find type Length in this scope`.

- [x] **Step 3: Write the implementation**

Add above the test module in `crates/joinwright-core/src/units.rs`:

```rust
//! Exact lengths stored as whole micrometers.

use serde::{Deserialize, Deserializer, Serialize, Serializer};
use std::fmt;
use std::ops::{Add, AddAssign, Div, Mul, Neg, Sub, SubAssign};
use thiserror::Error;

const UM_PER_MM: i64 = 1000;

/// A length stored as whole micrometers. No floating point is ever involved.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Default)]
pub struct Length(i64);

#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum ParseLengthError {
    #[error("empty length")]
    Empty,
    #[error("invalid length {0:?}: expected millimeters such as 18 or 18.5")]
    Invalid(String),
    #[error("length {0:?} is more precise than 1 micrometer")]
    TooPrecise(String),
}

impl Length {
    pub const ZERO: Length = Length(0);

    pub const fn from_um(um: i64) -> Self {
        Length(um)
    }

    pub const fn mm(mm: i64) -> Self {
        Length(mm * UM_PER_MM)
    }

    /// Tenths of a millimeter: `Length::tenth_mm(25)` is 2.5 mm.
    pub const fn tenth_mm(tenths: i64) -> Self {
        Length(tenths * 100)
    }

    pub const fn um(self) -> i64 {
        self.0
    }

    /// Parses decimal millimeters such as "18", "18.5" or "-0.25" exactly.
    pub fn parse_mm(text: &str) -> Result<Self, ParseLengthError> {
        let text = text.trim();
        if text.is_empty() {
            return Err(ParseLengthError::Empty);
        }
        let invalid = || ParseLengthError::Invalid(text.to_string());
        let (negative, digits) = match text.strip_prefix('-') {
            Some(rest) => (true, rest),
            None => (false, text),
        };
        let (whole, frac) = digits.split_once('.').unwrap_or((digits, ""));
        let all_digits = |part: &str| part.chars().all(|c| c.is_ascii_digit());
        if (whole.is_empty() && frac.is_empty()) || !all_digits(whole) || !all_digits(frac) {
            return Err(invalid());
        }
        if frac.len() > 3 {
            return Err(ParseLengthError::TooPrecise(text.to_string()));
        }
        let whole_um = if whole.is_empty() {
            0
        } else {
            whole
                .parse::<i64>()
                .ok()
                .and_then(|mm| mm.checked_mul(UM_PER_MM))
                .ok_or_else(invalid)?
        };
        let frac_um = if frac.is_empty() {
            0
        } else {
            format!("{frac:0<3}").parse::<i64>().map_err(|_| invalid())?
        };
        let um = whole_um.checked_add(frac_um).ok_or_else(invalid)?;
        Ok(Length(if negative { -um } else { um }))
    }
}

impl fmt::Display for Length {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let sign = if self.0 < 0 { "-" } else { "" };
        let abs = self.0.unsigned_abs();
        let whole = abs / 1000;
        let frac = abs % 1000;
        if frac == 0 {
            write!(f, "{sign}{whole}")
        } else {
            let frac = format!("{frac:03}");
            write!(f, "{sign}{whole}.{}", frac.trim_end_matches('0'))
        }
    }
}

impl Serialize for Length {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(&self.to_string())
    }
}

impl<'de> Deserialize<'de> for Length {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let text = String::deserialize(deserializer)?;
        Length::parse_mm(&text).map_err(serde::de::Error::custom)
    }
}

impl Add for Length {
    type Output = Length;
    fn add(self, other: Length) -> Length {
        Length(self.0 + other.0)
    }
}

impl Sub for Length {
    type Output = Length;
    fn sub(self, other: Length) -> Length {
        Length(self.0 - other.0)
    }
}

impl AddAssign for Length {
    fn add_assign(&mut self, other: Length) {
        self.0 += other.0;
    }
}

impl SubAssign for Length {
    fn sub_assign(&mut self, other: Length) {
        self.0 -= other.0;
    }
}

impl Neg for Length {
    type Output = Length;
    fn neg(self) -> Length {
        Length(-self.0)
    }
}

impl Mul<i64> for Length {
    type Output = Length;
    fn mul(self, factor: i64) -> Length {
        Length(self.0 * factor)
    }
}

/// Integer division in micrometers. It truncates, so only divide where the result is exact.
impl Div<i64> for Length {
    type Output = Length;
    fn div(self, divisor: i64) -> Length {
        Length(self.0 / divisor)
    }
}
```

- [x] **Step 4: Run the tests to verify they pass**

Run: `cargo test -p joinwright-core units`
Expected: PASS, 6 tests.

- [x] **Step 5: Commit**

```bash
git add crates/joinwright-core/src/units.rs crates/joinwright-core/src/lib.rs
git commit -m "Add the exact Length type"
```

---

### Task 3: Axis-aligned geometry

**Files:**
- Create: `crates/joinwright-core/src/geometry.rs`
- Modify: `crates/joinwright-core/src/lib.rs`

- [x] **Step 1: Write the failing tests**

Add to `crates/joinwright-core/src/lib.rs`:

```rust
pub mod geometry;
```

Create `crates/joinwright-core/src/geometry.rs` with the tests:

```rust
#[cfg(test)]
mod tests {
    use super::*;

    fn bx(min: (i64, i64, i64), max: (i64, i64, i64)) -> Aabb {
        Aabb::from_corners(Vec3::mm(min.0, min.1, min.2), Vec3::mm(max.0, max.1, max.2))
    }

    #[test]
    fn from_corners_orders_min_and_max() {
        let b = Aabb::from_corners(Vec3::mm(10, 0, 5), Vec3::mm(0, 20, 0));
        assert_eq!(b.min, Vec3::mm(0, 0, 0));
        assert_eq!(b.max, Vec3::mm(10, 20, 5));
    }

    #[test]
    fn extent_and_size() {
        let b = bx((0, 0, 0), (18, 300, 2000));
        assert_eq!(b.extent(Axis::Z), Length::mm(2000));
        assert_eq!(b.size(), Vec3::mm(18, 300, 2000));
    }

    #[test]
    fn overlapping_boxes_overlap() {
        assert!(bx((0, 0, 0), (10, 10, 10)).overlaps(&bx((5, 5, 5), (15, 15, 15))));
    }

    #[test]
    fn boxes_that_only_touch_do_not_overlap() {
        let side = bx((0, 0, 0), (18, 300, 2000));
        let bottom = bx((18, 0, 0), (782, 300, 18));
        assert!(!side.overlaps(&bottom));
        assert!(!bottom.overlaps(&side));
    }

    #[test]
    fn separate_boxes_do_not_overlap() {
        assert!(!bx((0, 0, 0), (10, 10, 10)).overlaps(&bx((20, 0, 0), (30, 10, 10))));
    }

    #[test]
    fn contains_is_inclusive_of_faces() {
        let outer = bx((0, 0, 0), (800, 300, 2000));
        assert!(outer.contains(&bx((0, 0, 0), (18, 300, 2000))));
        assert!(!outer.contains(&bx((0, 0, 0), (18, 301, 2000))));
    }

    #[test]
    fn vec3_get_and_with() {
        let v = Vec3::mm(1, 2, 3);
        assert_eq!(v.get(Axis::Y), Length::mm(2));
        assert_eq!(v.with(Axis::Z, Length::mm(9)), Vec3::mm(1, 2, 9));
        assert_eq!(v + Vec3::mm(1, 1, 1), Vec3::mm(2, 3, 4));
        assert_eq!(v - Vec3::mm(1, 1, 1), Vec3::mm(0, 1, 2));
    }

    #[test]
    fn direction_helpers() {
        assert_eq!(Direction::NegY.axis(), Axis::Y);
        assert!(!Direction::NegY.is_positive());
        assert_eq!(Direction::NegY.opposite(), Direction::PosY);
        assert_eq!(Direction::along(Axis::Z, true), Direction::PosZ);
    }

    #[test]
    fn directions_serialize_in_snake_case() {
        assert_eq!(serde_json::to_string(&Direction::NegY).unwrap(), "\"neg_y\"");
        assert_eq!(serde_json::to_string(&Axis::X).unwrap(), "\"x\"");
    }
}
```

- [x] **Step 2: Run the tests to verify they fail**

Run: `cargo test -p joinwright-core geometry`
Expected: compile error, `cannot find type Aabb in this scope`.

- [x] **Step 3: Write the implementation**

Add above the test module in `crates/joinwright-core/src/geometry.rs`:

```rust
//! Axis-aligned geometry in exact lengths.

use crate::units::Length;
use serde::{Deserialize, Serialize};
use std::ops::{Add, Sub};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Axis {
    X,
    Y,
    Z,
}

impl Axis {
    pub const ALL: [Axis; 3] = [Axis::X, Axis::Y, Axis::Z];
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Direction {
    PosX,
    NegX,
    PosY,
    NegY,
    PosZ,
    NegZ,
}

impl Direction {
    pub const ALL: [Direction; 6] = [
        Direction::PosX,
        Direction::NegX,
        Direction::PosY,
        Direction::NegY,
        Direction::PosZ,
        Direction::NegZ,
    ];

    pub fn along(axis: Axis, positive: bool) -> Direction {
        match (axis, positive) {
            (Axis::X, true) => Direction::PosX,
            (Axis::X, false) => Direction::NegX,
            (Axis::Y, true) => Direction::PosY,
            (Axis::Y, false) => Direction::NegY,
            (Axis::Z, true) => Direction::PosZ,
            (Axis::Z, false) => Direction::NegZ,
        }
    }

    pub fn axis(self) -> Axis {
        match self {
            Direction::PosX | Direction::NegX => Axis::X,
            Direction::PosY | Direction::NegY => Axis::Y,
            Direction::PosZ | Direction::NegZ => Axis::Z,
        }
    }

    pub fn is_positive(self) -> bool {
        matches!(self, Direction::PosX | Direction::PosY | Direction::PosZ)
    }

    pub fn opposite(self) -> Direction {
        Direction::along(self.axis(), !self.is_positive())
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
pub struct Vec3 {
    pub x: Length,
    pub y: Length,
    pub z: Length,
}

impl Vec3 {
    pub const ZERO: Vec3 = Vec3::new(Length::ZERO, Length::ZERO, Length::ZERO);

    pub const fn new(x: Length, y: Length, z: Length) -> Self {
        Vec3 { x, y, z }
    }

    pub const fn mm(x: i64, y: i64, z: i64) -> Self {
        Vec3::new(Length::mm(x), Length::mm(y), Length::mm(z))
    }

    pub fn get(self, axis: Axis) -> Length {
        match axis {
            Axis::X => self.x,
            Axis::Y => self.y,
            Axis::Z => self.z,
        }
    }

    pub fn with(mut self, axis: Axis, value: Length) -> Self {
        match axis {
            Axis::X => self.x = value,
            Axis::Y => self.y = value,
            Axis::Z => self.z = value,
        }
        self
    }
}

impl Add for Vec3 {
    type Output = Vec3;
    fn add(self, other: Vec3) -> Vec3 {
        Vec3::new(self.x + other.x, self.y + other.y, self.z + other.z)
    }
}

impl Sub for Vec3 {
    type Output = Vec3;
    fn sub(self, other: Vec3) -> Vec3 {
        Vec3::new(self.x - other.x, self.y - other.y, self.z - other.z)
    }
}

/// An axis-aligned box. Boxes that only touch along a face do not overlap.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct Aabb {
    pub min: Vec3,
    pub max: Vec3,
}

impl Aabb {
    /// Builds a box from two opposite corners given in any order.
    pub fn from_corners(a: Vec3, b: Vec3) -> Self {
        Aabb {
            min: Vec3::new(a.x.min(b.x), a.y.min(b.y), a.z.min(b.z)),
            max: Vec3::new(a.x.max(b.x), a.y.max(b.y), a.z.max(b.z)),
        }
    }

    pub fn extent(&self, axis: Axis) -> Length {
        self.max.get(axis) - self.min.get(axis)
    }

    pub fn size(&self) -> Vec3 {
        self.max - self.min
    }

    /// True when the two boxes share some volume.
    pub fn overlaps(&self, other: &Aabb) -> bool {
        Axis::ALL.iter().all(|&axis| {
            self.min.get(axis) < other.max.get(axis) && other.min.get(axis) < self.max.get(axis)
        })
    }

    /// True when `other` lies entirely inside this box, faces included.
    pub fn contains(&self, other: &Aabb) -> bool {
        Axis::ALL.iter().all(|&axis| {
            self.min.get(axis) <= other.min.get(axis) && other.max.get(axis) <= self.max.get(axis)
        })
    }
}
```

- [x] **Step 4: Run the tests to verify they pass**

Run: `cargo test -p joinwright-core geometry`
Expected: PASS, 9 tests.

- [x] **Step 5: Commit**

```bash
git add crates/joinwright-core/src/geometry.rs crates/joinwright-core/src/lib.rs
git commit -m "Add axis-aligned geometry types"
```

---

### Task 4: Materials, hardware and the built-in catalog

**Files:**
- Create: `crates/joinwright-core/src/material.rs`
- Create: `crates/joinwright-core/src/hardware.rs`
- Create: `crates/joinwright-core/src/catalog.rs`
- Create: `crates/joinwright-core/catalog/builtin.json`
- Modify: `crates/joinwright-core/src/lib.rs`

The numbers in `builtin.json` are sensible defaults. They are data, so anyone can change them without a code change.

- [x] **Step 1: Write the built-in catalog data**

`crates/joinwright-core/catalog/builtin.json`:

```json
{
  "version": "2026.11.0",
  "materials": [
    {
      "id": "melamine-white-18", "name_key": "material-melamine-white-18", "kind": "chipboard",
      "thickness": "18", "sheet_length": "2800", "sheet_width": "2070", "grain": "none",
      "elastic_modulus_mpa": 3000, "density_kg_m3": 650
    },
    {
      "id": "birch-ply-18", "name_key": "material-birch-ply-18", "kind": "plywood",
      "thickness": "18", "sheet_length": "2440", "sheet_width": "1220", "grain": "along_sheet_length",
      "elastic_modulus_mpa": 7000, "density_kg_m3": 680
    },
    {
      "id": "hdf-3", "name_key": "material-hdf-3", "kind": "hdf",
      "thickness": "3", "sheet_length": "2800", "sheet_width": "2070", "grain": "none",
      "elastic_modulus_mpa": 4000, "density_kg_m3": 850
    }
  ],
  "edge_bands": [
    { "id": "pvc-0.4", "name_key": "edge-band-pvc-0-4", "thickness": "0.4" },
    { "id": "pvc-2", "name_key": "edge-band-pvc-2", "thickness": "2" }
  ],
  "hardware": [
    {
      "id": "cam-15", "name_key": "hardware-cam-15", "kind": "cam_lock",
      "housing_diameter": "15", "housing_depth": "13", "housing_setback": "24",
      "bolt_face_hole_diameter": "5", "bolt_face_hole_depth": "11", "bolt_edge_hole_diameter": "8",
      "min_board_thickness": "16", "max_board_thickness": "19"
    },
    {
      "id": "dowel-8x30", "name_key": "hardware-dowel-8x30", "kind": "dowel",
      "diameter": "8", "length": "30", "face_hole_depth": "12", "edge_hole_depth": "19"
    },
    {
      "id": "confirmat-7x50", "name_key": "hardware-confirmat-7x50", "kind": "confirmat",
      "face_hole_diameter": "7", "edge_hole_diameter": "5", "screw_length": "50", "edge_hole_extra": "2",
      "min_board_thickness": "16", "max_board_thickness": "19"
    },
    {
      "id": "shelf-pin-5", "name_key": "hardware-shelf-pin-5", "kind": "shelf_pin",
      "hole_diameter": "5", "hole_depth": "10"
    },
    {
      "id": "screw-3.5x16", "name_key": "hardware-screw-3-5x16", "kind": "screw",
      "diameter": "3.5", "length": "16", "pilot_diameter": "2"
    }
  ],
  "rules": {
    "system32_pitch": "32",
    "system32_front_setback": "37",
    "pin_grid_start": "32",
    "min_hole_edge_distance": "8",
    "min_material_behind_hole": "4",
    "back_groove_depth": "8",
    "back_groove_extra_width": "1",
    "back_groove_setback": "10",
    "back_panel_clearance": "1",
    "shelf_clearance": "1",
    "max_connector_spacing": "300"
  }
}
```

- [x] **Step 2: Write the failing tests**

Add to `crates/joinwright-core/src/lib.rs`:

```rust
pub mod catalog;
pub mod hardware;
pub mod material;
```

Create `crates/joinwright-core/src/catalog.rs` with the tests:

```rust
#[cfg(test)]
mod tests {
    use super::*;
    use crate::hardware::{HardwareId, HardwareKind};
    use crate::material::{EdgeBandId, Grain, MaterialId};
    use crate::units::Length;

    #[test]
    fn builtin_catalog_loads() {
        let catalog = Catalog::builtin();
        assert_eq!(catalog.version, "2026.11.0");
        assert_eq!(catalog.materials.len(), 3);
        assert_eq!(catalog.rules.system32_pitch, Length::mm(32));
    }

    #[test]
    fn looks_up_materials_edge_bands_and_hardware() {
        let catalog = Catalog::builtin();
        let melamine = catalog.material(&MaterialId::new("melamine-white-18")).unwrap();
        assert_eq!(melamine.thickness, Length::mm(18));
        assert_eq!(melamine.grain, Grain::None);
        let band = catalog.edge_band(&EdgeBandId::new("pvc-0.4")).unwrap();
        assert_eq!(band.thickness, Length::from_um(400));
        let cam = catalog.hardware(&HardwareId::new("cam-15")).unwrap();
        match &cam.kind {
            HardwareKind::CamLock(spec) => assert_eq!(spec.housing_diameter, Length::mm(15)),
            other => panic!("expected a cam lock, got {other:?}"),
        }
        assert_eq!(cam.kind.name(), "cam_lock");
        assert!(catalog.material(&MaterialId::new("oak-40")).is_none());
    }

    #[test]
    fn round_trips_through_json() {
        let catalog = Catalog::builtin();
        let json = serde_json::to_string(&catalog).unwrap();
        assert_eq!(Catalog::from_json(&json).unwrap(), catalog);
    }

    #[test]
    fn rejects_duplicate_ids() {
        let mut catalog = Catalog::builtin();
        let copy = catalog.materials[0].clone();
        catalog.materials.push(copy);
        let json = serde_json::to_string(&catalog).unwrap();
        assert!(matches!(
            Catalog::from_json(&json),
            Err(CatalogError::DuplicateId(id)) if id == "melamine-white-18"
        ));
    }
}
```

- [x] **Step 3: Run the tests to verify they fail**

Run: `cargo test -p joinwright-core catalog`
Expected: compile errors, for example `cannot find type Catalog in this scope` and unresolved imports from `crate::material`.

- [x] **Step 4: Write the material types**

`crates/joinwright-core/src/material.rs`:

```rust
//! Sheet materials and edge banding.

use crate::units::Length;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(transparent)]
pub struct MaterialId(pub String);

impl MaterialId {
    pub fn new(id: &str) -> Self {
        MaterialId(id.to_string())
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MaterialKind {
    Chipboard,
    Plywood,
    Hdf,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Grain {
    None,
    AlongSheetLength,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Material {
    pub id: MaterialId,
    /// Translation key for the display name.
    pub name_key: String,
    pub kind: MaterialKind,
    pub thickness: Length,
    pub sheet_length: Length,
    pub sheet_width: Length,
    pub grain: Grain,
    /// Modulus of elasticity in megapascals, used for shelf sag estimates.
    pub elastic_modulus_mpa: u32,
    pub density_kg_m3: u32,
}

#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(transparent)]
pub struct EdgeBandId(pub String);

impl EdgeBandId {
    pub fn new(id: &str) -> Self {
        EdgeBandId(id.to_string())
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct EdgeBand {
    pub id: EdgeBandId,
    pub name_key: String,
    pub thickness: Length,
}
```

- [x] **Step 5: Write the hardware types**

`crates/joinwright-core/src/hardware.rs`:

```rust
//! Fittings and their drilling specifications.

use crate::units::Length;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(transparent)]
pub struct HardwareId(pub String);

impl HardwareId {
    pub fn new(id: &str) -> Self {
        HardwareId(id.to_string())
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CamLockSpec {
    pub housing_diameter: Length,
    pub housing_depth: Length,
    /// Distance from the guest's end edge to the center of the cam housing.
    pub housing_setback: Length,
    pub bolt_face_hole_diameter: Length,
    pub bolt_face_hole_depth: Length,
    pub bolt_edge_hole_diameter: Length,
    pub min_board_thickness: Length,
    pub max_board_thickness: Length,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DowelSpec {
    pub diameter: Length,
    pub length: Length,
    pub face_hole_depth: Length,
    pub edge_hole_depth: Length,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ConfirmatSpec {
    pub face_hole_diameter: Length,
    pub edge_hole_diameter: Length,
    pub screw_length: Length,
    /// Extra pilot depth beyond the screw tip.
    pub edge_hole_extra: Length,
    pub min_board_thickness: Length,
    pub max_board_thickness: Length,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ShelfPinSpec {
    pub hole_diameter: Length,
    pub hole_depth: Length,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ScrewSpec {
    pub diameter: Length,
    pub length: Length,
    pub pilot_diameter: Length,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum HardwareKind {
    CamLock(CamLockSpec),
    Dowel(DowelSpec),
    Confirmat(ConfirmatSpec),
    ShelfPin(ShelfPinSpec),
    Screw(ScrewSpec),
}

impl HardwareKind {
    /// The same snake case name used in the catalog JSON.
    pub fn name(&self) -> &'static str {
        match self {
            HardwareKind::CamLock(_) => "cam_lock",
            HardwareKind::Dowel(_) => "dowel",
            HardwareKind::Confirmat(_) => "confirmat",
            HardwareKind::ShelfPin(_) => "shelf_pin",
            HardwareKind::Screw(_) => "screw",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Hardware {
    pub id: HardwareId,
    /// Translation key for the display name.
    pub name_key: String,
    #[serde(flatten)]
    pub kind: HardwareKind,
}
```

- [x] **Step 6: Write the catalog**

Add above the test module in `crates/joinwright-core/src/catalog.rs`:

```rust
//! The catalog of materials, edge bands, hardware and joinery rules.

use crate::hardware::{Hardware, HardwareId};
use crate::material::{EdgeBand, EdgeBandId, Material, MaterialId};
use crate::units::Length;
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;
use thiserror::Error;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Rules {
    pub system32_pitch: Length,
    pub system32_front_setback: Length,
    /// Height of the first shelf pin hole above the top face of the bottom panel.
    pub pin_grid_start: Length,
    pub min_hole_edge_distance: Length,
    pub min_material_behind_hole: Length,
    pub back_groove_depth: Length,
    /// Groove width minus back panel thickness.
    pub back_groove_extra_width: Length,
    /// Distance from the back edge of the carcass to the back face of the groove.
    pub back_groove_setback: Length,
    /// Gap between the back panel edge and the bottom of the groove.
    pub back_panel_clearance: Length,
    /// Gap between an adjustable shelf end and each side.
    pub shelf_clearance: Length,
    pub max_connector_spacing: Length,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Catalog {
    pub version: String,
    pub materials: Vec<Material>,
    pub edge_bands: Vec<EdgeBand>,
    pub hardware: Vec<Hardware>,
    pub rules: Rules,
}

#[derive(Debug, Error)]
pub enum CatalogError {
    #[error("catalog JSON is invalid: {0}")]
    Json(#[from] serde_json::Error),
    #[error("catalog has duplicate id {0:?}")]
    DuplicateId(String),
}

impl Catalog {
    pub fn from_json(text: &str) -> Result<Catalog, CatalogError> {
        let catalog: Catalog = serde_json::from_str(text)?;
        catalog.check_unique_ids()?;
        Ok(catalog)
    }

    /// The catalog that ships inside the binary.
    pub fn builtin() -> Catalog {
        Catalog::from_json(include_str!("../catalog/builtin.json"))
            .expect("the built-in catalog is valid")
    }

    pub fn material(&self, id: &MaterialId) -> Option<&Material> {
        self.materials.iter().find(|m| &m.id == id)
    }

    pub fn edge_band(&self, id: &EdgeBandId) -> Option<&EdgeBand> {
        self.edge_bands.iter().find(|e| &e.id == id)
    }

    pub fn hardware(&self, id: &HardwareId) -> Option<&Hardware> {
        self.hardware.iter().find(|h| &h.id == id)
    }

    fn check_unique_ids(&self) -> Result<(), CatalogError> {
        let mut seen = BTreeSet::new();
        let ids = self
            .materials
            .iter()
            .map(|m| m.id.0.as_str())
            .chain(self.edge_bands.iter().map(|e| e.id.0.as_str()))
            .chain(self.hardware.iter().map(|h| h.id.0.as_str()));
        for id in ids {
            if !seen.insert(id) {
                return Err(CatalogError::DuplicateId(id.to_string()));
            }
        }
        Ok(())
    }
}
```

- [x] **Step 7: Run the tests to verify they pass**

Run: `cargo test -p joinwright-core catalog`
Expected: PASS, 4 tests.

- [x] **Step 8: Commit**

```bash
git add crates/joinwright-core/src/material.rs crates/joinwright-core/src/hardware.rs crates/joinwright-core/src/catalog.rs crates/joinwright-core/catalog/builtin.json crates/joinwright-core/src/lib.rs
git commit -m "Add materials, hardware and the built-in catalog"
```

---

### Task 5: Parts, connections, pieces and labels

**Files:**
- Create: `crates/joinwright-core/src/part.rs`
- Create: `crates/joinwright-core/src/connection.rs`
- Create: `crates/joinwright-core/src/piece.rs`
- Create: `crates/joinwright-core/src/label.rs`
- Modify: `crates/joinwright-core/src/lib.rs`

- [x] **Step 1: Write the failing tests**

Add to `crates/joinwright-core/src/lib.rs`:

```rust
pub mod connection;
pub mod label;
pub mod part;
pub mod piece;
```

Create `crates/joinwright-core/src/label.rs` with its tests:

```rust
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn letters_run_like_spreadsheet_columns() {
        let cases = [(0, "A"), (1, "B"), (25, "Z"), (26, "AA"), (27, "AB"), (51, "AZ"), (52, "BA"), (701, "ZZ"), (702, "AAA")];
        for (index, expected) in cases {
            assert_eq!(label_for_index(index), expected, "index {index}");
        }
    }
}
```

Create `crates/joinwright-core/src/piece.rs` with its tests:

```rust
#[cfg(test)]
mod tests {
    use super::*;
    use crate::connection::{Connection, ConnectionId, Joint};
    use crate::geometry::{Aabb, Axis, Direction, Vec3};
    use crate::hardware::HardwareId;
    use crate::material::{EdgeBandId, MaterialId};
    use crate::part::{Part, PartId, Role};
    use crate::units::Length;
    use std::collections::BTreeMap;

    fn part(id: u32, label: &str, role: Role, min: Vec3, max: Vec3, thickness_axis: Axis) -> Part {
        Part {
            id: PartId(id),
            label: label.to_string(),
            role,
            material: MaterialId::new("melamine-white-18"),
            bounds: Aabb::from_corners(min, max),
            thickness_axis,
            grain_axis: None,
            edge_banding: BTreeMap::new(),
        }
    }

    fn two_part_piece() -> Piece {
        Piece {
            id: PieceId(0),
            name: "Test".to_string(),
            parts: vec![
                part(0, "A", Role::Side, Vec3::mm(0, 0, 0), Vec3::mm(18, 300, 700), Axis::X),
                part(1, "B", Role::Bottom, Vec3::mm(18, 0, 0), Vec3::mm(500, 300, 18), Axis::Z),
            ],
            connections: vec![Connection {
                id: ConnectionId(0),
                host: PartId(0),
                guest: PartId(1),
                joint: Joint::Confirmat { screw: HardwareId::new("confirmat-7x50") },
            }],
        }
    }

    #[test]
    fn finds_parts_by_id_and_label() {
        let piece = two_part_piece();
        assert_eq!(piece.part(PartId(1)).unwrap().label, "B");
        assert_eq!(piece.part_by_label("A").unwrap().role, Role::Side);
        assert!(piece.part_by_label("Z").is_none());
    }

    #[test]
    fn bounds_cover_every_part() {
        let piece = two_part_piece();
        assert_eq!(
            piece.bounds(),
            Some(Aabb::from_corners(Vec3::mm(0, 0, 0), Vec3::mm(500, 300, 700)))
        );
    }

    #[test]
    fn part_helpers() {
        let side = &two_part_piece().parts[0];
        assert_eq!(side.thickness(), Length::mm(18));
        assert_eq!(side.face_axes(), [Axis::Y, Axis::Z]);
        assert_eq!(Role::FixedShelf.as_str(), "fixed_shelf");
        assert_eq!(serde_json::to_string(&Role::FixedShelf).unwrap(), "\"fixed_shelf\"");
    }

    #[test]
    fn edge_banding_serializes_with_direction_keys() {
        let mut side = two_part_piece().parts[0].clone();
        side.edge_banding.insert(Direction::NegY, EdgeBandId::new("pvc-2"));
        let json = serde_json::to_value(&side).unwrap();
        assert_eq!(json["edge_banding"]["neg_y"], "pvc-2");
    }

    #[test]
    fn joints_serialize_with_a_type_tag() {
        let joint = Joint::CamDowel { cam: HardwareId::new("cam-15"), dowel: HardwareId::new("dowel-8x30") };
        let json = serde_json::to_value(&joint).unwrap();
        assert_eq!(json["type"], "cam_dowel");
        assert_eq!(json["cam"], "cam-15");
    }
}
```

- [x] **Step 2: Run the tests to verify they fail**

Run: `cargo test -p joinwright-core -- label piece`
Expected: compile errors, for example `cannot find function label_for_index in this scope`.

- [x] **Step 3: Write the label function**

Add above the test module in `crates/joinwright-core/src/label.rs`:

```rust
//! Letter labels for parts: A to Z, then AA, AB and so on.

pub fn label_for_index(mut index: usize) -> String {
    let mut letters = Vec::new();
    loop {
        letters.push(b'A' + (index % 26) as u8);
        if index < 26 {
            break;
        }
        index = index / 26 - 1;
    }
    letters.reverse();
    String::from_utf8(letters).expect("labels are ASCII letters")
}
```

- [x] **Step 4: Write the part and connection types**

`crates/joinwright-core/src/part.rs`:

```rust
//! Parts of a piece of furniture.

use crate::geometry::{Aabb, Axis, Direction};
use crate::material::{EdgeBandId, MaterialId};
use crate::units::Length;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(transparent)]
pub struct PartId(pub u32);

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Role {
    Side,
    Bottom,
    Top,
    Back,
    FixedShelf,
    AdjustableShelf,
}

impl Role {
    /// The same snake case name used in JSON.
    pub fn as_str(self) -> &'static str {
        match self {
            Role::Side => "side",
            Role::Bottom => "bottom",
            Role::Top => "top",
            Role::Back => "back",
            Role::FixedShelf => "fixed_shelf",
            Role::AdjustableShelf => "adjustable_shelf",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Part {
    pub id: PartId,
    /// Stable letter label shared by the app, the label sheet and the booklet.
    pub label: String,
    pub role: Role,
    pub material: MaterialId,
    /// Finished size and position in the piece frame, edge banding included.
    pub bounds: Aabb,
    pub thickness_axis: Axis,
    /// The axis the grain should run along, when the material has grain.
    pub grain_axis: Option<Axis>,
    /// Edge banding keyed by the outward direction of the banded edge.
    #[serde(default)]
    pub edge_banding: BTreeMap<Direction, EdgeBandId>,
}

impl Part {
    pub fn thickness(&self) -> Length {
        self.bounds.extent(self.thickness_axis)
    }

    /// The two axes that span the board's face, in X, Y, Z order.
    pub fn face_axes(&self) -> [Axis; 2] {
        match self.thickness_axis {
            Axis::X => [Axis::Y, Axis::Z],
            Axis::Y => [Axis::X, Axis::Z],
            Axis::Z => [Axis::X, Axis::Y],
        }
    }
}
```

`crates/joinwright-core/src/connection.rs`:

```rust
//! Connections between two parts.

use crate::hardware::HardwareId;
use crate::part::PartId;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(transparent)]
pub struct ConnectionId(pub u32);

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Joint {
    CamDowel { cam: HardwareId, dowel: HardwareId },
    Confirmat { screw: HardwareId },
    BackGroove,
    BackScrews { screw: HardwareId },
    ShelfPins { pin: HardwareId },
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Connection {
    pub id: ConnectionId,
    /// The part whose face receives the joint, for example a side.
    pub host: PartId,
    /// The part whose edge meets the host's face, for example a top or shelf.
    pub guest: PartId,
    pub joint: Joint,
}
```

- [x] **Step 5: Write the piece type**

Add above the test module in `crates/joinwright-core/src/piece.rs`:

```rust
//! A piece of furniture: its parts and how they connect.

use crate::connection::Connection;
use crate::geometry::Aabb;
use crate::part::{Part, PartId};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(transparent)]
pub struct PieceId(pub u32);

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Piece {
    pub id: PieceId,
    pub name: String,
    pub parts: Vec<Part>,
    pub connections: Vec<Connection>,
}

impl Piece {
    pub fn part(&self, id: PartId) -> Option<&Part> {
        self.parts.iter().find(|p| p.id == id)
    }

    pub fn part_by_label(&self, label: &str) -> Option<&Part> {
        self.parts.iter().find(|p| p.label == label)
    }

    /// The smallest box that holds every part, or `None` for an empty piece.
    pub fn bounds(&self) -> Option<Aabb> {
        let mut boxes = self.parts.iter().map(|p| p.bounds);
        let first = boxes.next()?;
        Some(boxes.fold(first, |acc, b| acc.union(&b)))
    }
}
```

- [x] **Step 6: Run the tests to verify they pass**

Run: `cargo test -p joinwright-core`
Expected: PASS. The label test and the 5 piece tests pass along with the earlier tests.

- [x] **Step 7: Commit**

```bash
git add crates/joinwright-core/src/
git commit -m "Add parts, connections, pieces and letter labels"
```

---

### Task 6: The carcass template

The carcass template turns intent (outer size, material, construction options, shelf heights) into exact parts and connections. Every dimension is derived here, never typed by the AI.

Reference numbers used by the tests, for an 800 x 2000 x 300 bookcase in 18 mm board with a 3 mm grooved back:

- Back groove: 8 deep, 4 wide (3 mm back plus 1 mm), its back face 10 mm from the rear. The back reaches 7 mm into each groove (8 minus 1 mm clearance), so it spans x 11 to 789 and z 11 to 1989, at y 287 to 290.
- Shelves stop at y 286, in front of the groove.
- Shelf pin holes start 32 mm above the bottom panel, every 32 mm. A shelf rests on top of its 5 mm pins, so possible undersides are 52.5, 84.5, 116.5 and so on. A shelf requested at 400 snaps to 404.5, and one at 1500 snaps to 1492.5.

**Files:**
- Create: `crates/joinwright-core/src/template/mod.rs`
- Create: `crates/joinwright-core/src/template/carcass.rs`
- Modify: `crates/joinwright-core/src/lib.rs`
- Test: `crates/joinwright-core/tests/carcass.rs`

- [x] **Step 1: Write the failing tests**

`crates/joinwright-core/tests/carcass.rs`:

```rust
use joinwright_core::catalog::Catalog;
use joinwright_core::connection::Joint;
use joinwright_core::geometry::{Aabb, Axis, Direction, Vec3};
use joinwright_core::hardware::HardwareId;
use joinwright_core::material::{EdgeBandId, MaterialId};
use joinwright_core::part::Role;
use joinwright_core::piece::{Piece, PieceId};
use joinwright_core::template::{
    BackStyle, CarcassParams, Connector, Template, TemplateError, TopBottomStyle,
};
use joinwright_core::units::Length;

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

fn build(params: &CarcassParams) -> Result<Piece, TemplateError> {
    Template::Carcass(params.clone()).build(PieceId(0), "Bookcase", &Catalog::builtin())
}

fn mm(x: i64, y: i64, z: i64) -> Vec3 {
    Vec3::mm(x, y, z)
}

fn bx(min: Vec3, max: Vec3) -> Aabb {
    Aabb::from_corners(min, max)
}

fn bounds(piece: &Piece, label: &str) -> Aabb {
    piece.part_by_label(label).unwrap_or_else(|| panic!("no part {label}")).bounds
}

#[test]
fn sides_top_and_bottom_between_sides() {
    let piece = build(&bookcase()).unwrap();
    assert_eq!(bounds(&piece, "A"), bx(mm(0, 0, 0), mm(18, 300, 2000)));
    assert_eq!(bounds(&piece, "B"), bx(mm(782, 0, 0), mm(800, 300, 2000)));
    assert_eq!(bounds(&piece, "C"), bx(mm(18, 0, 0), mm(782, 300, 18)));
    assert_eq!(bounds(&piece, "D"), bx(mm(18, 0, 1982), mm(782, 300, 2000)));
    let roles: Vec<Role> = piece.parts.iter().map(|p| p.role).collect();
    assert_eq!(
        roles,
        [
            Role::Side,
            Role::Side,
            Role::Bottom,
            Role::Top,
            Role::Back,
            Role::FixedShelf,
            Role::AdjustableShelf,
            Role::AdjustableShelf
        ]
    );
}

#[test]
fn top_and_bottom_over_sides() {
    let mut params = bookcase();
    params.top_bottom = TopBottomStyle::OverSides;
    let piece = build(&params).unwrap();
    assert_eq!(bounds(&piece, "A"), bx(mm(0, 0, 18), mm(18, 300, 1982)));
    assert_eq!(bounds(&piece, "C"), bx(mm(0, 0, 0), mm(800, 300, 18)));
    assert_eq!(bounds(&piece, "D"), bx(mm(0, 0, 1982), mm(800, 300, 2000)));
    let first = &piece.connections[0];
    assert_eq!(piece.part(first.host).unwrap().label, "C");
    assert_eq!(piece.part(first.guest).unwrap().label, "A");
}

#[test]
fn grooved_back_sits_in_its_groove() {
    let piece = build(&bookcase()).unwrap();
    let back = piece.part_by_label("E").unwrap();
    assert_eq!(back.role, Role::Back);
    assert_eq!(back.material, MaterialId::new("hdf-3"));
    assert_eq!(back.thickness_axis, Axis::Y);
    assert_eq!(back.bounds, bx(mm(11, 287, 11), mm(789, 290, 1989)));
    assert!(back.edge_banding.is_empty());
}

#[test]
fn applied_back_covers_the_rear_and_shortens_the_box() {
    let mut params = bookcase();
    params.back = BackStyle::Applied {
        material: MaterialId::new("hdf-3"),
        screw: HardwareId::new("screw-3.5x16"),
    };
    params.fixed_shelves.clear();
    params.adjustable_shelves.clear();
    let piece = build(&params).unwrap();
    assert_eq!(bounds(&piece, "A"), bx(mm(0, 0, 0), mm(18, 297, 2000)));
    assert_eq!(bounds(&piece, "E"), bx(mm(0, 297, 0), mm(800, 300, 2000)));
    let screws = piece
        .connections
        .iter()
        .filter(|c| matches!(c.joint, Joint::BackScrews { .. }))
        .count();
    assert_eq!(screws, 4);
}

#[test]
fn open_back_has_no_back_panel() {
    let mut params = bookcase();
    params.back = BackStyle::Open;
    let piece = build(&params).unwrap();
    assert!(piece.parts.iter().all(|p| p.role != Role::Back));
    assert_eq!(bounds(&piece, "E"), bx(mm(18, 0, 1000), mm(782, 300, 1018)));
}

#[test]
fn fixed_shelf_stops_in_front_of_the_back() {
    let piece = build(&bookcase()).unwrap();
    assert_eq!(bounds(&piece, "F"), bx(mm(18, 0, 1000), mm(782, 286, 1018)));
}

#[test]
fn adjustable_shelves_snap_to_the_pin_grid() {
    let piece = build(&bookcase()).unwrap();
    let tenths = Length::tenth_mm;
    let g = bounds(&piece, "G");
    assert_eq!((g.min.z, g.max.z), (tenths(4045), tenths(4225)));
    assert_eq!((g.min.x, g.max.x), (Length::mm(19), Length::mm(781)));
    let h = bounds(&piece, "H");
    assert_eq!((h.min.z, h.max.z), (tenths(14925), tenths(15105)));
}

#[test]
fn connections_join_every_part() {
    let piece = build(&bookcase()).unwrap();
    assert_eq!(piece.connections.len(), 14);
    let count = |pred: fn(&Joint) -> bool| piece.connections.iter().filter(|c| pred(&c.joint)).count();
    assert_eq!(count(|j| matches!(j, Joint::CamDowel { .. })), 6);
    assert_eq!(count(|j| matches!(j, Joint::BackGroove)), 4);
    assert_eq!(count(|j| matches!(j, Joint::ShelfPins { .. })), 4);
    let first = &piece.connections[0];
    let host = piece.part(first.host).unwrap().label.as_str();
    let guest = piece.part(first.guest).unwrap().label.as_str();
    assert_eq!((host, guest), ("A", "C"));
}

#[test]
fn front_edges_are_banded_except_the_back() {
    let piece = build(&bookcase()).unwrap();
    for part in &piece.parts {
        if part.role == Role::Back {
            assert!(part.edge_banding.is_empty());
        } else {
            assert_eq!(part.edge_banding.len(), 1, "part {}", part.label);
            assert_eq!(part.edge_banding.get(&Direction::NegY), Some(&EdgeBandId::new("pvc-2")));
        }
    }
}

#[test]
fn rejects_unknown_material() {
    let mut params = bookcase();
    params.material = MaterialId::new("oak-40");
    assert_eq!(build(&params), Err(TemplateError::UnknownMaterial("oak-40".to_string())));
}

#[test]
fn rejects_a_carcass_that_is_too_narrow() {
    let mut params = bookcase();
    params.width = Length::mm(100);
    assert_eq!(
        build(&params),
        Err(TemplateError::TooSmall {
            dimension: "width",
            min: Length::mm(136),
            actual: Length::mm(100)
        })
    );
}

#[test]
fn rejects_a_shelf_outside_the_opening() {
    let mut params = bookcase();
    params.fixed_shelves = vec![Length::mm(1000), Length::mm(1970)];
    assert_eq!(
        build(&params),
        Err(TemplateError::ShelfOutsideOpening {
            index: 1,
            height: Length::mm(1970),
            low: Length::mm(18),
            high: Length::mm(1964)
        })
    );
}

#[test]
fn rejects_hardware_of_the_wrong_kind() {
    let mut params = bookcase();
    params.connector = Connector::CamDowel {
        cam: HardwareId::new("dowel-8x30"),
        dowel: HardwareId::new("dowel-8x30"),
    };
    assert_eq!(
        build(&params),
        Err(TemplateError::WrongHardwareKind {
            id: "dowel-8x30".to_string(),
            expected: "cam_lock"
        })
    );
}

#[test]
fn template_serializes_with_a_template_tag() {
    let json = serde_json::to_value(Template::Carcass(bookcase())).unwrap();
    assert_eq!(json["template"], "carcass");
    assert_eq!(json["width"], "800");
    assert_eq!(json["back"]["style"], "grooved");
    let back: Template = serde_json::from_value(json).unwrap();
    assert_eq!(back, Template::Carcass(bookcase()));
}
```

- [x] **Step 2: Run the tests to verify they fail**

Add to `crates/joinwright-core/src/lib.rs`:

```rust
pub mod template;
```

Run: `cargo test -p joinwright-core --test carcass`
Expected: compile error, `file not found for module template`.

- [x] **Step 3: Write the template module**

`crates/joinwright-core/src/template/mod.rs`:

```rust
//! Parametric templates that generate parts and connections.

mod carcass;

pub use carcass::{BackStyle, CarcassParams, Connector, TopBottomStyle};

use crate::catalog::Catalog;
use crate::piece::{Piece, PieceId};
use crate::units::Length;
use serde::{Deserialize, Serialize};
use thiserror::Error;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "template", rename_all = "snake_case")]
pub enum Template {
    Carcass(CarcassParams),
}

#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum TemplateError {
    #[error("unknown material {0:?}")]
    UnknownMaterial(String),
    #[error("unknown edge band {0:?}")]
    UnknownEdgeBand(String),
    #[error("unknown hardware {0:?}")]
    UnknownHardware(String),
    #[error("hardware {id:?} is not a {expected}")]
    WrongHardwareKind { id: String, expected: &'static str },
    #[error("{dimension} must be at least {min} mm, got {actual} mm")]
    TooSmall { dimension: &'static str, min: Length, actual: Length },
    #[error("fixed shelf {index} at {height} mm must sit between {low} and {high} mm")]
    ShelfOutsideOpening { index: usize, height: Length, low: Length, high: Length },
    #[error("adjustable shelf {index} requested at {requested} mm snaps to {snapped} mm, outside {low} to {high} mm")]
    AdjustableShelfOutsideOpening {
        index: usize,
        requested: Length,
        snapped: Length,
        low: Length,
        high: Length,
    },
}

impl Template {
    pub fn build(&self, id: PieceId, name: &str, catalog: &Catalog) -> Result<Piece, TemplateError> {
        match self {
            Template::Carcass(params) => carcass::build(params, id, name, catalog),
        }
    }
}
```

- [x] **Step 4: Write the carcass template**

`crates/joinwright-core/src/template/carcass.rs`:

```rust
//! The carcass template: two sides, a top, a bottom, an optional back and shelves.

use super::TemplateError;
use crate::catalog::{Catalog, Rules};
use crate::connection::{Connection, ConnectionId, Joint};
use crate::geometry::{Aabb, Axis, Direction, Vec3};
use crate::hardware::{HardwareId, HardwareKind};
use crate::label::label_for_index;
use crate::material::{EdgeBandId, MaterialId};
use crate::part::{Part, PartId, Role};
use crate::piece::{Piece, PieceId};
use crate::units::Length;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TopBottomStyle {
    /// Top and bottom sit between the sides, and the sides run full height.
    BetweenSides,
    /// Top and bottom run full width, and the sides sit between them.
    OverSides,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "style", rename_all = "snake_case")]
pub enum BackStyle {
    Open,
    /// A thin panel that slides into grooves in the sides, top and bottom.
    Grooved { material: MaterialId },
    /// A panel screwed over the rear edges. The box gets shallower by its thickness.
    Applied { material: MaterialId, screw: HardwareId },
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Connector {
    CamDowel { cam: HardwareId, dowel: HardwareId },
    Confirmat { screw: HardwareId },
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CarcassParams {
    pub width: Length,
    pub height: Length,
    pub depth: Length,
    pub material: MaterialId,
    pub top_bottom: TopBottomStyle,
    pub back: BackStyle,
    pub connector: Connector,
    #[serde(default)]
    pub front_edge_band: Option<EdgeBandId>,
    /// Heights of fixed shelf undersides above the floor.
    #[serde(default)]
    pub fixed_shelves: Vec<Length>,
    /// Requested heights of adjustable shelf undersides. Each snaps to the nearest pin position.
    #[serde(default)]
    pub adjustable_shelves: Vec<Length>,
    #[serde(default = "default_shelf_pin")]
    pub shelf_pin: HardwareId,
}

fn default_shelf_pin() -> HardwareId {
    HardwareId::new("shelf-pin-5")
}

/// Smallest inside width or height the template accepts.
const MIN_OPENING: Length = Length::mm(100);
const MIN_DEPTH: Length = Length::mm(100);

enum BackLayout {
    Open,
    Grooved { material: MaterialId, thickness: Length },
    Applied { material: MaterialId, thickness: Length, screw: HardwareId },
}

pub(super) fn build(
    p: &CarcassParams,
    id: PieceId,
    name: &str,
    catalog: &Catalog,
) -> Result<Piece, TemplateError> {
    let rules = &catalog.rules;
    let t = material_thickness(&p.material, catalog)?;
    let joint = connector_joint(&p.connector, catalog)?;
    if let Some(band) = &p.front_edge_band
        && catalog.edge_band(band).is_none()
    {
        return Err(TemplateError::UnknownEdgeBand(band.0.clone()));
    }
    check_size(p, t)?;
    let back = back_layout(&p.back, catalog)?;

    let (w, h, d) = (p.width, p.height, p.depth);
    let zero = Length::ZERO;
    let box_depth = match &back {
        BackLayout::Applied { thickness, .. } => d - *thickness,
        _ => d,
    };
    let shelf_depth = match &back {
        BackLayout::Grooved { thickness, .. } => {
            d - rules.back_groove_setback - *thickness - rules.back_groove_extra_width
        }
        _ => box_depth,
    };

    let mut b = Builder::new(id, name, p.front_edge_band.clone());

    // Sides, bottom and top.
    let (side_z0, side_z1, panel_x0, panel_x1) = match p.top_bottom {
        TopBottomStyle::BetweenSides => (zero, h, t, w - t),
        TopBottomStyle::OverSides => (t, h - t, zero, w),
    };
    let mat = &p.material;
    let left = b.panel(Role::Side, mat, Vec3::new(zero, zero, side_z0), Vec3::new(t, box_depth, side_z1), Axis::X, Some(Axis::Z));
    let right = b.panel(Role::Side, mat, Vec3::new(w - t, zero, side_z0), Vec3::new(w, box_depth, side_z1), Axis::X, Some(Axis::Z));
    let bottom = b.panel(Role::Bottom, mat, Vec3::new(panel_x0, zero, zero), Vec3::new(panel_x1, box_depth, t), Axis::Z, Some(Axis::X));
    let top = b.panel(Role::Top, mat, Vec3::new(panel_x0, zero, h - t), Vec3::new(panel_x1, box_depth, h), Axis::Z, Some(Axis::X));

    match p.top_bottom {
        TopBottomStyle::BetweenSides => {
            for side in [left, right] {
                for panel in [bottom, top] {
                    b.connect(side, panel, joint.clone());
                }
            }
        }
        TopBottomStyle::OverSides => {
            for panel in [bottom, top] {
                for side in [left, right] {
                    b.connect(panel, side, joint.clone());
                }
            }
        }
    }

    // Back panel.
    match &back {
        BackLayout::Open => {}
        BackLayout::Grooved { material, thickness } => {
            let reach = rules.back_groove_depth - rules.back_panel_clearance;
            let y1 = d - rules.back_groove_setback;
            let panel = b.panel(
                Role::Back,
                material,
                Vec3::new(t - reach, y1 - *thickness, t - reach),
                Vec3::new(w - t + reach, y1, h - t + reach),
                Axis::Y,
                None,
            );
            for host in [left, right, bottom, top] {
                b.connect(host, panel, Joint::BackGroove);
            }
        }
        BackLayout::Applied { material, thickness, screw } => {
            let panel = b.panel(Role::Back, material, Vec3::new(zero, d - *thickness, zero), Vec3::new(w, d, h), Axis::Y, None);
            for host in [left, right, bottom, top] {
                b.connect(host, panel, Joint::BackScrews { screw: screw.clone() });
            }
        }
    }

    // Shelves. `low` is the top face of the bottom panel; `high` is the highest
    // shelf underside that still leaves room for the shelf below the top.
    let low = t;
    let high = h - t - t;
    for (index, &z) in p.fixed_shelves.iter().enumerate() {
        if !(low..=high).contains(&z) {
            return Err(TemplateError::ShelfOutsideOpening { index, height: z, low, high });
        }
    }
    let mut fixed = p.fixed_shelves.clone();
    fixed.sort();
    for z in fixed {
        let shelf = b.panel(Role::FixedShelf, mat, Vec3::new(t, zero, z), Vec3::new(w - t, shelf_depth, z + t), Axis::Z, Some(Axis::X));
        for side in [left, right] {
            b.connect(side, shelf, joint.clone());
        }
    }

    if !p.adjustable_shelves.is_empty() {
        let pin_radius = shelf_pin_radius(&p.shelf_pin, catalog)?;
        let mut snapped = Vec::new();
        for (index, &requested) in p.adjustable_shelves.iter().enumerate() {
            let z = snap_to_pin_grid(requested, low, rules, pin_radius);
            if z > high {
                return Err(TemplateError::AdjustableShelfOutsideOpening { index, requested, snapped: z, low, high });
            }
            snapped.push(z);
        }
        snapped.sort();
        let gap = rules.shelf_clearance;
        let pins = Joint::ShelfPins { pin: p.shelf_pin.clone() };
        for z in snapped {
            let shelf = b.panel(
                Role::AdjustableShelf,
                mat,
                Vec3::new(t + gap, zero, z),
                Vec3::new(w - t - gap, shelf_depth, z + t),
                Axis::Z,
                Some(Axis::X),
            );
            for side in [left, right] {
                b.connect(side, shelf, pins.clone());
            }
        }
    }

    Ok(b.finish())
}

fn material_thickness(id: &MaterialId, catalog: &Catalog) -> Result<Length, TemplateError> {
    catalog
        .material(id)
        .map(|m| m.thickness)
        .ok_or_else(|| TemplateError::UnknownMaterial(id.0.clone()))
}

fn hardware_kind<'a>(
    id: &HardwareId,
    catalog: &'a Catalog,
    expected: &'static str,
) -> Result<&'a HardwareKind, TemplateError> {
    let hardware = catalog
        .hardware(id)
        .ok_or_else(|| TemplateError::UnknownHardware(id.0.clone()))?;
    if hardware.kind.name() == expected {
        Ok(&hardware.kind)
    } else {
        Err(TemplateError::WrongHardwareKind { id: id.0.clone(), expected })
    }
}

fn connector_joint(connector: &Connector, catalog: &Catalog) -> Result<Joint, TemplateError> {
    match connector {
        Connector::CamDowel { cam, dowel } => {
            hardware_kind(cam, catalog, "cam_lock")?;
            hardware_kind(dowel, catalog, "dowel")?;
            Ok(Joint::CamDowel { cam: cam.clone(), dowel: dowel.clone() })
        }
        Connector::Confirmat { screw } => {
            hardware_kind(screw, catalog, "confirmat")?;
            Ok(Joint::Confirmat { screw: screw.clone() })
        }
    }
}

fn back_layout(back: &BackStyle, catalog: &Catalog) -> Result<BackLayout, TemplateError> {
    Ok(match back {
        BackStyle::Open => BackLayout::Open,
        BackStyle::Grooved { material } => BackLayout::Grooved {
            material: material.clone(),
            thickness: material_thickness(material, catalog)?,
        },
        BackStyle::Applied { material, screw } => {
            hardware_kind(screw, catalog, "screw")?;
            BackLayout::Applied {
                material: material.clone(),
                thickness: material_thickness(material, catalog)?,
                screw: screw.clone(),
            }
        }
    })
}

fn check_size(p: &CarcassParams, t: Length) -> Result<(), TemplateError> {
    let min = t * 2 + MIN_OPENING;
    for (dimension, actual) in [("width", p.width), ("height", p.height)] {
        if actual < min {
            return Err(TemplateError::TooSmall { dimension, min, actual });
        }
    }
    if p.depth < MIN_DEPTH {
        return Err(TemplateError::TooSmall { dimension: "depth", min: MIN_DEPTH, actual: p.depth });
    }
    Ok(())
}

fn shelf_pin_radius(id: &HardwareId, catalog: &Catalog) -> Result<Length, TemplateError> {
    match hardware_kind(id, catalog, "shelf_pin")? {
        HardwareKind::ShelfPin(spec) => Ok(spec.hole_diameter / 2),
        _ => unreachable!("hardware_kind already checked the kind"),
    }
}

/// Snaps a requested shelf underside to the nearest pin position. Pin hole centers
/// sit at `low + pin_grid_start + k * pitch`, and a shelf rests on top of its pins.
fn snap_to_pin_grid(requested: Length, low: Length, rules: &Rules, pin_radius: Length) -> Length {
    let base = low + rules.pin_grid_start + pin_radius;
    let pitch = rules.system32_pitch.um();
    let offset = (requested - base).um();
    let steps = if offset <= 0 { 0 } else { (offset + pitch / 2) / pitch };
    base + Length::from_um(steps * pitch)
}

/// Collects parts and connections in a fixed order, so labels are deterministic.
struct Builder {
    id: PieceId,
    name: String,
    front_band: Option<EdgeBandId>,
    parts: Vec<Part>,
    connections: Vec<Connection>,
}

impl Builder {
    fn new(id: PieceId, name: &str, front_band: Option<EdgeBandId>) -> Self {
        Builder { id, name: name.to_string(), front_band, parts: Vec::new(), connections: Vec::new() }
    }

    fn panel(
        &mut self,
        role: Role,
        material: &MaterialId,
        a: Vec3,
        b: Vec3,
        thickness_axis: Axis,
        grain_axis: Option<Axis>,
    ) -> PartId {
        let index = self.parts.len();
        let id = PartId(index as u32);
        let mut edge_banding = BTreeMap::new();
        if role != Role::Back
            && let Some(band) = &self.front_band
        {
            edge_banding.insert(Direction::NegY, band.clone());
        }
        self.parts.push(Part {
            id,
            label: label_for_index(index),
            role,
            material: material.clone(),
            bounds: Aabb::from_corners(a, b),
            thickness_axis,
            grain_axis,
            edge_banding,
        });
        id
    }

    fn connect(&mut self, host: PartId, guest: PartId, joint: Joint) {
        let id = ConnectionId(self.connections.len() as u32);
        self.connections.push(Connection { id, host, guest, joint });
    }

    fn finish(self) -> Piece {
        Piece { id: self.id, name: self.name, parts: self.parts, connections: self.connections }
    }
}
```

- [x] **Step 5: Run the tests to verify they pass**

Run: `cargo test -p joinwright-core --test carcass`
Expected: PASS, 14 tests.

Then run: `cargo clippy -p joinwright-core --all-targets -- -D warnings`
Expected: no warnings.

- [x] **Step 6: Commit**

```bash
git add crates/joinwright-core/src/template/ crates/joinwright-core/src/lib.rs crates/joinwright-core/tests/carcass.rs
git commit -m "Add the carcass template"
```

---

### Task 7: The project file

The project file stores decisions only: which template each piece uses and its parameters, plus the catalog version. Parts are regenerated on load, so the file stays small and an old job never changes silently.

**Files:**
- Create: `crates/joinwright-core/src/project.rs`
- Modify: `crates/joinwright-core/src/lib.rs`
- Test: `crates/joinwright-core/tests/project.rs`

- [x] **Step 1: Write the failing tests**

Add to `crates/joinwright-core/src/lib.rs`:

```rust
pub mod project;
```

`crates/joinwright-core/tests/project.rs`:

```rust
use joinwright_core::catalog::Catalog;
use joinwright_core::hardware::HardwareId;
use joinwright_core::material::MaterialId;
use joinwright_core::piece::PieceId;
use joinwright_core::project::{PieceSpec, Project, ProjectError, SCHEMA_VERSION};
use joinwright_core::template::{BackStyle, CarcassParams, Connector, Template, TopBottomStyle};
use joinwright_core::units::Length;

fn project_with_one_bookcase() -> Project {
    let catalog = Catalog::builtin();
    let mut project = Project::new(&catalog);
    project.pieces.push(PieceSpec {
        id: PieceId(0),
        name: "Bookcase".to_string(),
        template: Template::Carcass(CarcassParams {
            width: Length::mm(800),
            height: Length::mm(2000),
            depth: Length::mm(300),
            material: MaterialId::new("melamine-white-18"),
            top_bottom: TopBottomStyle::BetweenSides,
            back: BackStyle::Grooved { material: MaterialId::new("hdf-3") },
            connector: Connector::Confirmat { screw: HardwareId::new("confirmat-7x50") },
            front_edge_band: None,
            fixed_shelves: vec![Length::mm(1000)],
            adjustable_shelves: vec![],
            shelf_pin: HardwareId::new("shelf-pin-5"),
        }),
    });
    project
}

#[test]
fn round_trips_through_json() {
    let project = project_with_one_bookcase();
    let json = project.to_json();
    assert_eq!(Project::from_json(&json).unwrap(), project);
}

#[test]
fn json_keeps_the_template_inline_with_the_piece() {
    let json: serde_json::Value = serde_json::from_str(&project_with_one_bookcase().to_json()).unwrap();
    assert_eq!(json["schema_version"], SCHEMA_VERSION);
    assert_eq!(json["catalog_version"], "2026.11.0");
    assert_eq!(json["pieces"][0]["name"], "Bookcase");
    assert_eq!(json["pieces"][0]["template"], "carcass");
    assert_eq!(json["pieces"][0]["height"], "2000");
}

#[test]
fn resolves_pieces_from_their_templates() {
    let pieces = project_with_one_bookcase().resolve(&Catalog::builtin()).unwrap();
    assert_eq!(pieces.len(), 1);
    assert_eq!(pieces[0].name, "Bookcase");
    assert_eq!(pieces[0].parts.len(), 6);
}

#[test]
fn refuses_a_newer_schema() {
    let mut project = project_with_one_bookcase();
    project.schema_version = SCHEMA_VERSION + 1;
    let json = project.to_json();
    assert!(matches!(
        Project::from_json(&json),
        Err(ProjectError::SchemaTooNew { found, supported }) if found == SCHEMA_VERSION + 1 && supported == SCHEMA_VERSION
    ));
}

#[test]
fn refuses_a_different_catalog_version() {
    let mut project = project_with_one_bookcase();
    project.catalog_version = "2025.01.0".to_string();
    assert!(matches!(
        project.resolve(&Catalog::builtin()),
        Err(ProjectError::CatalogMismatch { .. })
    ));
}

#[test]
fn reports_which_piece_failed_to_build() {
    let mut project = project_with_one_bookcase();
    let Template::Carcass(params) = &mut project.pieces[0].template;
    params.width = Length::mm(50);
    match project.resolve(&Catalog::builtin()) {
        Err(ProjectError::Template { piece, .. }) => assert_eq!(piece, "Bookcase"),
        other => panic!("expected a template error, got {other:?}"),
    }
}
```

- [x] **Step 2: Run the tests to verify they fail**

Run: `cargo test -p joinwright-core --test project`
Expected: compile error, `file not found for module project`.

- [x] **Step 3: Write the project module**

`crates/joinwright-core/src/project.rs`:

```rust
//! The project file: decisions only. Parts are regenerated from templates on load.

use crate::catalog::Catalog;
use crate::piece::{Piece, PieceId};
use crate::template::{Template, TemplateError};
use serde::{Deserialize, Serialize};
use thiserror::Error;

/// The newest project file schema this build understands.
pub const SCHEMA_VERSION: u32 = 1;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PieceSpec {
    pub id: PieceId,
    pub name: String,
    #[serde(flatten)]
    pub template: Template,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Project {
    pub schema_version: u32,
    /// The catalog version the project was designed against.
    pub catalog_version: String,
    pub pieces: Vec<PieceSpec>,
}

#[derive(Debug, Error)]
pub enum ProjectError {
    #[error("project JSON is invalid: {0}")]
    Json(#[from] serde_json::Error),
    #[error("project schema {found} is newer than this build supports ({supported})")]
    SchemaTooNew { found: u32, supported: u32 },
    #[error("project was designed with catalog {project}, but catalog {loaded} is loaded")]
    CatalogMismatch { project: String, loaded: String },
    #[error("piece {piece:?}: {source}")]
    Template {
        piece: String,
        #[source]
        source: TemplateError,
    },
}

impl Project {
    pub fn new(catalog: &Catalog) -> Self {
        Project {
            schema_version: SCHEMA_VERSION,
            catalog_version: catalog.version.clone(),
            pieces: Vec::new(),
        }
    }

    pub fn to_json(&self) -> String {
        serde_json::to_string_pretty(self).expect("a project always serializes")
    }

    pub fn from_json(text: &str) -> Result<Project, ProjectError> {
        let project: Project = serde_json::from_str(text)?;
        if project.schema_version > SCHEMA_VERSION {
            return Err(ProjectError::SchemaTooNew {
                found: project.schema_version,
                supported: SCHEMA_VERSION,
            });
        }
        Ok(project)
    }

    /// Regenerates every piece from its template.
    pub fn resolve(&self, catalog: &Catalog) -> Result<Vec<Piece>, ProjectError> {
        if self.catalog_version != catalog.version {
            return Err(ProjectError::CatalogMismatch {
                project: self.catalog_version.clone(),
                loaded: catalog.version.clone(),
            });
        }
        self.pieces
            .iter()
            .map(|spec| {
                spec.template
                    .build(spec.id, &spec.name, catalog)
                    .map_err(|source| ProjectError::Template { piece: spec.name.clone(), source })
            })
            .collect()
    }
}
```

- [x] **Step 4: Run the tests to verify they pass**

Run: `cargo test -p joinwright-core --test project`
Expected: PASS, 6 tests.

- [x] **Step 5: Commit**

```bash
git add crates/joinwright-core/src/project.rs crates/joinwright-core/src/lib.rs crates/joinwright-core/tests/project.rs
git commit -m "Add the project file format"
```

---

### Task 8: The cut list

The cut list gives each part's cut size: its finished size minus edge banding. Length runs along the grain when the material has grain, otherwise along the longer side. Banded edges use workshop notation: L1 and L2 are the two edges that run along the length, W1 and W2 the two that run along the width.

**Files:**
- Create: `crates/joinwright-output/src/cutlist.rs`
- Modify: `crates/joinwright-output/src/lib.rs`
- Test: `crates/joinwright-output/tests/cutlist.rs`

- [x] **Step 1: Write the failing test**

Add to `crates/joinwright-output/src/lib.rs`:

```rust
pub mod cutlist;
```

`crates/joinwright-output/tests/cutlist.rs`:

```rust
use joinwright_core::catalog::Catalog;
use joinwright_core::geometry::Direction;
use joinwright_core::hardware::HardwareId;
use joinwright_core::material::{EdgeBandId, MaterialId};
use joinwright_core::piece::PieceId;
use joinwright_core::template::{BackStyle, CarcassParams, Connector, Template, TopBottomStyle};
use joinwright_core::units::Length;
use joinwright_output::cutlist::{cut_list, to_csv, CutListError};

fn reference_bookcase() -> Template {
    Template::Carcass(CarcassParams {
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
    })
}

const REFERENCE_CSV: &str = "\
label,piece,role,material,length_mm,width_mm,thickness_mm,quantity,grain,edge_banding
A,Bookcase,side,melamine-white-18,2000,298,18,1,no,L1=pvc-2
B,Bookcase,side,melamine-white-18,2000,298,18,1,no,L1=pvc-2
C,Bookcase,bottom,melamine-white-18,764,298,18,1,no,L1=pvc-2
D,Bookcase,top,melamine-white-18,764,298,18,1,no,L1=pvc-2
E,Bookcase,back,hdf-3,1978,778,3,1,no,
F,Bookcase,fixed_shelf,melamine-white-18,764,284,18,1,no,L1=pvc-2
G,Bookcase,adjustable_shelf,melamine-white-18,762,284,18,1,no,L1=pvc-2
H,Bookcase,adjustable_shelf,melamine-white-18,762,284,18,1,no,L1=pvc-2
";

#[test]
fn reference_bookcase_cut_list() {
    let catalog = Catalog::builtin();
    let piece = reference_bookcase().build(PieceId(0), "Bookcase", &catalog).unwrap();
    let rows = cut_list(&[piece], &catalog).unwrap();
    assert_eq!(to_csv(&rows), REFERENCE_CSV);
}

#[test]
fn length_follows_the_grain_on_plywood() {
    let catalog = Catalog::builtin();
    let Template::Carcass(mut params) = reference_bookcase();
    params.material = MaterialId::new("birch-ply-18");
    params.width = Length::mm(600);
    params.height = Length::mm(200);
    params.back = BackStyle::Open;
    params.fixed_shelves.clear();
    params.adjustable_shelves.clear();
    let piece = Template::Carcass(params).build(PieceId(0), "Low unit", &catalog).unwrap();
    let rows = cut_list(&[piece], &catalog).unwrap();
    // The side is 200 tall and 298 deep. Its grain runs vertically, so its
    // length is the shorter 200, not the longer 298.
    let side = &rows[0];
    assert_eq!((side.length, side.width), (Length::mm(200), Length::mm(298)));
    assert!(side.grain);
}

#[test]
fn quotes_fields_that_contain_commas() {
    let catalog = Catalog::builtin();
    let piece = reference_bookcase().build(PieceId(0), "Hall, left", &catalog).unwrap();
    let csv = to_csv(&cut_list(&[piece], &catalog).unwrap());
    assert!(csv.lines().nth(1).unwrap().starts_with("A,\"Hall, left\",side,"));
}

#[test]
fn reports_an_unknown_edge_band() {
    let catalog = Catalog::builtin();
    let mut piece = reference_bookcase().build(PieceId(0), "Bookcase", &catalog).unwrap();
    let band = piece.parts[0].edge_banding.values_mut().next().unwrap();
    *band = EdgeBandId::new("abs-1");
    assert_eq!(
        cut_list(&[piece], &catalog),
        Err(CutListError::UnknownEdgeBand { label: "A".to_string(), band: "abs-1".to_string() })
    );
}

#[test]
fn rejects_banding_on_a_face() {
    let catalog = Catalog::builtin();
    let mut piece = reference_bookcase().build(PieceId(0), "Bookcase", &catalog).unwrap();
    piece.parts[0].edge_banding.insert(Direction::PosX, EdgeBandId::new("pvc-2"));
    assert_eq!(
        cut_list(&[piece], &catalog),
        Err(CutListError::BandOnFace { label: "A".to_string(), direction: Direction::PosX })
    );
}
```

- [x] **Step 2: Run the tests to verify they fail**

Run: `cargo test -p joinwright-output`
Expected: compile error, `file not found for module cutlist`.

- [x] **Step 3: Write the cut list**

`crates/joinwright-output/src/cutlist.rs`:

```rust
//! Cut lists: the size every part is cut to, and its edge banding.

use joinwright_core::catalog::Catalog;
use joinwright_core::geometry::{Axis, Direction};
use joinwright_core::material::{EdgeBandId, Grain, MaterialId};
use joinwright_core::part::{Part, Role};
use joinwright_core::piece::Piece;
use joinwright_core::units::Length;
use thiserror::Error;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CutListRow {
    pub label: String,
    pub piece: String,
    pub role: Role,
    pub material: MaterialId,
    pub length: Length,
    pub width: Length,
    pub thickness: Length,
    pub quantity: u32,
    /// True when the material has grain, so the length must run along it.
    pub grain: bool,
    /// Banded edges in workshop notation, for example `("L1", pvc-2)`.
    pub edge_banding: Vec<(String, EdgeBandId)>,
}

#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum CutListError {
    #[error("part {label} uses unknown material {material:?}")]
    UnknownMaterial { label: String, material: String },
    #[error("part {label} uses unknown edge band {band:?}")]
    UnknownEdgeBand { label: String, band: String },
    #[error("part {label} has edge banding on a face ({direction:?}); only edges can be banded")]
    BandOnFace { label: String, direction: Direction },
}

pub fn cut_list(pieces: &[Piece], catalog: &Catalog) -> Result<Vec<CutListRow>, CutListError> {
    let mut rows = Vec::new();
    for piece in pieces {
        for part in &piece.parts {
            rows.push(row_for(piece, part, catalog)?);
        }
    }
    Ok(rows)
}

fn row_for(piece: &Piece, part: &Part, catalog: &Catalog) -> Result<CutListRow, CutListError> {
    let material = catalog.material(&part.material).ok_or_else(|| CutListError::UnknownMaterial {
        label: part.label.clone(),
        material: part.material.0.clone(),
    })?;
    if let Some(&direction) = part.edge_banding.keys().find(|d| !part.is_edge(**d)) {
        return Err(CutListError::BandOnFace { label: part.label.clone(), direction });
    }
    let has_grain = material.grain != Grain::None;
    let [a, b] = part.face_axes();
    let (length_axis, width_axis) = match part.grain_axis {
        Some(g) if has_grain && g == a => (a, b),
        Some(g) if has_grain && g == b => (b, a),
        _ if part.bounds.extent(a) >= part.bounds.extent(b) => (a, b),
        _ => (b, a),
    };

    let band_thickness = |direction: Direction| -> Result<Length, CutListError> {
        match part.edge_banding.get(&direction) {
            None => Ok(Length::ZERO),
            Some(id) => catalog.edge_band(id).map(|e| e.thickness).ok_or_else(|| {
                CutListError::UnknownEdgeBand { label: part.label.clone(), band: id.0.clone() }
            }),
        }
    };
    let cut = |axis: Axis| -> Result<Length, CutListError> {
        Ok(part.bounds.extent(axis)
            - band_thickness(Direction::along(axis, true))?
            - band_thickness(Direction::along(axis, false))?)
    };

    let edges = [
        ("L1", Direction::along(width_axis, false)),
        ("L2", Direction::along(width_axis, true)),
        ("W1", Direction::along(length_axis, false)),
        ("W2", Direction::along(length_axis, true)),
    ];
    let edge_banding = edges
        .iter()
        .filter_map(|(name, direction)| {
            part.edge_banding.get(direction).map(|id| (name.to_string(), id.clone()))
        })
        .collect();

    Ok(CutListRow {
        label: part.label.clone(),
        piece: piece.name.clone(),
        role: part.role,
        material: part.material.clone(),
        length: cut(length_axis)?,
        width: cut(width_axis)?,
        thickness: part.thickness(),
        quantity: 1,
        grain: has_grain,
        edge_banding,
    })
}

/// Writes rows as CSV with millimeter values, ready for a panel saw optimizer.
pub fn to_csv(rows: &[CutListRow]) -> String {
    let mut out = String::from(
        "label,piece,role,material,length_mm,width_mm,thickness_mm,quantity,grain,edge_banding\n",
    );
    for row in rows {
        let banding = row
            .edge_banding
            .iter()
            .map(|(edge, id)| format!("{edge}={}", id.0))
            .collect::<Vec<_>>()
            .join(";");
        let fields = [
            csv_field(&row.label),
            csv_field(&row.piece),
            row.role.as_str().to_string(),
            csv_field(&row.material.0),
            row.length.to_string(),
            row.width.to_string(),
            row.thickness.to_string(),
            row.quantity.to_string(),
            if row.grain { "yes" } else { "no" }.to_string(),
            csv_field(&banding),
        ];
        out.push_str(&fields.join(","));
        out.push('\n');
    }
    out
}

fn csv_field(text: &str) -> String {
    if text.contains([',', '"', '\n']) {
        format!("\"{}\"", text.replace('"', "\"\""))
    } else {
        text.to_string()
    }
}
```

- [x] **Step 4: Run the tests to verify they pass**

Run: `cargo test -p joinwright-output`
Expected: PASS, 5 tests. If `reference_bookcase_cut_list` fails, compare line by line with the reference numbers in Task 6 before changing anything: the expected CSV is the specification.

- [x] **Step 5: Commit**

```bash
git add crates/joinwright-output/
git commit -m "Add the cut list and CSV export"
```

---

### Task 9: Property tests for any carcass

The example tests check one bookcase. These check rules that must hold for every carcass the template accepts.

**Files:**
- Test: `crates/joinwright-core/tests/carcass_props.rs`

- [x] **Step 1: Write the property tests**

`crates/joinwright-core/tests/carcass_props.rs`:

```rust
use joinwright_core::catalog::Catalog;
use joinwright_core::geometry::{Aabb, Axis, Vec3};
use joinwright_core::hardware::HardwareId;
use joinwright_core::material::MaterialId;
use joinwright_core::part::Role;
use joinwright_core::piece::{Piece, PieceId};
use joinwright_core::template::{BackStyle, CarcassParams, Connector, Template, TopBottomStyle};
use joinwright_core::units::Length;
use proptest::prelude::*;
use std::collections::BTreeSet;

/// Builds params whose shelf requests always fit, so the template must accept them.
#[allow(clippy::too_many_arguments)]
fn params(
    width: i64,
    height: i64,
    depth: i64,
    over_sides: bool,
    back: u8,
    confirmat: bool,
    fixed: &[i64],
    adjustable: &[i64],
) -> CarcassParams {
    let t = 18;
    // Fixed shelf undersides between 18 and height - 36.
    let fixed_span = Length::mm(height - 3 * t);
    let fixed_shelves = fixed
        .iter()
        .map(|&f| Length::mm(t) + Length::from_um(fixed_span.um() * f / 1000))
        .collect();
    // Adjustable requests low enough that snapping up by half a pitch still fits.
    let adjustable_span = Length::mm(height - 3 * t - 32 - 32 - 16);
    let adjustable_shelves = adjustable
        .iter()
        .map(|&f| Length::mm(t + 32) + Length::from_um(adjustable_span.um() * f / 1000))
        .collect();
    CarcassParams {
        width: Length::mm(width),
        height: Length::mm(height),
        depth: Length::mm(depth),
        material: MaterialId::new("melamine-white-18"),
        top_bottom: if over_sides { TopBottomStyle::OverSides } else { TopBottomStyle::BetweenSides },
        back: match back {
            0 => BackStyle::Open,
            1 => BackStyle::Grooved { material: MaterialId::new("hdf-3") },
            _ => BackStyle::Applied {
                material: MaterialId::new("hdf-3"),
                screw: HardwareId::new("screw-3.5x16"),
            },
        },
        connector: if confirmat {
            Connector::Confirmat { screw: HardwareId::new("confirmat-7x50") }
        } else {
            Connector::CamDowel { cam: HardwareId::new("cam-15"), dowel: HardwareId::new("dowel-8x30") }
        },
        front_edge_band: None,
        fixed_shelves,
        adjustable_shelves,
        shelf_pin: HardwareId::new("shelf-pin-5"),
    }
}

fn build(p: &CarcassParams) -> Piece {
    Template::Carcass(p.clone())
        .build(PieceId(0), "Prop", &Catalog::builtin())
        .expect("generated params are always valid")
}

proptest! {
    #[test]
    fn every_carcass_is_well_formed(
        width in 300i64..2400,
        height in 300i64..2600,
        depth in 150i64..700,
        over_sides in any::<bool>(),
        back in 0u8..3,
        confirmat in any::<bool>(),
        fixed in proptest::collection::vec(0i64..=1000, 0..3),
        adjustable in proptest::collection::vec(0i64..=1000, 0..3),
    ) {
        let p = params(width, height, depth, over_sides, back, confirmat, &fixed, &adjustable);
        let piece = build(&p);
        let outer = Aabb::from_corners(Vec3::ZERO, Vec3::mm(width, depth, height));

        // The back panel of a grooved carcass reaches into the grooves, but every
        // part still lies inside the overall box.
        for part in &piece.parts {
            prop_assert!(outer.contains(&part.bounds), "part {} leaves the carcass", part.label);
            for axis in Axis::ALL {
                prop_assert!(part.bounds.extent(axis) > Length::ZERO, "part {} is flat", part.label);
            }
        }

        // Labels are unique.
        let labels: BTreeSet<&str> = piece.parts.iter().map(|p| p.label.as_str()).collect();
        prop_assert_eq!(labels.len(), piece.parts.len());

        // Every connection points at real parts, and every part is connected.
        let mut connected = BTreeSet::new();
        for c in &piece.connections {
            prop_assert!(piece.part(c.host).is_some());
            prop_assert!(piece.part(c.guest).is_some());
            prop_assert_ne!(c.host, c.guest);
            connected.insert(c.host);
            connected.insert(c.guest);
        }
        prop_assert_eq!(connected.len(), piece.parts.len());

        // Sides, top and bottom never overlap each other.
        let frame: Vec<_> = piece
            .parts
            .iter()
            .filter(|p| matches!(p.role, Role::Side | Role::Top | Role::Bottom))
            .collect();
        for (i, a) in frame.iter().enumerate() {
            for b in &frame[i + 1..] {
                prop_assert!(!a.bounds.overlaps(&b.bounds), "{} overlaps {}", a.label, b.label);
            }
        }

        // The same inputs always give the same piece.
        prop_assert_eq!(build(&p), piece);
    }
}
```

- [x] **Step 2: Run the property tests**

Run: `cargo test -p joinwright-core --test carcass_props`
Expected: PASS, 1 test (proptest runs 256 cases). A failure prints the smallest failing input; fix the template, not the test, unless the test's input range is wrong.

- [x] **Step 3: Run the whole workspace with lints**

Run: `cargo test --workspace`
Expected: every test passes.

Run: `cargo fmt --all -- --check`
Expected: no output. If it lists files, run `cargo fmt --all` and include the changes in the commit.

Run: `cargo clippy --workspace --all-targets -- -D warnings`
Expected: no warnings.

- [x] **Step 4: Commit and push**

```bash
git add crates/joinwright-core/tests/carcass_props.rs
git commit -m "Add property tests for the carcass template"
git push
```

---

## Done when

- `cargo test --workspace`, `cargo fmt --all -- --check` and `cargo clippy --workspace --all-targets -- -D warnings` all pass.
- The reference bookcase produces exactly the CSV in Task 8.
- Everything is pushed to `main` on GitHub.

Next: plan 1B (joinery, validators, command engine and hardware list), written against this code.
