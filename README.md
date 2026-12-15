# Joinwright

Joinwright is a free, open-source, AI-driven furniture CAD written in Rust, for anyone who designs and builds furniture to measure. You describe a piece of furniture to an AI assistant, and Joinwright turns that description into an exact, validated design with a cut list, a hardware list, part labels and IKEA-style step-by-step assembly instructions.

## Status

Phase 1 is under way. Its first building block, plan 1A, is done:

- Exact lengths in whole micrometers, with no floating point.
- A validated catalog of sheet materials, edge banding, fittings and joinery rules.
- The furniture model: parts, connections, pieces and letter labels.
- A parametric carcass template: sides, top and bottom, an open, grooved or applied back, fixed shelves, and adjustable shelves on a 32 mm pin grid.
- A project file that stores only decisions and regenerates every part on load.
- A cut list with edge banding deduction and CSV export.

Plan 1B1 is done too: every connection compiles into exact holes and grooves on the 32 mm grid (cam and dowel, confirmat, back screws, back grooves, shelf pins), the template rejects boards and screws that don't suit their fittings, and a hardware list is counted from the drilled holes.

Plan 1B2 adds the validators and the command engine. Every design is checked for parts that overlap, holes that run into each other or into a groove, panels larger than their sheet and parts that aren't joined, and each problem has a stable code. Every change goes through one engine that rebuilds, compiles and checks the whole project, keeps it with undo and redo, or rejects it with every problem listed and the design left untouched. The carcass template also refuses shelves set so close that their panels or fittings clash.

