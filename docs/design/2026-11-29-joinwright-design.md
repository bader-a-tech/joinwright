# Joinwright design: architecture and phase 1

- Date: 2026-11-29
- Author: Bader Aldoseri
- Status: Approved design. Phase 1 not started.

## Why I'm building this

I started Joinwright to support a friend's made-to-order furniture business. Every job is a new piece: a wardrobe that has to fit a wall, a bookcase at a custom height, a run of kitchen cabinets. Each one needs exact parts, a cut list, and assembly instructions that a client, a workshop team or an installer can follow without mistakes.

I want to describe a piece to an AI assistant in plain language and get back a design I can trust: exact to the millimeter, physically buildable, and documented with IKEA-style step-by-step instructions. I'm publishing it as open source so other makers can use it too.

## The core idea: the AI never does geometry

Language models are poor at exact geometry. Ask one for coordinates or a CAD script and you get panels off by one board thickness, parts that overlap and joints that don't line up. So in Joinwright the AI only states intent, for example "a 1200 wide bookcase in 18 mm white melamine with a grooved back", and a deterministic Rust engine computes every dimension, every hole and every assembly step.

Every change is checked by validators. A change that breaks a rule is rejected with a structured explanation, so the AI can correct itself. Accuracy lives in the engine, not in the model: a weaker model gets more rejections, never a wrong panel.

## Requirements

- **Furniture:** woodworking. Panel casework (cabinets, wardrobes, kitchens, flat-pack) and solid wood (tables, chairs). Casework comes first.
- **Methodology:** IKEA-style. Lettered parts, knock-down hardware as a first-class part of the design, the 32 mm system, and picture-led numbered steps. I follow the same principles with my own visual style; I don't copy IKEA artwork.
- **Main output:** accurate assembly guidance. One assembly plan per piece, rendered in three styles: a client booklet, a workshop sheet and an installer sheet.
- **Interface:** AI chat plus a desktop CAD app where the design builds live and can be adjusted by hand.
- **AI:** any MCP client (Claude, ChatGPT, Cursor, VS Code, Gemini CLI and others). I tune and test against frontier cloud models.
- **Languages:** multi-language output and interface. English and Russian at launch, more later, any script.
- **Code:** Rust. C++ dependencies such as the OpenCascade kernel are acceptable.
- **CNC:** optional, a later add-on.
- **License:** open source, dual MIT OR Apache-2.0.

## Non-goals for now

- Free-form sculpting. Hand edits go through parameters and commands, so they are validated like AI edits.
- Upholstery, metalwork, and room or interior layout.
- Tuning for small local models. Any MCP client works, but I optimize for frontier models.
- Pricing and quoting.

## Architecture

```
  AI chat client                      Desktop app
  (any MCP client)                    (3D view and panels)
          \                                /
           \_______ MCP on localhost _____/
                          |
                    Command layer
          (one path for AI and hand edits, undo)
                          |
     Furniture engine  <------>  Geometry backend
     (model, joinery,            (cadrum wrapping OCCT)
      checks, planner)
                          |
                       Outputs
   (cut list, hardware list, labels, booklets, STEP, glTF, later DXF)
```

Joinwright is one Rust workspace that builds one desktop app. The app runs the MCP server itself, so the AI and the person at the desk always edit the same live model. For clients that only start local servers over stdio, `joinwright mcp --stdio` forwards requests to the running app, or runs headless when no app is open. Headless mode is also how tests and CI drive Joinwright.

### Crates

| Crate | Job |
|---|---|
| `joinwright-core` | Furniture model, units, project file format, the `GeometryBackend` trait |
| `joinwright-joinery` | Turns each connection into exact machining features on both parts |
| `joinwright-check` | Validators, structured errors and warnings |
| `joinwright-engine` | The command layer: applies commands, regenerates joinery, runs validators, undo and redo |
| `joinwright-geom` | The cadrum/OCCT implementation of `GeometryBackend` |
| `joinwright-assembly` | The assembly planner |
| `joinwright-output` | Cut list, sheet layouts, hardware list, label sheet, instruction booklets |
| `joinwright-i18n` | Translation loading, locale formatting, embedded fonts |
| `joinwright-mcp` | MCP tools, resources and prompts |
| `joinwright-app` | The desktop app and the `joinwright` binary |

Each crate has one job, a small public interface, and tests that run without the app. Only `joinwright-geom` depends on cadrum. Everything else talks to geometry through the `GeometryBackend` trait, so the kernel can be replaced without touching the rest.

### Command layer

Every change is a command, whether it comes from the AI or from a click in the app: `AddPieceFromTemplate`, `UpdateParams`, `AddPart`, `Connect`, `ModifyPart`, `Remove`. The command layer applies the command to a copy of the project, regenerates joinery, and runs every validator. Then it either commits the result as a new revision (with undo and redo) or rejects it and leaves the project untouched.

