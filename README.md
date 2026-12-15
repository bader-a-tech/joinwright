# Joinwright

Joinwright is an MCP server for [FreeCAD](https://www.freecad.org). It lets any AI agent work in the FreeCAD document you have open: make and change shapes, measure them, export them and look at the 3D view. On top of that it has furniture tools. An agent can ask for a carcass with shelves, a plinth and doors and get real FreeCAD parts, with every hole, groove and fitting placed by Joinwright's engine, plus the cut list and the hardware list.

It is free, open source and written in Rust. FreeCAD stays the CAD program; Joinwright is how an agent uses it, and how it gets furniture right.

## Status

Phase 1 is under way. Done so far:

- **1A, 1B1 and 1B2: the furniture engine.**
  - Exact lengths in whole micrometers, and a validated catalog.
  - A parametric carcass template, with joinery compiled into exact holes and grooves on the 32 mm grid.
  - Checks for overlapping parts, colliding holes, oversized panels and loose parts.
  - A cut list and a hardware list.
- **1D and 1C:** the first MCP server and the first FreeCAD add-on.
- **1H: Joinwright as FreeCAD's MCP server.** The server runs inside FreeCAD, the agent works in the open document, and the furniture design is saved in that document.
- **1G, in progress: more furniture.** 1G1 is done: carcasses stand on a plinth or legs and carry doors on cup hinges, drawers on runners with their own boxes, and handles, all placed by rule. Shelves that would sag and fronts too wide to work well come back as warnings. Next come 1G2, rooms and placing furniture in them, and then 1G3.

The build order is in the [phase 1 roadmap](docs/plans/2026-11-29-phase-1-roadmap.md). The design of the FreeCAD server is in [docs/design/2026-12-15-freecad-mcp.md](docs/design/2026-12-15-freecad-mcp.md).

## Install

Joinwright is a FreeCAD add-on for Windows. I test it with FreeCAD 26.3.

**From a release zip** (not published yet; for now build from source): unzip it into the `Mod` folder of your FreeCAD, so you get `Mod/Joinwright` with `InitGui.py`, `joinwright_freecad.pyd` and `joinwright-mcp.exe` in it. Then start FreeCAD.

**From source:** build it and install it into your FreeCAD folder:

```
cargo xtask freecad-install --freecad "D:/FreeCAD"
```

That builds the add-on module and the bridge and copies them into `Mod/Joinwright`. On Windows this needs the MSVC Rust toolchain and the Visual Studio C++ Build Tools.

When FreeCAD starts, its Report view says where agents can connect:

```
Joinwright: agents can connect at http://127.0.0.1:47652/mcp
```

## Connect an agent

**Over HTTP**, point the client at that address. This works for Claude Code, Cursor, VS Code and other clients that speak Streamable HTTP. For Claude Code:

```
claude mcp add --transport http joinwright http://127.0.0.1:47652/mcp
```

**Over stdio**, use the bridge that came with the add-on. This is for Claude Desktop and other clients that start a program. The bridge speaks stdio to the client and passes every call on to FreeCAD:

```json
{
  "mcpServers": {
    "joinwright": {
      "command": "D:/FreeCAD/Mod/Joinwright/joinwright-mcp.exe"
    }
  }
}
```

- **FreeCAD not running:** the bridge still lists the tools. A tool call fails with a message telling the agent to ask you to start FreeCAD. Once you do, the next call works.
- **FreeCAD restarted:** the bridge reconnects by itself.
- **Port changed:** add `"args": ["--url", "http://127.0.0.1:PORT/mcp"]`.

### Settings

Set these in the environment FreeCAD starts in:

| Variable | What it does |
|---|---|
| `JOINWRIGHT_PORT` | The port the server listens on. The default is 47652. |
| `JOINWRIGHT_ALLOW_PYTHON=1` | Turns on `run_python`, which runs any Python inside FreeCAD. |

`run_python` is off by default because it can do anything you can. It can read and delete your files, reach the network, and change any document without the checks the other tools make. Turn it on only for an agent you trust.

### Without the window

On a server or in tests, run the same server in headless FreeCAD:

```
FreeCADCmd -c "import joinwright_freecad; joinwright_freecad.serve()"
```

It prints where agents connect and serves until you stop it with Ctrl+C. Everything works except `view_image`, which needs a 3D view.

## Tools

Every tool that works on a document takes the document's `name`, as `list_documents` or `new_document` returns it. Lengths are in millimeters and angles in degrees.

**Documents**

| Tool | What it does |
|---|---|
| `list_documents` | The open documents, each with its name, label, file, unsaved changes and number of objects |
| `new_document`, `open_document` | Make a document, or open an `.FCStd` file |
| `save_document` | Save to where the document came from, or to a new path |
| `close_document` | Close a document. If it has unsaved changes, closing is refused unless the agent asks to discard them |

**Looking at a model**

| Tool | What it does |
|---|---|
| `list_objects` | Every object: name, label, type, group, visibility and bounding box |
| `get_object` | One object's properties, placement, bounding box, volume and area |
| `measure` | One object's size, or the distance between two objects |
| `view_image` | A picture of the 3D view from a named direction, which the agent can see. Only with FreeCAD's window |

**Making and changing shapes**

| Tool | What it does |
|---|---|
| `create_shape` | A parametric box, cylinder, sphere, cone or torus, with a label and placement |
| `extrude_profile` | A closed outline of points on a plane, extruded to a height |
| `boolean` | Cut, fuse or common of objects, kept parametric |
| `fillet`, `chamfer` | Round or bevel the edges of a shape, all of them or chosen by edge number |
| `set_placement` | Move and turn an object |
| `set_property` | Change a simple property: a number, length, angle, text, true or false, vector, color or placement |
| `delete_objects` | Remove objects. When a boolean or fillet goes, the objects it was made from are shown again |
| `export` | STEP, IGES, STL, OBJ or BREP of a document or some of its objects |
| `undo`, `redo`, `recompute` | FreeCAD's own undo and redo, and a recompute |
| `run_python` | Run Python inside FreeCAD. Off unless you turn it on |

**Furniture**

| Tool | What it does |
|---|---|
| `get_catalog` | Materials, edge bands, fittings and rules, with the ids the other furniture tools take |
| `add_carcass`, `update_carcass` | Add a carcass, or change one by its piece id: size, material, back, shelves, plinth or legs, doors, drawers and handles. A shelf that would sag or a front too wide comes back as a warning, and the change is kept |
| `rename_piece`, `remove_piece` | Rename or remove a piece |
| `get_design` | Every piece and part with its label, size and position |
| `get_cut_list`, `get_hardware_list` | What to cut and what fittings to buy, as rows and CSV |
| `export_project`, `import_project` | Get or replace the whole furniture design as JSON |

The furniture design lives in the document itself:

- A group labelled "Joinwright" holds the design. Each piece is a group named after it, holding its boards. A board is labelled with its piece's name and the name the cut list gives it, such as "Bookcase: A side", so no two labels in a document are the same.
- Handles and legs are drawn in the same group as plain dark grey solids, such as "Chest: G handle" and "Chest: C leg 1". They show where each fitting goes, not its exact shape.
- Saving the FreeCAD file saves the design, and opening the file brings it back.
- The boards are drawn from the design, so a furniture change redraws them and replaces any hand edits to those boards. The rest of the document is never touched.

## How it keeps your work safe

- **One undo step per change.** Every tool call that changes a document is one FreeCAD transaction. Its name starts with "Joinwright: " and then says what the call did. One Ctrl+Z takes it back, whether you press it or the agent calls `undo`.
- **Failed changes roll back.** Some changes FreeCAD refuses. Others would leave another object failing to compute, such as shrinking a box under its fillet. Either way the change is undone, and the error names what would break. The document stays as it was.
- **It waits while you edit.** You might be in the middle of an edit in FreeCAD, such as an open task panel. Then every change, undo and redo is refused with `USER_EDITING`, and the agent is told to ask you to finish or cancel it.
- **It never undoes your edits.** The agent's `undo` and `redo` only take back steps the agent made. If the next step is yours, it is refused, and the agent is told to ask you.
- **Exports never lose a file.** An export is written beside the target first and then moved into its place, so a failed export leaves the old file as it was. Paths must be on this computer's own drives, not network shares.
- **Only the furniture tools change the design.** `set_property` can't write the stored design, so the design never gets out of step with the engine's checks.
- **Loopback only, with no login.** The server listens only on 127.0.0.1. It checks the Host and Origin of every request, so web pages can't reach it. It has no password or token yet, so any program running on this computer can connect and change your open documents.

## A sample session

I ask: "Make a 120 by 80 by 10 mm mounting plate with rounded edges and a 20 mm hole in the middle. Then put an 800 mm wide, 2 m tall, 300 mm deep bookcase in white melamine next to it, on a plinth, with two doors. Show me, then give me the cut list."

The agent:

1. calls `new_document`, then `create_shape` for the plate and for a cylinder, `boolean` to cut the hole and `fillet` to round the edges;
2. calls `get_catalog`, then `add_carcass` with the size, material, plinth and doors. The bookcase appears in the same document, every hole and groove included;
3. calls `view_image` from the isometric direction and checks the picture;
4. calls `get_cut_list` and gives me the boards to cut, then calls `save_document` once I'm happy.

If I don't like the doors, I can ask for a change or press Ctrl+Z in FreeCAD. Either way, the doors go in one step.

## How it works

- **The server runs inside FreeCAD.**
  - The add-on is a Rust module that FreeCAD loads. `InitGui.py` holds the two lines FreeCAD needs to load any add-on.
  - The module starts the MCP server on a background thread.
  - FreeCAD's API may only be used from FreeCAD's main thread, so every tool call becomes a job that the main thread runs.
- **The AI never does furniture geometry.** It states what it wants, such as "a 1200 wide bookcase in 18 mm white melamine with a grooved back". The Rust engine computes every dimension and every hole and checks the result. A change that breaks a rule is refused with a code and a list of every problem, so the agent can correct itself.
- **Exact geometry.** Furniture lengths are whole micrometers. Solid geometry, drawings and STEP export come from FreeCAD.
- **Tested two ways.**
  - `cargo test --workspace` tests every tool's logic against a fake FreeCAD.
  - `cargo xtask freecad-check --freecad "D:/FreeCAD"` installs the add-on and runs a scripted MCP session against it in headless FreeCAD.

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