Plan 1D adds the MCP server, so any AI client can now design with Joinwright: read the catalog, add and change carcasses, see every refused change explained with a code, undo and redo, and get the cut list, the hardware list and the project file. See [Use it with an AI](#use-it-with-an-ai) below.

Plan 1C puts Joinwright in FreeCAD. An add-on, written in Rust, shows the design live: every board, hole and groove appears in a FreeCAD document as the AI works, labeled the way the cut list labels it, and each redraw is one undo step. See [Use it in FreeCAD](#use-it-in-freecad) below.

Next come more kinds of furniture (doors, drawers, plinths, tables, wardrobes and kitchens), the assembly planner and the instruction booklets. The approved design is in [docs/design/2026-11-29-joinwright-design.md](docs/design/2026-11-29-joinwright-design.md), and the build order is in the [phase 1 roadmap](docs/plans/2026-11-29-phase-1-roadmap.md).

## Building

```
cargo test --workspace
```

On Windows this needs the MSVC Rust toolchain and the Visual Studio C++ Build Tools.

## Use it in FreeCAD

Joinwright runs inside [FreeCAD](https://www.freecad.org) 1.1 or later. Build and install the add-on into your FreeCAD folder:

```
cargo xtask freecad-install --freecad "D:/FreeCAD"
```

That builds the add-on module and the MCP server and copies both into `Mod/Joinwright` in that folder. Start FreeCAD and the Report view says which design file it is showing: `Documents/Joinwright/design.json` in your home folder, or the file named by the `JOINWRIGHT_DESIGN` environment variable.

Then connect your AI app to the server that came with the add-on, saving to that same file:

```json
{
  "mcpServers": {
    "joinwright": {
      "command": "D:/FreeCAD/Mod/Joinwright/joinwright-mcp.exe",
      "args": ["--project", "C:/Users/you/Documents/Joinwright/design.json"]
    }
  }
}
```

Ask for a piece of furniture and watch the "Joinwright" document in FreeCAD. Each piece is a group and each board is named the way the cut list names it, such as "A side". The boards are drawn from the design, so change them by asking the AI; editing them by hand in FreeCAD comes later. From there FreeCAD's own tools take over: measure, section, make TechDraw sheets or export STEP.

`cargo xtask freecad-check --freecad "D:/FreeCAD"` installs the add-on and runs its self test inside headless FreeCAD.

All of the add-on is Rust except `InitGui.py`, the two lines FreeCAD needs to load any add-on.

## Use it with an AI

Build the server once:

```
cargo build --release -p joinwright-mcp
```

That gives `target/release/joinwright-mcp` (`joinwright-mcp.exe` on Windows). It speaks MCP over stdio by default, which is what desktop AI apps expect. With `--project PATH` it loads that project file if it exists and saves it after every kept change, so nothing is lost when the app closes.

For apps that read an `mcpServers` config (Claude Desktop, Cursor and others):

```json
{
  "mcpServers": {
    "joinwright": {
      "command": "C:/path/to/joinwright/target/release/joinwright-mcp.exe",
      "args": ["--project", "C:/path/to/my-kitchen.json"]
    }
  }
}
```

For Claude Code:

```
claude mcp add joinwright -- C:/path/to/joinwright-mcp.exe --project C:/path/to/my-kitchen.json
```

For clients that connect over HTTP, run `joinwright-mcp --http` and point them at `http://127.0.0.1:8765/mcp`. It only listens on this computer, because it has no login yet; `--http 127.0.0.1:9000` picks another port.

| Tool | What it does |
|---|---|
| `get_catalog` | Materials, edge bands, fittings and rules, with the ids the other tools take |
| `add_carcass`, `update_carcass` | Add a carcass, or change one by its piece id |
| `rename_piece`, `remove_piece` | Rename or remove a piece |
| `undo`, `redo` | Step through the history |
| `get_design` | Every piece and part with its label, size and position |
| `get_cut_list`, `get_hardware_list` | What to cut and what fittings to buy, as rows and CSV |
| `export_project`, `import_project` | Get or replace the whole project file |

Every change is rebuilt and checked before it's kept. A refused change comes back with a code, a message and the list of problems, and the design stays as it was, so the AI can correct itself. Lengths are millimeters, as numbers or strings, exact to a micrometer.

Something to try: "Design an 800 mm wide, 2 m tall, 300 mm deep bookcase in white melamine with a grooved back, a fixed shelf at 1 m and two adjustable shelves, then give me the cut list and the hardware list."

## How it will work

- **The AI never does geometry.** It states intent, such as "a 1200 wide bookcase in 18 mm white melamine with a grooved back". A deterministic Rust engine computes every dimension, every hole and every assembly step.
- **Every change is validated.** Collisions, edge distances, sheet sizes, hardware fit and shelf sag will be checked on every edit. A change that breaks a rule is rejected with a clear explanation, so the AI can correct itself.
- **Any MCP client works.** Claude, ChatGPT, Cursor, VS Code, Gemini CLI and others will drive Joinwright through its MCP server.
- **FreeCAD shows the design live.** You watch the piece build up in FreeCAD as the AI works. Later you will also adjust it by hand there, and hand edits will go through the same checks as AI edits.
- **Exact geometry, all in Rust.** Lengths are stored as integer micrometers. Phase 1 parts are boards with holes and grooves, so meshes and line drawings are computed in Rust; a full geometry kernel only comes in later for curved solid wood.

## Planned outputs

- Cut list and sheet layouts
- Hardware list
- Part label sheet
- Assembly booklets in three styles: client, workshop and installer
- STEP and glTF export
- DXF for CNC (a later add-on)

## Languages

English and Russian at launch. Adding a language means adding a translation file.

## License

Joinwright is dual licensed under either of

- Apache License, Version 2.0 ([LICENSE-APACHE](LICENSE-APACHE))
- MIT license ([LICENSE-MIT](LICENSE-MIT))

at your option.

Unless you explicitly state otherwise, any contribution intentionally submitted for inclusion in the work by you, as defined in the Apache-2.0 license, shall be dual licensed as above, without any additional terms or conditions.

### Third-party notice

If a later phase adds the OpenCascade Technology (OCCT) kernel for curved solid wood, Joinwright will link it, under the LGPL 2.1, through the `cadrum` crate. Joinwright's full source is public, so anyone could rebuild it against a modified OCCT.