Commands run one at a time through a single queue, so the AI and the user can never write at the same moment.

## Furniture model

- **Project, pieces, parts.** A piece is one item of furniture with its own frame: X left to right, Y front to back, Z up.
- **Part.** A stable letter label (A, B, C), a role (side, top, bottom, shelf, back, rail, leg), a material, a size, a position and orientation, edge banding per edge, and machining features (holes, grooves, rebates). In phase 1 every part is aligned to the piece axes. Angled and curved parts arrive with solid wood.
- **Material.** A name key, thickness, sheet size, grain direction (or none) and the stiffness values used for sag checks.
- **Connection.** Two parts, a joint type (cam and dowel, confirmat, dowel, back panel in groove, screw, shelf pin), the faces that meet, hardware positions and the insertion direction.
- **Hardware catalog.** Data files, not code. Each fitting describes its bore diameters, depths, setbacks, spacing rules and compatible board thicknesses. Generic fittings come first. Brand entries such as Häfele or Blum can be added as data.
- **Templates.** Parametric generators that produce parts and connections. Phase 1 has one: a carcass template with options for top and bottom construction (between the sides or over them), the back panel (grooved or applied), fixed shelves and adjustable shelves.
- **Labels.** Letters are assigned deterministically by role and size and stay stable across edits. The AI, the app, the label sheet and the booklet always use the same name for a part.

### Accuracy rules

1. The AI states intent and the engine derives every dimension. The AI never types a shelf width; the engine computes it from the internal width minus clearance.
2. All lengths are integers in micrometers (`i64`). There is no floating point in dimensions, cut sizes or hole positions.
3. Finished size and cut size are separate. Edge banding thickness is deducted automatically.
4. The joinery compiler places holes on the 32 mm grid, keeps minimum edge distances, keeps bore depths below board thickness by a safety margin, and gives matching holes on mating parts identical integer coordinates.
5. Validators check for collisions, unconnected parts, parts larger than their sheet, drilling into the same spot from both faces, hardware on an incompatible board thickness, grain direction on visible parts, and shelf sag (a warning, not an error).
6. The project file stores only decisions: template parameters, manual parts, connections, overrides and the pinned catalog version. Holes and cut sizes are regenerated on load, so reopening an old job never changes it silently.

A rejected change comes back like this, and the project stays untouched:

```json
{ "code": "PANEL_EXCEEDS_SHEET", "parts": ["C"], "cut_size_mm": [2850, 580],
  "limit_mm": [2800, 2070], "hint": "Split side C or choose a 3050 sheet material" }
```

## MCP interface

### Connection

- The app serves MCP over Streamable HTTP on 127.0.0.1 only. It checks the Origin and Host headers and requires a per-install token, so other programs and websites can't reach it. The app shows a ready-to-paste client configuration that includes the token.
- `joinwright mcp --stdio` covers clients that only launch local servers.

### Tools

| Group | Tools |
|---|---|
| Project | `new_project`, `open_project`, `save_project` |
| Design | `add_piece_from_template`, `update_params`, `add_part`, `connect`, `modify_part`, `remove`, `undo`, `redo` |
| Inspect | `describe` (exact sizes, holes, connections), `measure` (distances and clearances), `validate`, `render_view` (front, side, top, isometric or exploded; shaded or line art; optional highlights) |
| Outputs | `get_cut_list`, `get_hardware_list`, `plan_assembly`, `export` (instruction PDF, label sheet, STEP, glTF, CSV, later DXF) |

### Resources and prompts

- Resources: the material, hardware, template and joint catalogs, the current project as JSON, and a design rules guide. The guide means any client gets the woodworking knowledge, even one without skills support.
- Prompt: `design_from_brief` walks the AI through the full flow: confirm dimensions, choose a template, validate, render and check, then produce the cut list and instructions.

### Result conventions

- Every change returns a short diff, the new revision number and the validation summary, so the AI sees consequences without a second call.
- Parts are referenced by their letter labels.
- Tools that delete or overwrite carry the MCP destructive hint, so clients can ask before running them.
- If the project was edited in the app since the AI's last call, the next result starts with those edits, for example "Edited in the app since your last call: shelf D moved up 64 mm". The AI never works from a stale picture, even in clients without update notifications.
- Error codes are stable and each one is documented next to the code that raises it.

## Assembly planner

