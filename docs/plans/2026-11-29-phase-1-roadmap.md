# Joinwright phase 1 roadmap

Phase 1 is too big for one implementation plan, so I split it into eight plans. Each one ends in working, tested software, and each later plan is written once the one before it is done, so it can build on real code instead of guesses.

| Plan | What it builds | Working result |
|---|---|---|
| 1A | Workspace, exact units, geometry, catalog, furniture model, carcass template, project file, cut list | A bookcase described in JSON produces an exact cut list |
| 1B1 | Machining features, joinery compiler, hardware list | Every hole and groove placed exactly, and a counted hardware list |
| 1B2 | Validators, command engine with undo | Validated designs, rejected changes explained |
| 1D | MCP server over stdio and HTTP | Any MCP client designs a carcass end to end and gets the cut list and hardware list |
| 1C | Pure Rust geometry: meshes, glTF and hidden-line drawings of boxes with holes and grooves | Pictures and 3D files of a real carcass |
| 1E | Assembly planner | A checked, physically possible build order |
| 1F | Sheet layouts, label sheet, client booklet, Fluent translations in English and Russian | A printable PDF booklet in both languages |
| 1G | Desktop app with live MCP on localhost, CI, AI evaluation | The phase 1 finish line in the design doc (the app is optional for using Joinwright through MCP) |

Progress: plans 1A and 1B1 are done. Review fixes went beyond their original text (overflow policy, catalog validation, rejected unknown keys, up-front geometry checks, board fit checks, CSV hardening), so the code is the source of truth where the two differ.

## Two changes to the order

- **MCP first.** Plans 1B2 and 1D come next, so Joinwright is usable with any MCP client early: design, validation, cut list and hardware list. Drawings, assembly order and booklets then arrive through the same MCP tools, and the desktop app comes last.
- **Pure Rust for all of phase 1.** Every phase 1 part is an axis-aligned board with round holes and rectangular grooves, so meshes and hidden-line drawings are simple enough to write in Rust. The OpenCascade kernel (through cadrum, a C++ dependency) is deferred until curved and angled solid wood in phase 4 actually needs it. STEP export waits for that kernel too.

## Notes for later plans

