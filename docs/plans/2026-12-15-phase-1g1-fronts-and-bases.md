# Fronts and bases (plan 1G1) Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** A carcass can stand on a plinth or legs and carry doors on cup hinges, drawers on side mounted runners and handles, all placed by rule, with warnings for shelves that sag and fronts that are too wide.

**Architecture:** Everything goes through the existing path: `CarcassParams` grows optional fields, the carcass template adds parts and connections, `joinwright-joinery` compiles new joints into holes, `joinwright-check` checks them and adds warnings, the hardware list counts the new fittings, and the MCP server and FreeCAD pick it all up. The design is [docs/design/2026-12-15-more-furniture.md](../design/2026-12-15-more-furniture.md).

**Tech Stack:** Rust 2024, the existing crates. No new dependencies.

---

## Ground rules for every task

- Test first: write the failing test, watch it fail for the right reason, then make it pass.
- Every new field in `CarcassParams` is `#[serde(default)]` and its default builds exactly what the template builds today. Every existing test keeps passing unchanged, except tests that destructure `Template` irrefutably, which may switch to `let Template::Carcass(p) = .. else { unreachable!() }`.
- All lengths are `Length` (integer micrometers). Write numbers in tests as `Length::mm(..)` or `"..."` strings in JSON, never floats, except in the sag check.
- Every new error is a `TemplateError` or `JoineryError` variant whose message gives the numbers and the fix, like the existing ones.
- Gates after each task: `cargo fmt --all -- --check`, `cargo clippy --workspace --all-targets --all-features -- -D warnings`, `cargo test --workspace --all-features`, and from Task 8 on `cargo xtask freecad-check --freecad D:\FreeCAD`.
- Project text in my voice, no em or en dashes, no Co-Authored-By or any Claude trailer in commits.

## Frame and reference numbers

The carcass frame is unchanged: x across the width from the left outside face, y from the front edge (y = 0) toward the back, z up from the floor. Fronts sit in front of the carcass, at y from minus the front thickness to 0.

Built-in catalog values used below: board 18 mm, `front_gap` 3, `system32_front_setback` 37, `system32_pitch` 32, back groove setback 10, hdf 3, groove extra width 1.

**Reference kitchen base unit** (used by several tasks): width 600, height 870, depth 560, `melamine-white-18`, top and bottom between the sides, grooved `hdf-3` back, `cam-15` with `dowel-8x30`, front edge band `pvc-2`, `base: plinth` height 150 (setback defaults to 50), fronts: a drawer of height 140 on top of one door hinged left with no height, handle `handle-bar-128`.

- Front zone: z 150 to 870, so 720 tall. Two fronts and two gaps leave 714: door 574, drawer 140.
- Door: x 1.5 to 598.5, z 151.5 to 725.5, y −18 to 0. Drawer front: x 1.5 to 598.5, z 728.5 to 868.5.
- Door hinges: 574 ≤ 900, so two, at z 251.5 and 625.5. Left hinge cups: center x 23 (1.5 + 4 + 35/2), entry on the door's back face y = 0, drilling toward −y, 35 across, 13 deep. Plate holes on the left side's inside face x = 18 drilling +x, y = 37, at z 235.5 and 267.5 (and 609.5, 641.5), 5 across, 12 deep.
- Drawer box: inside the shelf depth 560 − 10 − 3 − 1 = 546, minus `drawer_rear_clearance` 10, leaves 536, so `runner-ball-500`. Box outside x 30.5 to 569.5 (18 + 12.5 to 582 − 12.5), sides 16 thick, front and back between them (x 46.5 to 553.5), y 0 to 500, box z from max(728.5, 168) + 5 = 733.5 to min(868.5 − 30, 852 − 5) = 838.5.
- Handles: drawer front 140 ≤ 250, so the drawer handle is horizontal and centered: holes at x 236 and 364, z 798.5. The door is hinged left, so its handle is vertical at x 548.5 (598.5 − 50), its top hole at z 675.5 (725.5 − 50) and its lower hole at 547.5.

**Reference chest**: width 800, height 900, depth 450, same board and connector, applied back is not needed: back `open`, `base: legs` with `leg-adjustable-100`, four drawers with no heights (graduated). Front zone z 100 to 900, 800 tall. Four fronts and four gaps leave 788. Weights from the top 1, 1.2, 1.44, 1.728 (sum 5.368); each front is rounded to whole millimeters from the top down and the bottom front takes the remainder: 147, 176, 211, 254. From the bottom up: z 101.5 to 355.5, 358.5 to 569.5, 572.5 to 748.5, 751.5 to 898.5.

