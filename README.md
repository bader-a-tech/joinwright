# Joinwright

**An MCP server that lets AI agents work in [FreeCAD](https://www.freecad.org).**

Install it into FreeCAD, connect your AI app (Claude Desktop, Claude Code, Cursor, VS Code or any other MCP client), and the agent can work in the FreeCAD document you have open: make shapes, cut and join them, round their edges, move them, measure them, export STEP or STL, and look at a picture of the 3D view to check its own work.

On top of that it has furniture tools. Ask for a cabinet and you get real FreeCAD parts with every hole, groove and fitting drilled where it belongs, plus the cut list and the hardware list to build it.

It is free, open source and written in Rust. FreeCAD stays the CAD program; Joinwright is how an agent uses it.

![An L-shaped kitchen an agent laid out in FreeCAD](docs/images/kitchen.png)

## What you can ask for

- "Make a 120 by 80 by 10 mm mounting plate with rounded edges and two 8 mm holes, then export it as STEP."
- "Measure the distance between these two parts."
- "Add a 600 mm kitchen base unit on a plinth, with a drawer over a door and bar handles. Then give me the cut list and what hardware to buy."
- "Make a chest of four drawers on legs, 800 wide, in white melamine."
- "Lay out a kitchen along my 2.4 m back wall, with wall units over the base units and two more base units round the corner."
- "Show me the model from the front."

## Install

Joinwright runs on Windows for now. I test it with FreeCAD 26.3; FreeCAD 1.1 or newer should work.

1. Install FreeCAD from [freecad.org](https://www.freecad.org), start it once and close it.
2. Download `joinwright-windows-x64.zip` from the [latest release](https://github.com/bader-a-tech/joinwright/releases/latest).
3. Open `%APPDATA%\FreeCAD` in File Explorer, then the folder named after your FreeCAD version (such as `v26-3` or `v1-1`). Make a folder called `Mod` there if there isn't one, and copy the `Joinwright` folder from the zip into it.
   - Can't find it? In FreeCAD, open View > Panels > Python console, type `App.getUserAppDataDir()` and press Enter. `Mod` goes inside the folder it shows.
4. Start FreeCAD. Its Report view (View > Panels > Report view) says:

```
Joinwright: agents can connect at http://127.0.0.1:47652/mcp
```

Keep FreeCAD open while the agent works. `INSTALL.txt` in the zip has the same steps.

## Connect your AI app

**Claude Desktop, and other apps that start a program:** open Settings > Developer > Edit Config and add the bridge that came in the zip. Change `<you>` and the version folder to match your computer, and use `/`, not `\`:

```json
{
  "mcpServers": {
    "joinwright": {
      "command": "C:/Users/<you>/AppData/Roaming/FreeCAD/v26-3/Mod/Joinwright/joinwright-mcp.exe"
    }
  }
}
```

Restart the app. If FreeCAD isn't running, the agent is told to ask you to start it, and the next call works once you do.

**Claude Code, Cursor, VS Code and other apps that speak HTTP:** point them at the address FreeCAD shows. For Claude Code:

```
claude mcp add --transport http joinwright http://127.0.0.1:47652/mcp
```

## Tools

Lengths are in millimeters and angles in degrees. Every tool that works on a document takes the document's `name`, as `list_documents` or `new_document` gives it.

**Documents:** `list_documents`, `new_document`, `open_document`, `save_document`, `close_document`. Closing a document with unsaved changes is refused unless the agent asks to discard them.

**Looking at a model**

| Tool | What it does |
|---|---|
| `list_objects` | Every object: name, label, type, group, visibility and bounding box |
| `get_object` | One object's properties, placement, bounding box, volume and area |
| `measure` | One object's size, or the distance between two objects |
| `view_image` | A picture of the 3D view from a named direction, which the agent can see |

**Making and changing shapes**

| Tool | What it does |
|---|---|
| `create_shape` | A box, cylinder, sphere, cone or torus, with a label and placement |
| `extrude_profile` | A closed outline of points on a plane, extruded to a height |
| `boolean` | Cut, fuse or common of objects, kept parametric |
| `fillet`, `chamfer` | Round or bevel edges, all of them or chosen by number |
| `set_placement` | Move and turn an object |
| `set_property` | Change a number, length, angle, text, true or false, vector, color or placement |
| `delete_objects` | Remove objects |
| `export` | STEP, IGES, STL, OBJ or BREP |
| `undo`, `redo`, `recompute` | FreeCAD's own undo, redo and recompute |
| `run_python` | Run Python inside FreeCAD. Off unless you turn it on (see Settings) |

**Furniture**

| Tool | What it does |
|---|---|
| `get_catalog` | The materials, edge bands, fittings and rules the other furniture tools use |
| `add_carcass`, `update_carcass` | Add or change a cabinet: size, material, back, shelves, plinth or legs, doors, drawers and handles |
| `place_piece` | Stand a cabinet where it goes in the room, turned to face the right way |
| `rename_piece`, `remove_piece` | Rename or remove a cabinet |
| `get_design` | Every cabinet with where it stands in the room, and every board with its label, size and position |
| `get_cut_list`, `get_hardware_list` | What to cut and what fittings to buy, as rows and CSV |
| `export_project`, `import_project` | The whole furniture design as JSON |

## How the furniture tools work

The agent says what it wants: "a 600 wide base unit in 18 mm white melamine, a plinth, a 140 mm drawer over a left hinged door, bar handles". Joinwright's engine works out every board, every cam lock, dowel, hinge cup, runner and handle hole on the 32 mm system, and checks the result: parts that overlap, holes that collide, panels too big for a sheet, loose parts. A change that breaks a rule is refused with every problem listed, so the agent can fix it and try again. A design that works but isn't wise, such as a shelf that would sag or a door too wide, is kept and comes back with a warning.

The furniture design is saved inside the FreeCAD file, in a group labelled "Joinwright". Each cabinet is a group of boards labelled like the cut list, such as "Base unit: A side". Handles and legs are drawn as simple dark grey shapes that show where they go.

Before it designs, the agent can read the design guide, the resource `joinwright://design-guide`, or start from the `design_furniture` prompt. It has the sizes I start from for kitchens, wardrobes, bookcases and desks, and how to lay cabinets out along a wall. Joinwright builds the cabinets; the agent decides their sizes and where they stand.

## How it keeps your work safe

- **One undo step per change.** One Ctrl+Z takes back what the agent just did.
- **Failed changes roll back.** If a change fails, or would break another object, the document stays as it was.
- **It waits while you edit.** If you're in the middle of an edit in FreeCAD, the agent is told to wait for you.
- **It never undoes your own edits.** The agent's undo only takes back the agent's steps.
- **Exports never lose a file.** A failed export leaves the old file as it was.
- **Only on this computer.** The server listens only on 127.0.0.1, and web pages can't reach it. It has no password yet, so any program on this computer can use it while FreeCAD is open.

## Good to know

- **Placing cabinets:** the agent stands each cabinet in the room by the front left bottom corner of its carcass, in millimeters, and turns it in quarter turns, so it can lay out a run along a wall, turn the units on the next wall round a corner, leaving the corner itself clear so every door can open, and hang wall units above. A cabinet the agent doesn't place stands in a row to the right of the placed ones. Cabinets that share space come back with a PIECES_OVERLAP warning. Moving a cabinet never changes its cut list or hardware. A worktop is a plain FreeCAD box for now, and there are no corner units yet.
- **Hand edits:** editing a cabinet's boards by hand works until the agent next changes that cabinet, which redraws them. The rest of the document is never touched.
- **Settings**, set in the environment FreeCAD starts in:
  - `JOINWRIGHT_PORT` changes the port (47652 by default). Give the bridge `"args": ["--url", "http://127.0.0.1:PORT/mcp"]` to match.
  - `JOINWRIGHT_ALLOW_PYTHON=1` turns on `run_python`. It can do anything you can, including reading and deleting your files, so turn it on only for an agent you trust.
- **Without the window:** `FreeCADCmd -c "import joinwright_freecad; joinwright_freecad.serve()"` runs the same server in headless FreeCAD. Everything works except `view_image`.

## Build from source

You need the MSVC Rust toolchain and the Visual Studio C++ Build Tools. Then:

```
cargo xtask freecad-install --freecad "D:/FreeCAD"
```

That builds the add-on and the bridge and copies them into FreeCAD's `Mod/Joinwright`. `cargo test --workspace` tests every tool against a fake FreeCAD, and `cargo xtask freecad-check --freecad "D:/FreeCAD"` runs a scripted agent session in headless FreeCAD.

The [roadmap](docs/plans/2026-11-29-phase-1-roadmap.md) has what's done and what's next, and [docs/design](docs/design) has the designs.

## License

Joinwright is dual licensed under either of

- Apache License, Version 2.0 ([LICENSE-APACHE](LICENSE-APACHE))
- MIT license ([LICENSE-MIT](LICENSE-MIT))

at your option.

Unless you explicitly state otherwise, any contribution intentionally submitted for inclusion in the work by you, as defined in the Apache-2.0 license, shall be dual licensed as above, without any additional terms or conditions.
