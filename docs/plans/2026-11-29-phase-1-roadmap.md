# Joinwright phase 1 roadmap

Phase 1 is too big for one implementation plan, so I split it into eight plans. Each one ends in working, tested software, and each later plan is written once the one before it is done, so it can build on real code instead of guesses.

| Plan | What it builds | Working result |
|---|---|---|
| 1A | Workspace, exact units, geometry, catalog, furniture model, carcass template, project file, cut list | A bookcase described in JSON produces an exact cut list |
| 1B1 | Machining features, joinery compiler, hardware list | Every hole and groove placed exactly, and a counted hardware list |
| 1B2 | Validators, command engine with undo | Validated designs, rejected changes explained |
| 1D | MCP server over stdio and HTTP | Any MCP client designs a carcass end to end and gets the cut list and hardware list |
| 1C | Joinwright for FreeCAD: a Rust add-on that draws the design live in FreeCAD | Ask an AI for a bookcase and watch it appear in FreeCAD, every hole and groove included |
| 1H | Joinwright as FreeCAD's MCP server: general FreeCAD tools for any AI agent, with the furniture tools on top | An agent works in the open FreeCAD document, furniture included |
| 1G | More furniture: doors, drawers, plinths, then tables, wardrobes and kitchens, with proportion and spacing rules | An AI designs good-looking furniture, not just boxes |
| 1E | Assembly planner | A checked, physically possible build order |
| 1F | Sheet layouts, label sheet, client booklet, Fluent translations in English and Russian | A printable PDF booklet in both languages |

Progress: plans 1A, 1B1, 1B2, 1D, 1C and 1H are done, and 1G continues on top of 1H. 1G1 is done: plinths, legs, doors, drawers, handles and proportion warnings. 1G2 has started with placement: pieces stand where the agent puts them, turned in quarter turns, with a PIECES_OVERLAP warning and a design guide for agents. The rest of 1G2 (add_pieces, worktops, desks and hanging rails) and then 1G3 come next. Review fixes went beyond their original text (overflow policy, catalog validation, rejected unknown keys, up-front geometry checks, board fit checks, CSV hardening, shelf spacing and cam clearance checks in the template, engine limits and id rules), so the code is the source of truth where the two differ.

## FreeCAD instead of an app of my own

The point of Joinwright is to design furniture with any AI inside a real open-source CAD program, so it lives in FreeCAD instead of an app of my own. The Rust engine stays the brain and decides every dimension, hole and check; FreeCAD shows the result and gives me rotation, measuring, TechDraw drawings, STEP export and CAM for free. The add-on is written in Rust and compiled into a module FreeCAD loads, with the two-line `InitGui.py` FreeCAD requires of every add-on. That replaces the old 1C (my own meshes and hidden-line drawings) and the old 1G (my own desktop app), and the new 1G teaches the engine more furniture.

## Two changes to the order

- **MCP first.** Plans 1B2 and 1D come next, so Joinwright is usable with any MCP client early: design, validation, cut list and hardware list. Drawings, assembly order and booklets then arrive through the same MCP tools, and the desktop app comes last.
- **All my code is Rust.** Joinwright links no C++ of its own. Solid geometry, drawings and STEP export come from FreeCAD, which already carries the OpenCascade kernel, so I don't bundle that kernel myself.

## Notes for later plans