## File structure

- `crates/joinwright-core/catalog/builtin.json`: new materials, hardware, rules, version `2026.12.0`, `compatible_versions`.
- `crates/joinwright-core/src/hardware.rs`: `HingeSpec`, `RunnerSpec`, `HandleSpec`, `LegSpec` and their `HardwareKind` variants.
- `crates/joinwright-core/src/catalog.rs`: new `Rules` fields, `HingeCount`, `compatible_versions`, `accepts_version`, validation.
- `crates/joinwright-core/src/part.rs`: roles `Plinth`, `Door`, `DrawerFront`, `DrawerSide`, `DrawerBoxFront`, `DrawerBoxBack`, `DrawerBottom`.
- `crates/joinwright-core/src/connection.rs`: joints `Hinge`, `Runner`, `FrontScrews`, `Handle`, `Leg`, and `Joint::is_single_part`.
- `crates/joinwright-core/src/feature.rs`: hole kinds `HingeCup`, `HingePlate`, `RunnerCarcass`, `RunnerBox`, `HandleBolt`, `LegScrew` (front screws reuse `ScrewClearance` and `ScrewPilot`).
- `crates/joinwright-core/src/template/builder.rs` (new): the `Builder` moved out of `carcass.rs`.
- `crates/joinwright-core/src/template/base.rs` (new): plinth and legs.
- `crates/joinwright-core/src/template/fronts.rs` (new): the front layout (pure arithmetic), doors, drawers and handles.
- `crates/joinwright-joinery/src/fittings.rs` (new): hinge, runner, front screw, handle and leg placement.
- `crates/joinwright-joinery/src/lib.rs`: group centers instead of the piece center; dispatch for the new joints.
- `crates/joinwright-check/src/structure.rs`: single part joints allowed.
- `crates/joinwright-check/src/proportion.rs` (new): `SHELF_SAG`, `DOOR_TOO_WIDE`, `DRAWER_TOO_WIDE` warnings.
- `crates/joinwright-output/src/hardware.rs`: counting per connection.
- `crates/joinwright-scene/src/scene.rs`: colors per role, fittings (handle bars, legs) as extra solids.
- `crates/joinwright-freecad/src/draw.rs`: draws fittings.
- `crates/joinwright-mcp/src/lib.rs`: instructions and tool descriptions.

---

### Task 1: Catalog additions and compatible versions

**Files:** `crates/joinwright-core/catalog/builtin.json`, `src/hardware.rs`, `src/catalog.rs`, `src/project.rs`, `crates/joinwright-engine/src/lib.rs`, tests in `crates/joinwright-core/tests/` and the engine.

- [ ] **Step 1: Tests.** Write failing tests that:
  1. `Catalog::builtin()` has version `2026.12.0`, lists `2026.11.0` in `compatible_versions`, and contains every entry below with the right kind.
  2. A project whose `catalog_version` is `2026.11.0` loads into the engine (`load` / `import_project`), and exporting it gives `2026.12.0`. A project with `1999.1.0` is still refused with `CATALOG_MISMATCH`.
  3. `validate()` refuses: a `hinge_counts` table that is empty, not strictly rising in `up_to`, or with a count below 2; `drawer_grading_percent` below 100; a rule that names a missing material or hardware or one of the wrong kind (`drawer_box_material` must be a material, `drawer_bottom_material` a material, `drawer_box_screw` a confirmat, `drawer_front_screw` a screw); a runner whose holes lie beyond its length or are not rising; a hinge whose `cup_depth` plus `min_material_behind_hole` exceeds `min_door_thickness`; a handle with zero `centers`.