1. **Disassembly search.** The planner repeatedly looks for a part, or a group of parts, that can slide out of the finished piece along one of its allowed directions without hitting anything. Joint types supply the directions: a dowel along its axis, a back panel along its groove. Reversing the removal order gives an assembly order that is physically possible by construction. This follows the blocking graph work of Wilson and Latombe, simplified because furniture joints already tell us their insertion direction.
2. **Scoring.** Many orders are valid, so they are scored for clarity, using principles from Agrawala et al. (2003):
   - a "fit the hardware" step first (dowels and cam bolts into the boards)
   - identical actions grouped into one step ("x4")
   - a steady viewpoint from step to step
   - sub-assemblies such as drawer boxes and plinths built first
   - as few flips of the piece as possible, each flip as its own explicit step
   - insert first, lock second: cams are tightened only after every dowel in that joint is seated
   - large or heavy panels marked as two-person steps
   - tall pieces always end with the wall-fixing anti-tip step
3. **Plan checks.** Every connection is made in exactly one step, every insertion is collision-free, and the final state equals the design.

Each step records the parts and hardware added (with counts), the action (insert, slide, screw, lock, turn over), direction arrows, the orientation of the piece, the camera view, the tools needed and a two-person flag.

If no valid order exists, the planner explains why instead of failing, for example "Top B cannot go in: back panel E blocks it from above". That is a design error the AI can fix.

## Instruction outputs

- **Client booklet (phase 1).** Mostly wordless:
  - a parts page, with every part drawn and lettered
  - a hardware page, with fittings drawn at actual size and counted
  - a tools page
  - one panel per step, drawn as line art with the new parts highlighted, insertion arrows, "x4" callouts and zoom circles for details
  - two-person and wall-fixing warnings
  Short text is optional and translated.
- **Part label sheet (phase 1).** One sticker per part with its letter, piece name, size and edge banding marks. The parts on the workshop floor then match the letters in the booklet, which is where most real assembly mistakes start.
- **Workshop sheet (phase 2).** Dimensions, machining reference and glue-up order.
- **Installer sheet (phase 2).** On-site sequence, wall fixing, leveling and scribe allowances.

**Rendering pipeline:** OCCT hidden-line drawings through cadrum produce SVG line art. A step composer adds arrows, highlights and callouts. Typst, embedded as a Rust library, lays out the pages and writes the PDF. The pipeline is deterministic, so the same design always produces the same booklet.

## Multi-language support

- Every user-facing string comes from Project Fluent translation files, loaded with `fluent-rs`. That covers booklet text, warnings, labels, catalog names and the app interface. Fluent handles plural forms properly, including Russian ("1 шуруп, 2 шурупа, 5 шурупов").
- English and Russian at launch. A new language is a new translation file, with no code changes.
- The language of each booklet is chosen per job, independent of the app's interface language.
- Fonts covering Latin, Cyrillic and Arabic are embedded. Typst handles right-to-left text, but mirrored layouts need their own tests, so no right-to-left language ships until those tests exist.
- Numbers and decimal separators follow the chosen locale ("18,5 мм" in Russian).
- MCP tool descriptions stay in English, because models choose tools most reliably that way. People can still chat with the AI in any language.

## Error handling

- Errors block a change. Warnings are attached to the result but don't block it. No booklet or export is produced while the design has an error.
- OCCT failures are caught at the `joinwright-geom` boundary and turned into normal errors, so a kernel failure never crashes the app. For phase 1 casework, collisions are checked with our own exact box arithmetic, so a kernel failure only affects exports and drawings.
- Saves are atomic: the file is written in full and then renamed over the old one. The app autosaves, and the file format carries a schema version with migrations.
- Tool inputs are validated against their JSON schemas. An unknown part label returns the list of valid labels.

## Testing

- **Unit tests** in every crate, written test first.
- **Reference pieces:** a bookcase, a base cabinet and a wardrobe carcass. Their cut lists, hardware lists, assembly plans and booklet page SVGs are snapshot tested with `insta`.
- **Property tests** with `proptest`: random template parameters must always produce no collisions, every hole inside its part and aligned with its mate, hardware on every connection, and a complete, collision-free plan.
- **End-to-end MCP test:** an rmcp client drives headless `joinwright mcp --stdio` through a full brief.
- **AI evaluation:** a set of written briefs run against a frontier model, scored on validity, how closely the requested dimensions were met, and the number of rejected calls. It runs before releases, not on every push, because it costs money.
- **Language checks:** CI fails if any translation key is missing in any language, and booklets are rendered in every language to catch text overflow.
- **CI:** GitHub Actions on Windows and Linux, with `cargo fmt`, `clippy`, and a check that fails if docs contain em or en dashes. macOS joins CI once the OCCT build is cached there.
- **Workshop test:** a real piece built in the workshop using only the booklet and the label sheet. Anything confusing becomes a bug.

## Reuse map

