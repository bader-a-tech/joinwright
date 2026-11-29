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
- Plan 1B: joints carry no location yet. When joinery needs the host face, guest edge and positions, add them as `#[serde(default)]` fields so older JSON still loads.

## One change from the design

The command layer needs the joinery compiler and the validators, and those crates depend on `joinwright-core`. So the command layer lives in its own crate, `joinwright-engine`, instead of inside core. The design doc's crate table is updated to match.