- [ ] **Step 2: Implement.**
  - `hardware.rs`, each spec `deny_unknown_fields`, each new `HardwareKind` variant with its `name()` (`hinge`, `runner`, `handle`, `leg`):
    - `HingeSpec { cup_diameter, cup_depth, cup_edge_distance, plate_setback, plate_hole_spacing, plate_hole_diameter, plate_hole_depth, min_door_thickness }`
    - `RunnerSpec { length, side_clearance, carcass_holes: Vec<Length>, box_holes: Vec<Length>, hole_height, carcass_hole_diameter, carcass_hole_depth, box_hole_diameter, box_hole_depth, min_box_height }`. Hole positions are measured from the front end of the runner; `hole_height` is above the underside of the box.
    - `HandleSpec { centers, hole_diameter, length, projection }`
    - `LegSpec { height, foot_diameter, screw_square, pilot_diameter, pilot_depth }`: four screws at the corners of a square `screw_square` wide, centered on the leg.
  - `catalog.rs`: `compatible_versions: Vec<String>` with `#[serde(default)]`, `pub fn accepts_version(&self, v: &str) -> bool`. Use it in `project.rs:99` and `engine/src/lib.rs:275`, and set the loaded project's `catalog_version` to the catalog's own version once accepted.
  - New `Rules` fields: `front_gap` 3, `hinge_end_distance` 100, `hinge_counts: Vec<HingeCount { up_to: Length, count: u32 }>` = 900→2, 1600→3, 2000→4, 2600→5, `drawer_box_material` "melamine-white-16", `drawer_bottom_material` "hdf-3", `drawer_box_screw` "confirmat-7x50", `drawer_front_screw` "screw-3.5x25", `drawer_box_bottom_clearance` 5, `drawer_box_top_clearance` 30, `drawer_rear_clearance` 10, `drawer_bottom_setback` 10, `drawer_grading_percent: u32` 120, `handle_edge_distance` 50, `handle_center_up_to` 250, `tall_door_from` 1200, `plinth_setback` 50, `min_plinth_height` 60, `leg_inset` 50, `leg_middle_from` 1000, `min_front_size` 100, `shelf_load_n_per_m2: u32` 1000, `max_sag_ratio: u32` 200, `max_door_width` 600, `max_drawer_width` 1000.
  - `builtin.json`: version `2026.12.0`, `"compatible_versions": ["2026.11.0"]`, the rules above, and:
    - material `melamine-white-16` (chipboard, 16, 2800 x 2070, no grain, E 3000, 650 kg/m3);
    - screw `screw-3.5x25` (3.5, 25, pilot 2);
    - hinge `hinge-110` (35, 13, 4, 37, 32, 5, 12, min door 16);
    - runners `runner-ball-300` to `runner-ball-500` in 50 mm steps, `side_clearance` 12.5, `hole_height` 22.5, carcass holes 3 across 10 deep, box holes 2.5 across 10 deep, `min_box_height` 60, holes: 300 [37, 261] / [35, 227]; 350 [37, 293] / [35, 259]; 400 [37, 261, 357] / [35, 323]; 450 [37, 293, 421] / [35, 355]; 500 [37, 261, 453] / [35, 419];
    - handles `handle-bar-96`, `handle-bar-128`, `handle-bar-160` (hole 5, length centers + 32, projection 30);
    - leg `leg-adjustable-100` (height 100, foot 30, square 40, pilot 3, depth 10).
  - Check `confirmat-7x50` accepts a 16 mm board (it does: 16 to 19).
- [ ] **Step 3:** Gates, then commit "Add fronts, drawers and legs to the catalog".

### Task 2: Ready the engine for parts that are not the box

No behavior change for existing designs; this is what makes the later tasks safe.

**Files:** `crates/joinwright-core/src/template/{mod.rs,builder.rs,carcass.rs}`, `crates/joinwright-joinery/src/{lib.rs,panels.rs,connectors.rs}`, `crates/joinwright-core/src/connection.rs`, `crates/joinwright-check/src/structure.rs`, `crates/joinwright-output/src/hardware.rs`, new golden test files.