| Need | Reuse | Notes |
|---|---|---|
| MCP server | [rmcp](https://docs.rs/crate/rmcp) | Official Rust MCP SDK, version 3.x, tool macros, JSON Schema, stdio and Streamable HTTP |
| Geometry kernel | [cadrum](https://docs.rs/crate/cadrum) | MIT wrapper around headless OCCT 8, statically linked by cargo. Booleans, STEP and BRep, glTF, STL, PNG, SVG with hidden lines |
| Desktop app | egui and wgpu | [3bcad](https://www.producthunt.com/products/3bcad) uses the same stack under Apache-2.0. [macstep](https://github.com/den200/macstep) is GPL-3.0, so ideas only |
| Cut list and sheet layout | [bin-packing](https://docs.rs/crate/bin-packing) | Guillotine-only layouts, panel saw cut sequences, CNC paths. `cut-optimizer-2d` as fallback |
| Assembly order | [Wilson and Latombe blocking graphs](https://arxiv.org/abs/1907.03835) | Algorithm, implemented in house with `petgraph` |
| Instruction design | [Agrawala et al. 2003](https://graphics.stanford.edu/papers/assembly_instructions) | Principles for step-by-step diagrams |
| Planner benchmark | [IKEA-Manual](https://arxiv.org/abs/2302.01881) | 102 real IKEA products with manuals, for later benchmarking |
| Line drawings | cadrum SVG export | `axiolid_hidden_lines` as an alternative |
| PDF booklets | Typst as a library | `typst-as-lib` or `typst-bake` |
| Translations | Project Fluent | `fluent-rs` |
| CNC files (phase 5) | [dxf](https://docs.rs/crate/dxf) or acadrust | One DXF per part with drilling layers |
| Woodworking reference | [dprojects/Woodworking](https://github.com/dprojects/Woodworking), [OpenCutList](https://github.com/lairdubois/lairdubois-opencutlist-sketchup-extension) | Cut list formats and feature ideas, not code |

## Phases

1. **Phase 1: an end-to-end slice for casework.** The main target of this document.
2. **Phase 2: full assembly guidance.** Workshop and installer styles, and a smarter planner.
3. **Phase 3: doors, drawers, kitchens and wardrobes.** Hinges, runners, multi-unit layouts, wall fixing.
4. **Phase 4: solid-wood joinery.** Tables first, then chairs, adding angles and wood movement.
5. **Phase 5: CNC add-on.** DXF per part with drilling layers, later toolpaths.

Each phase gets its own design and implementation plan.

### Phase 1 scope

In scope:

- The carcass template (sides, top, bottom, back panel, fixed and adjustable shelves).
- Cam and dowel, confirmat, back panel in groove and shelf pin joints.
- Edge banding with automatic deduction.
- All phase 1 validators.
- The desktop app: 3D view, part tree, parameter panel, validation panel, undo and redo, open and save, export, language switch.
- The MCP server with the tools, resources and prompt above.
- Outputs: cut list (CSV and sheet layouts), hardware list, label sheet, the client booklet in English and Russian, STEP and glTF export.

Out of scope: doors, drawers, multi-unit layouts, solid wood, the workshop and installer sheets, DXF and CNC.

### Phase 1 is done when

- From a chat brief, an AI client produces a validated bookcase or wardrobe carcass with shelves, a back panel, and cam and dowel plus confirmat joints.
- The piece builds up live in the app.
- It comes with a cut list (CSV and sheet layouts), a hardware list, a label sheet and a client booklet in English and Russian.
- All tests pass on Windows and Linux in CI.
- The repository is public on my GitHub.

## Risks and how I handle them

- **cadrum is a young crate.** It sits behind the `GeometryBackend` trait, I pin its version, and the first task in phase 1 is a spike that exercises booleans, STEP export and hidden-line SVG on a real carcass.
- **OCCT build time and static linking on Windows.** CI caches the OCCT build, and I document local setup in the README.
- **Planner search can grow large.** Furniture pieces have few parts and joints limit the directions, so a greedy search with backtracking and a time limit is enough for phase 1. The property tests watch for slow cases.
- **Booklet line art quality.** It is covered by the early spike and by snapshot tests of real booklet pages.
- **AI tool use quality.** It is covered by the AI evaluation set and by clear tool descriptions and errors.
- **LGPL obligations of OCCT.** Joinwright's full source is public, so anyone can rebuild it against a modified OCCT. The README carries the third-party notice.

## Defaults until confirmed with the workshop

These go into the catalog as data and are easy to change:

- Sheet materials: 18 mm melamine-faced chipboard on 2800 x 2070 sheets, 18 mm birch plywood on 2440 x 1220 sheets, 3 mm HDF for back panels.
- Hardware: a generic 15 mm cam with 8 mm dowels, 7 x 50 confirmat screws, 5 mm shelf pins.
- Edge banding: 0.4 mm and 2 mm PVC.
- Units in all outputs: millimeters.
- Launch languages: English and Russian, no right-to-left language yet.