- Later: the catalog needs a few more fitting details. The cam housing depth should follow board thickness (roughly half the thickness plus 4.5 mm for 15 mm cams; check the maker's table). The back screw clearance hole should be about 0.5 mm larger than the thread. Confirmat screws need a head countersink. Screws need a minimum bite into the frame, not just any length over the back's thickness.
- Later: for blind holes, `compile` reports `LeavesPart` before `TooDeep`, which hides the hole kind and numbers. Report depth first for blind holes, or add the kind to `LeavesPart`. Also pin the board-fit checks with tests at 16, 19 and 20 mm and for the depth-behind reasons.
- Later: with a custom catalog the template can still accept a carcass that `compile` rejects (for example a very long back screw in a shallow frame). It fails safe with `TooDeep`, but the template should check it too. `Part::features` serializes, so add `skip_serializing` or reword its comment once manual parts are stored.
- Later: when parts don't meet and a screw is also too short, `compile` reports the short screw. It should report the parts that don't meet first.
- Later: the validators check holes that collide, holes that run into a groove and holes meeting from opposite faces, but not `min_hole_edge_distance`; the 32 mm setbacks keep today's connector holes clear, so this waits for free-form parts. Two blind holes side by side with a thin wall between them are not flagged either. Shelf pins are drilled only at the row each shelf rests on; full columns of adjustment holes are a later option.
- Later: a cam needs a little turning room beyond its housing depth, and screwdriver access is not modelled. The template keeps panels at least the housing depth away from a face holding cams.
- Plan 1E: labels follow part order, so switching the back style or adding a fixed shelf renames later parts. Decide how labels stay attached to the same board across edits before messages such as "shelf D moved up 64 mm" depend on them.
- Later: decide the rear and top clearance for adjustable shelves (today a shelf touches an applied back), whether the pin grid should line up with the construction holes for line boring, and whether `shelf_pin` should be checked when there are no adjustable shelves.
- Later: project and template JSON errors only give a line and column, though MCP argument errors name the field. Consider `serde_path_to_error` so an AI client sees paths such as `pieces[0].height`, and consider collecting every failing piece instead of stopping at the first.
- Later: decide the migration policy before schema 2 exists. An old file should go through an explicit migration that returns the migrated project and a report of what changed, never serde defaults. Catalog updates need the same: resolve against both catalogs, show the difference, and only then rewrite `catalog_version`. Consider storing a catalog content hash so a locally edited catalog under the same version is noticed.
- Plan 1F: the cut list has one row per part (quantity 1) so labels survive. Group identical parts later on every field except label, piece and quantity, keeping the label list. Add one column per banded edge for optimizer import, finished size, trim and saw kerf. The file writer should add a UTF-8 byte order mark for Excel, and consider a decimal-comma locale option.
- Plan 1F: L1 and W1 are the low-coordinate edges today. Label sheets need a defined face-up view, because mirrored parts (left and right sides) can otherwise swap L1 and L2. Cut list errors should also name the piece, since labels restart at A in each piece.
- Later: parts, connections and pieces do not reject unknown keys yet, and `edge_banding` defaults to empty, so a misspelled key loses banding. Add `deny_unknown_fields` once manual parts are stored. Also prefer rejecting boxes with swapped corners on load over normalizing them.
- Plan 1E: the engine's change list matches parts by label, so a relabel shows up as removals and additions. Validation issues name pieces by name, which the engine keeps unique; add the piece id to issues.
- Plan 1E: part and connection ids are positional, like labels, so overrides cannot key on them yet. Settle id and label stability together.
- Later: the adjustable shelf error should report the snapped row and the highest valid row, so "1960 must sit between 18 and 1964" stops looking contradictory.
- Later: the MCP server only uses the built-in catalog. Loading a custom catalog needs its own size limits, because catalog rules such as the 32 mm pitch set how many holes a joint gets.
- Later: some function-calling validators (strict OpenAI, Gemini) dislike `$ref` siblings and `oneOf` in tool schemas. If a client refuses the schemas, inline or simplify them in the MCP layer.
- Plan 1F: the cut list CSV only names the piece, so two pieces with the same name give identical rows; add a piece id column. Restrict catalog ids to `[a-z0-9._-]` so banding cells stay unambiguous. Decide the label alphabet (I and O read like 1 and 0) before label sheets exist, because changing it later renames parts. Consider banding for exposed rear and end edges.
- Later: template behavior is not versioned, so a template change would regenerate old jobs differently under the same schema and catalog. Add a template version or golden cut lists to the migration policy. `Length` panics on overflow only because this workspace enables release overflow checks; switch to checked arithmetic before publishing crates.
- Plan 1B1: joints carry no location. Joinery derives the host face, guest edge and connector positions from the two parts' boxes instead, and stores the result as features on the parts. If stored locations are ever needed, add them as `#[serde(default)]` fields so older JSON still loads.

- Later (FreeCAD): hand edits in FreeCAD should flow back into the design through the engine, so they get the same checks as AI edits.
- Later (FreeCAD): only changed pieces are redrawn, but a piece that only moved (because one before it got wider) is redrawn too. Draw each piece in its own frame and move it with FreeCAD's Placement, so a move costs nothing.
- Later (FreeCAD): publishing to the Addon Manager needs a prebuilt module for Windows, Linux and macOS from CI. The Addon Manager doesn't pick binaries per platform, so the add-on has to ship all of them or fetch the right one on first start.
- Later (FreeCAD): a TechDraw sheet per board, with its holes dimensioned, for the workshop.
- Later (FreeCAD MCP): Sketcher and PartDesign tools, so an agent can make constrained sketches and feature-based bodies, not only Part shapes.
- Later (FreeCAD MCP): TechDraw tools, so an agent can make drawing sheets with views and dimensions.
- Later (FreeCAD MCP): hand edits to the furniture boards should flow back into the design through the engine. Today a furniture change redraws the boards and replaces them.
- Later (FreeCAD MCP): decide whether a removed piece's id may be given to a new piece. An agent still holding the old id could otherwise change the wrong piece.
- Later (FreeCAD MCP): Mac and Linux builds of the add-on and the bridge, and a listing in FreeCAD's Addon Manager.
- Later (FreeCAD MCP): an auth token for the HTTP server. It listens on loopback only and checks Host and Origin, but any program on the computer can connect.

## One change from the design

The command layer needs the joinery compiler and the validators, and those crates depend on `joinwright-core`. So the command layer lives in its own crate, `joinwright-engine`, instead of inside core. The design doc's crate table is updated to match.