- [ ] **Step 1: Golden test first.** Before changing anything, add `crates/joinwright-joinery/tests/golden.rs` that builds and compiles eight carcasses (both top and bottom styles, both connectors, the three back styles with an adjustable and a fixed shelf each) and compares every part's features and the hardware list against a JSON fixture under `tests/golden/`. Generate the fixture once from the current code with an `#[ignore]`d helper test that writes it, commit it, and make the real test compare. It must pass before and after this task.
- [ ] **Step 2: Builder.** Move `Builder` from `carcass.rs` into `template/builder.rs` as `pub(super)`, with a way to add a part with banding on chosen edges (fronts are banded on all four edges), and `connect`. `carcass.rs` uses it unchanged.
- [ ] **Step 3: Group centers.** Replace `piece_center` in `joinery/src/lib.rs` with the center of a joint's structural group: the connected component that holds the host, following only `CamDowel`, `Confirmat`, `BackGroove`, `BackScrews` and `ShelfPins` connections, and the center of the union of those parts' bounds. Cam housing faces (`JointContext::inside_face`) and the back groove's widening side (`panels.rs:28`) use it. Add a test: a carcass plus a loose extra part joined by a `Handle` joint (Task 2 step 4) far in front of it keeps exactly the golden features.
- [ ] **Step 4: Single part joints.** Add `Joint::Hinge { hinge }`, `Runner { runner }`, `FrontScrews { screw }`, `Handle { handle }`, `Leg { leg }` (all `HardwareId`) and `Joint::is_single_part()` (true for `Handle` and `Leg`). `SELF_CONNECTION` is no longer raised for single part joints, and a single part joint between two different parts is a new error `SINGLE_PART_JOINT`. Joinery returns `JoineryError::NotYetSupported` for the new joints until their tasks.
- [ ] **Step 5: Count per connection.** Rewrite the hardware list so each connection contributes `fittings(joint, holes of that connection)`: today's joints count exactly their anchor holes as before (golden test), `Hinge` one per `HingeCup`, `Runner` one per connection, `FrontScrews` one per `ScrewPilot`, `Handle` one per connection, `Leg` one per connection. Remove the `_ => None` wildcard so a new joint must say how it counts.
- [ ] **Step 6:** Gates, commit "Ready the engine for fronts and fittings".

### Task 3: Plinths and legs

**Files:** `template/carcass.rs`, `template/base.rs`, `part.rs` (`Role::Plinth`), `joinery/src/fittings.rs`, tests in `crates/joinwright-core/tests/base.rs` and `crates/joinwright-joinery/tests/fittings.rs`.

- [ ] **Step 1: Tests.**
  - `base: {"type": "plinth", "height": "150"}` on the reference kitchen box (no fronts): the sides run z 0 to 870, the bottom sits at z 150 to 168, a part labelled after the shelves with role `plinth` spans x 18 to 582, y 50 to 68, z 0 to 150, and it is joined to both sides with the carcass connector. Shelves and pin rows are measured from the floor, so the lowest allowed fixed shelf is 168 and the pin grid starts 32 above 168.
  - `setback` given as 70 moves the plinth to y 70 to 88. A plinth with `top_bottom: over_sides` is refused (`PlinthNeedsSidesToFloor`). A plinth lower than `min_plinth_height` or leaving less than 100 mm of inside height is refused with the numbers.
  - `base: {"type": "legs", "leg": "leg-adjustable-100"}` on the reference chest box: every carcass part is 100 higher than without a base and the carcass stands from z 100 to 900. Four `Leg` connections on the bottom, centered at x 68 and 732, y 50 and 400 (the bottom spans x 18 to 782, y 0 to 450), each with four `LegScrew` pilots (3 across, 10 deep) drilled up into the bottom's underside at z 100, at ±20 in x and y. A width over 1000 adds a leg at the middle of the front and back rows (six).
  - The hardware list counts `leg-adjustable-100` × 4 and the plinth's connector fittings.
- [ ] **Step 2: Implement.** `Base` enum, tagged `type`, `deny_unknown_fields`: `Plinth { height, #[serde(default)] setback: Option<Length> }` and `Legs { leg: HardwareId }`, field `base: Option<Base>` on `CarcassParams`. `height` stays the overall height. Leg placement goes in `joinery/src/fittings.rs` (`legs`), derived from the bottom's bounds and the rules, like other joints.
- [ ] **Step 3:** Gates, commit "Stand a carcass on a plinth or legs".

### Task 4: The front layout and doors

**Files:** `template/fronts.rs`, `template/carcass.rs`, `part.rs` (`Door`, `DrawerFront`), `joinery/src/fittings.rs` (`hinge`), tests `crates/joinwright-core/tests/fronts.rs`, `crates/joinwright-joinery/tests/fittings.rs`.