- Plan 1B2: `Aabb::overlaps` ignores boxes with zero extent, so the validators need their own check that every part has a positive size on all three axes.
- Plan 1B2: `Aabb` normalizes swapped corners on load, but values near the `i64` limit still panic in `extent` and `size`, so input validation should enforce a sane size range.
- Plan 1B2: a loaded `Piece` is not checked yet. The validators must reject duplicate part ids or labels, connections that point at missing parts, banding on a face (`Part::is_edge`), a `thickness_axis` that is not the part's smallest extent, and a `grain_axis` equal to the `thickness_axis`.
- Plan 1B2: the template does not reject overlapping shelves (two fixed shelves 5 mm apart, two adjustable requests that snap to the same pin row, an adjustable shelf over a fixed one). The validators must catch them, ideally with a clear message when two requests snap to the same row. Shelves touching the bottom or top only touch, so a volume check won't flag them; consider a warning.
- Later: the catalog needs a few more fitting details. The cam housing depth should follow board thickness (roughly half the thickness plus 4.5 mm for 15 mm cams; check the maker's table). The back screw clearance hole should be about 0.5 mm larger than the thread. Confirmat screws need a head countersink. Screws need a minimum bite into the frame, not just any length over the back's thickness.
- Plan 1B2: the hardware list counts holes, so it silently undercounts a piece whose features are stale (for example joints changed without recompiling). The command engine must only ever hand freshly compiled pieces to the outputs, or the hardware list should reject a hole kind that doesn't belong to its joint.
- Plan 1B2: for blind holes, `compile` reports `LeavesPart` before `TooDeep`, which hides the hole kind and numbers. Report depth first for blind holes, or add the kind to `LeavesPart`. Also pin the board-fit checks with tests at 16, 19 and 20 mm and for the depth-behind reasons.
- Later: with a custom catalog the template can still accept a carcass that `compile` rejects (for example a very long back screw in a shallow frame). It fails safe with `TooDeep`, but the template should check it too. `Part::features` serializes, so add `skip_serializing` or reword its comment once manual parts are stored.
- Plan 1B2: when parts don't meet and a screw is also too short, `compile` reports the short screw. It should report the parts that don't meet first.
- Plan 1B2: joinery keeps blind holes and grooves from going too deep, but the validators must also check `min_hole_edge_distance` for every hole, holes drilled toward each other from opposite faces, and holes that collide, such as a shelf pin row landing on a fixed shelf's connectors. Shelf pins are drilled only at the row each shelf rests on; full columns of adjustment holes are a later option.
- Plan 1B2 or 1D: labels follow part order, so switching the back style or adding a fixed shelf renames later parts. Decide how labels stay attached to the same board across edits before messages such as "shelf D moved up 64 mm" depend on them.
- Later: decide the rear and top clearance for adjustable shelves (today a shelf touches an applied back), whether the pin grid should line up with the construction holes for line boring, and whether `shelf_pin` should be checked when there are no adjustable shelves.
- Plan 1D: project and template JSON errors only give a line and column. Consider `serde_path_to_error` so an AI client sees paths such as `pieces[0].height`, and consider collecting every failing piece instead of stopping at the first.
- Later: decide the migration policy before schema 2 exists. An old file should go through an explicit migration that returns the migrated project and a report of what changed, never serde defaults. Catalog updates need the same: resolve against both catalogs, show the difference, and only then rewrite `catalog_version`. Consider storing a catalog content hash so a locally edited catalog under the same version is noticed.
- Plan 1F: the cut list has one row per part (quantity 1) so labels survive. Group identical parts later on every field except label, piece and quantity, keeping the label list. Add one column per banded edge for optimizer import, finished size, trim and saw kerf. The file writer should add a UTF-8 byte order mark for Excel, and consider a decimal-comma locale option.
- Plan 1F: L1 and W1 are the low-coordinate edges today. Label sheets need a defined face-up view, because mirrored parts (left and right sides) can otherwise swap L1 and L2. Cut list errors should also name the piece, since labels restart at A in each piece.
- Plan 1B2: parts, connections and pieces do not reject unknown keys yet, and `edge_banding` defaults to empty, so a misspelled key loses banding. Add `deny_unknown_fields` once manual parts are stored. Also prefer rejecting boxes with swapped corners on load over normalizing them, and check that a part's thickness extent equals its material thickness.
- Plan 1B2 or 1D: part and connection ids are positional, like labels, so overrides cannot key on them yet. Settle id and label stability together before the MCP server builds on them.
- Plan 1D: `CutListRow` and the error enums are not `Serialize` and have no stable codes, which structured MCP errors will need. `Length` needs a hand-written JSON schema. The adjustable shelf error should report the snapped row and the highest valid row, so "1960 must sit between 18 and 1964" stops looking contradictory.
- Plan 1F: the cut list CSV only names the piece, so two pieces with the same name give identical rows; add a piece id column. Restrict catalog ids to `[a-z0-9._-]` so banding cells stay unambiguous. Decide the label alphabet (I and O read like 1 and 0) before label sheets exist, because changing it later renames parts. Consider banding for exposed rear and end edges.
- Later: template behavior is not versioned, so a template change would regenerate old jobs differently under the same schema and catalog. Add a template version or golden cut lists to the migration policy. `Length` panics on overflow only because this workspace enables release overflow checks; switch to checked arithmetic before publishing crates.
- Plan 1B1: joints carry no location. Joinery derives the host face, guest edge and connector positions from the two parts' boxes instead, and stores the result as features on the parts. If stored locations are ever needed, add them as `#[serde(default)]` fields so older JSON still loads.

## One change from the design

The command layer needs the joinery compiler and the validators, and those crates depend on `joinwright-core`. So the command layer lives in its own crate, `joinwright-engine`, instead of inside core. The design doc's crate table is updated to match.
