# Joinwright phase 1 roadmap

Phase 1 is too big for one implementation plan, so I split it into seven plans. Each one ends in working, tested software, and each later plan is written once the one before it is done, so it can build on real code instead of guesses.

| Plan | What it builds | Working result |
|---|---|---|
| 1A | Workspace, exact units, geometry, catalog, furniture model, carcass template, project file, cut list | A bookcase described in JSON produces an exact cut list |
| 1B | Joinery compiler, validators, command engine with undo, hardware list | Validated designs with every hole placed, rejected changes explained |
| 1C | Geometry backend on cadrum and OCCT, starting with a spike | STEP, glTF and hidden-line SVG of a real carcass |
| 1D | MCP server over stdio, headless | An AI client designs a carcass end to end |
| 1E | Assembly planner | A checked, physically possible build order |
| 1F | Sheet layouts, label sheet, client booklet, Fluent translations in English and Russian | A printable PDF booklet in both languages |
| 1G | Desktop app with live MCP on localhost, CI, AI evaluation | The phase 1 finish line in the design doc |

Plan 1C can start any time after 1A. I'll run its spike early, because cadrum is the riskiest dependency.

## Notes for later plans

- Plan 1B: `Aabb::overlaps` ignores boxes with zero extent, so the validators need their own check that every part has a positive size on all three axes.
- Plan 1B: `Aabb` normalizes swapped corners on load, but values near the `i64` limit still panic in `extent` and `size`, so input validation should enforce a sane size range.
- Plan 1B: a loaded `Piece` is not checked yet. The validators must reject duplicate part ids or labels, connections that point at missing parts, banding on a face (`Part::is_edge`), a `thickness_axis` that is not the part's smallest extent, and a `grain_axis` equal to the `thickness_axis`.
- Plan 1B: the template does not reject overlapping shelves (two fixed shelves 5 mm apart, two adjustable requests that snap to the same pin row, an adjustable shelf over a fixed one). The validators must catch them, ideally with a clear message when two requests snap to the same row. Shelves touching the bottom or top only touch, so a volume check won't flag them; consider a warning.
- Plan 1B: board thickness against the connector's `min_board_thickness` is not checked by the template.
- Plan 1B or 1D: labels follow part order, so switching the back style or adding a fixed shelf renames later parts. Decide how labels stay attached to the same board across edits before messages such as "shelf D moved up 64 mm" depend on them.
- Later: decide the rear and top clearance for adjustable shelves (today a shelf touches an applied back), whether the pin grid should line up with the construction holes for line boring, and whether `shelf_pin` should be checked when there are no adjustable shelves.
- Plan 1D: project and template JSON errors only give a line and column. Consider `serde_path_to_error` so an AI client sees paths such as `pieces[0].height`, and consider collecting every failing piece instead of stopping at the first.
- Later: decide the migration policy before schema 2 exists. An old file should go through an explicit migration that returns the migrated project and a report of what changed, never serde defaults. Catalog updates need the same: resolve against both catalogs, show the difference, and only then rewrite `catalog_version`. Consider storing a catalog content hash so a locally edited catalog under the same version is noticed.
- Plan 1F: the cut list has one row per part (quantity 1) so labels survive. Group identical parts later on every field except label, piece and quantity, keeping the label list. Add one column per banded edge for optimizer import, finished size, trim and saw kerf. The file writer should add a UTF-8 byte order mark for Excel, and consider a decimal-comma locale option.
- Plan 1F: L1 and W1 are the low-coordinate edges today. Label sheets need a defined face-up view, because mirrored parts (left and right sides) can otherwise swap L1 and L2. Cut list errors should also name the piece, since labels restart at A in each piece.
- Plan 1B: joints carry no location yet. When joinery needs the host face, guest edge and positions, add them as `#[serde(default)]` fields so older JSON still loads.

## One change from the design

The command layer needs the joinery compiler and the validators, and those crates depend on `joinwright-core`. So the command layer lives in its own crate, `joinwright-engine`, instead of inside core. The design doc's crate table is updated to match.