- [ ] **Step 1: Layout tests (pure).** `fronts::layout(zone_low, zone_high, sections, rules) -> Result<Vec<FrontSlot>, TemplateError>`: the reference kitchen gives door 151.5 to 725.5 and drawer 728.5 to 868.5; the reference chest gives the four slots above. Also: sized fronts that don't fit are refused with the space left; a front under `min_front_size` is refused; `split: even` on the chest gives four fronts of 197 (788 / 4).
- [ ] **Step 2: Parameters.** `fronts: Option<Fronts>` on `CarcassParams`:
  ```rust
  pub struct Fronts {
      #[serde(default)] pub material: Option<MaterialId>,     // carcass material
      #[serde(default)] pub edge_band: Option<EdgeBandId>,    // carcass front_edge_band
      #[serde(default)] pub handle: Option<HardwareId>,       // none: push to open
      #[serde(default)] pub handle_at: HandleAt,              // top (default) | bottom
      #[serde(default)] pub split: Split,                     // graduated (default) | even
      #[serde(default)] pub hinge: Option<HardwareId>,        // "hinge-110"
      pub sections: Vec<Section>,                             // bottom up, at least one
  }
  #[serde(tag = "type")]
  pub enum Section {
      Door { doors: Doors, #[serde(default)] height: Option<Length> },
      Drawer { #[serde(default)] height: Option<Length>, #[serde(default)] runner: Option<HardwareId> },
  }
  #[serde(tag = "hinged")] pub enum Doors { Left, Right, Pair }
  ```
  All `deny_unknown_fields`, `JsonSchema` under `schema`, with doc comments written for an AI reader (they become the tool schema).
- [ ] **Step 3: Door tests.** On the reference kitchen with only a door section (no height, hinged left): one `door` part x 1.5 to 598.5, z 151.5 to 868.5, y −18 to 0, banded on all four edges; two hinges at z 251.5 and 768.5 (868.5 − 100). With `hinged: pair` on an 800 wide carcass: doors x 1.5 to 398.5 and 401.5 to 798.5, each hinged on its own side. Hinge counts: door heights 900 → 2, 900.001 → 3, 1600 → 3, 2000 → 4, 2600 → 5, above 2600 refused. Holes as in the reference numbers. A fixed shelf at a height whose band (expanded by one pitch) covers a hinge's plate holes moves that hinge by 32 mm steps toward the door's middle: test with a fixed shelf at 600 on a door whose ideal middle hinge is at 610. A door whose hinges cannot all find a clear row is refused with `HingeBlocked` naming the door and the panel. A door thinner than the hinge's `min_door_thickness` is refused.
- [ ] **Step 4: Implement** the layout, door parts, `Joint::Hinge` connections (host the side, guest the door) and `joinery::fittings::hinge`, which computes positions from the door and side bounds, the hinge spec and the rules, and the keep out bands from every other part joined to the same side by a non `Hinge` joint. Fronts are labelled after every carcass part, bottom up.
- [ ] **Step 5:** Gates, commit "Hang doors on cup hinges".

### Task 5: Drawers

**Files:** `template/fronts.rs`, `part.rs` (`DrawerSide`, `DrawerBoxFront`, `DrawerBoxBack`, `DrawerBottom`), `joinery/src/fittings.rs` (`runner`, `front_screws`), tests.

- [ ] **Step 1: Tests** on the reference kitchen:
  - The drawer front is x 1.5 to 598.5, z 728.5 to 868.5. The runner chosen is `runner-ball-500`. The box parts: sides x 30.5 to 46.5 and 553.5 to 569.5, y 0 to 500, z 733.5 to 838.5; box front x 46.5 to 553.5, y 0 to 16; back y 484 to 500; the bottom is `hdf-3` in grooves in all four box parts (`BackGroove` joints), its underside `drawer_bottom_setback` (10) above the box underside, widened toward the box's middle.
  - Box sides take the box front and back with `confirmat-7x50`. The drawer front is joined to the box front by `FrontScrews` with `screw-3.5x25`: clearance through the box front, pilots 9 deep into the drawer front, two screws 50 in from each end of the box front at its mid height, and a third in the middle when the box front is longer than 600.
  - Runner holes: in each carcass side's inside face at y 37, 261, 453 and z 756 (733.5 + 22.5), 3 across 10 deep; in each box side's outer face at y 35 and 419, same z, 2.5 across 10 deep.
  - Refusals: a named runner longer than the depth allows; a box lower than the runner's `min_box_height`; a fixed or adjustable shelf inside a drawer's box height; a drawer narrower than `min_front_size`.
  - The chest: four drawers, each with its own box; the boxes don't collide; the hardware list counts 8 runners, 4 × 4 confirmats for the boxes, and the front screws.
- [ ] **Step 2: Implement.** Box height rule: from `max(front low, top face of the bottom) + drawer_box_bottom_clearance` to `min(front high − drawer_box_top_clearance, underside of the top − drawer_box_bottom_clearance)`. The runner is the longest catalog runner whose length is at most the shelf depth minus `drawer_rear_clearance`, unless the section names one. `Runner` joints: host the carcass side, guest the box side. Labels: each drawer's front, then its box parts (side, side, front, back, bottom), bottom drawer first.
- [ ] **Step 3:** Gates, commit "Fit drawers on runners".

### Task 6: Handles

**Files:** `template/fronts.rs`, `joinery/src/fittings.rs` (`handle`), tests.

- [ ] **Step 1: Tests** with the reference numbers: the drawer handle holes, the door handle holes, both through the front, drilled from the back face toward −y, 5 across. A drawer front taller than 250 puts the handle 50 below its top edge. A door taller than 1200 centers its handle. `handle_at: bottom` puts door handles with their lower hole 50 above the door's bottom. A pair of doors gets handles beside the middle gap. No `handle` means no handle joints. A front too small for the handle (centers + 2 × `handle_edge_distance` longer than the front) is refused.
- [ ] **Step 2: Implement** `Joint::Handle` on each front (host and guest the same front) and the placement in joinery.
- [ ] **Step 3:** Gates, commit "Put handles on fronts".

### Task 7: Proportion warnings

**Files:** `crates/joinwright-check/src/{proportion.rs,report.rs,lib.rs}`, tests.

- [ ] **Step 1: Tests.**
  - `SHELF_SAG`: sag = 5 · p · L⁴ · 12 / (384 · E · t³) with p = `shelf_load_n_per_m2` / 10⁶ N/mm², L the shelf length across its supports in mm, t its thickness, E the material's modulus; warn when sag > L / `max_sag_ratio`. An 800 wide melamine carcass (shelf 764 long) gives no warning (about 3.0 mm against 3.8); a 1000 wide one (964 long) warns (about 7.7 mm against 4.8); the same 1000 wide carcass in `birch-ply-18` does not. The message gives the sag, the limit and the fixes.
  - `DOOR_TOO_WIDE` for a single door 797 wide, not for a pair. `DRAWER_TOO_WIDE` for a drawer front over 1000.
  - All three are `Severity::Warning`, so the engine keeps the change and returns them in `warnings`.
- [ ] **Step 2: Implement** a `proportion` validator that runs after the others when there are no errors. Add the three codes to `Code`.
- [ ] **Step 3:** Gates, commit "Warn about sagging shelves and wide fronts".

### Task 8: MCP, scene and FreeCAD

**Files:** `crates/joinwright-mcp/src/{lib.rs,views.rs}`, `crates/joinwright-scene/src/scene.rs`, `crates/joinwright-freecad/src/{draw.rs,lib.rs}`, tests.

- [ ] **Step 1: MCP.** `INSTRUCTIONS` and the `add_carcass` / `update_carcass` descriptions mention bases, fronts, handles and the warnings. An MCP integration test adds the reference kitchen unit and gets the door, drawer, box parts and hinges in the result, and the hardware list counts `hinge-110` × 2, `runner-ball-500` × 2, `handle-bar-128` × 2.
- [ ] **Step 2: Scene.** Colors: fronts (door, drawer front) (0.97, 0.96, 0.93), drawer box parts (0.85, 0.83, 0.80), drawer bottom and back as the back color, plinth (0.55, 0.53, 0.50). Add `fittings: Vec<Fitting>` to each `Group`, built from the handle and leg connections: a handle is a bar 12 mm square from one hole center to the other (extended 16 mm past each), standing `projection` in front of the front; a leg is a cylinder `foot_diameter` across and `height` tall under its screw square. Scene tests pin both for the reference kitchen and chest. Include fittings in each group's hash.
- [ ] **Step 3: FreeCAD.** Draw fittings as `Part::Feature` objects marked `JoinwrightPart` with a dark grey (0.25, 0.25, 0.27) color, labelled "handle" and "leg". The self test adds the reference kitchen unit and checks its door, drawer and handles are drawn and every board's volume passes the existing checks.
- [ ] **Step 4:** Gates and `cargo xtask freecad-check`, commit "Show fronts, handles and legs".

## After the tasks

I check the reference kitchen unit, the chest and a two door wardrobe in the FreeCAD window, send the screenshots, update the README and the roadmap, and merge.
