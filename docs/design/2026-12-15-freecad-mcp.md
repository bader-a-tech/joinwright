# Joinwright design: an MCP server for FreeCAD

- Date: 2026-12-15
- Author: Bader Aldoseri
- Status: Approved direction. Replaces the "FreeCAD watches a file" setup from plan 1C.

## What Joinwright is

Joinwright is an MCP server that lets any AI agent work in FreeCAD. The agent gets two sets of tools:

- **FreeCAD tools** to work with any document: open and save documents, list and inspect objects, make shapes, combine them, move them, change their properties, measure, export STEP or STL, and look at the 3D view as a picture.
- **Furniture tools** on top: ask for a carcass with shelves, a plinth, doors and so on, and get real FreeCAD parts with every hole, groove and fitting placed by the Joinwright engine, plus the cut list and the hardware list.

It is not a CAD program of its own. FreeCAD is the CAD program; Joinwright is how an agent uses it, and how it gets furniture right.

## Why it changes

Until now the AI talked to Joinwright's engine, and FreeCAD only watched a file and drew the result. The agent could not see or touch anything else in FreeCAD, and FreeCAD was a screen. Now the agent works in the open FreeCAD document itself.

## How it fits together

```
 AI agent (any MCP client)
    |  stdio                         |  Streamable HTTP
 joinwright-mcp.exe  ---- HTTP ----> 127.0.0.1:47652/mcp
 (bridge for stdio clients)          |
                       FreeCAD with the Joinwright add-on (Rust module)
                         MCP server thread (rmcp on tokio)
                                     | jobs
                         FreeCAD main thread runs each job
                         (a Qt timer in the GUI, a loop in headless FreeCAD)
                                     |
                         FreeCAD's own API: documents, Part, view
```

- **The server runs inside FreeCAD.** The add-on's Rust module starts the MCP server on a background thread when FreeCAD starts. FreeCAD's API may only be used from its main thread, so every tool call becomes a job that the main thread runs and answers. The GUI drains jobs from a Qt timer; headless FreeCAD (`FreeCADCmd`) runs `joinwright_freecad.serve()`, which drains them in a loop, for agents on servers and for tests.
- **HTTP for clients that speak it** (Claude Code, Cursor, VS Code and others) at `http://127.0.0.1:47652/mcp`, loopback only, with the Host and Origin checks the server already has. `JOINWRIGHT_PORT` changes the port.
- **A bridge for stdio clients** such as Claude Desktop. `joinwright-mcp.exe` speaks stdio, lists the same tools itself, and forwards each call to FreeCAD. If FreeCAD is not running, the call fails with a message telling the agent to ask the user to start FreeCAD, so the agent never sees an empty tool list. As built:
  - The bridge is the program's only mode now, and it takes only `--url` for a loopback address.
  - Tool calls fail with the code `FREECAD_NOT_RUNNING` when FreeCAD isn't running.
  - A connection that drops during a call gets the same code, with a note that the change may or may not have been made, so the agent reads the document before trying again.
  - The next call connects again. If FreeCAD restarted, the bridge starts a new MCP session instead of failing with the old one.
  - Results, images included, are passed on unchanged.
- **One code path for the tools.** The tools are written once in `joinwright-mcp` against a `Cad` trait. The add-on implements `Cad` with FreeCAD's API through PyO3; a fake implementation in plain Rust lets every tool's logic be tested with `cargo test`. Real geometry is tested in headless FreeCAD by `cargo xtask freecad-check`, which runs a scripted MCP session against it.

## FreeCAD tools

| Tool | Does |
|---|---|
| `list_documents`, `new_document`, `open_document`, `save_document`, `close_document` | Documents. `save_document` without a path saves where the document came from. |
| `list_objects` | Every object in a document: name, label, type, group, visibility and bounding box. |
| `get_object` | One object's properties, placement, bounding box, volume and area. |
| `create_shape` | A parametric box, cylinder, sphere, cone or torus, with a label and placement. |
| `extrude_profile` | A closed outline of points on a plane, extruded to a height: the way to make any flat shape. |
| `boolean` | Cut, fuse or common of objects, kept parametric. |
| `fillet`, `chamfer` | Round or bevel edges of a shape, all or by edge number. |
| `set_placement` | Move and turn an object. |
| `set_property` | Change any simple property (numbers, lengths, text, true or false, vectors, colors). |
| `delete_objects` | Remove objects. |
| `measure` | Distance between two objects, or one object's size. |
| `export` | STEP, IGES, STL, OBJ or BREP of a document or some of its objects. |
| `view_image` | A picture of the 3D view from a named direction, returned as an image the agent can see. Only with the GUI. |
| `undo`, `redo`, `recompute` | FreeCAD's own undo and redo for the document. |

Every tool call that changes a document is one FreeCAD transaction, so one `undo` takes it back, whether the agent or the user presses Ctrl+Z.

As built, the transactions also keep the user's own work safe:

- **Our steps are tagged.** Each transaction's name starts with "Joinwright: ". The agent's `undo` and `redo` refuse a step that isn't tagged, so an agent never takes back an edit the user made.
- **Nothing changes while the user edits.** A change, undo or redo is refused with the new code `USER_EDITING` in two cases. One is when the document has a transaction of the user's open with changes in it (`HasPendingTransaction`). The other is when FreeCAD's window shows a task dialog. The error tells the agent to ask the user to finish or cancel the edit.
- **Nothing gets broken.** Each change records which objects were already failing to compute before it. If any other object fails after the recompute, the change is rolled back and refused with `NOT_POSSIBLE`, naming that object.
- **Saving clears the window's mark.** Saving through FreeCAD's App document leaves the window's "modified" mark on. That mark would then make `close_document` refuse with unsaved changes, so `save_document` clears it after a successful save.

`run_python`, which runs any Python inside FreeCAD, is off unless the user turns it on with `JOINWRIGHT_ALLOW_PYTHON=1`, because it can do anything the user can.

## Furniture tools

The furniture tools are the ones the server has now (`get_catalog`, `add_carcass`, `update_carcass`, `rename_piece`, `remove_piece`, `get_design`, `get_cut_list`, `get_hardware_list`, `export_project`, `import_project`), working on the document the agent names.

- **The design lives in the document.** A group object labelled "Joinwright" holds the furniture design as a property, and each piece is a group under it with its boards. Saving the FreeCAD file saves the design; opening it brings the design back.
- **Undo is FreeCAD's.** A furniture change rewrites the design property and redraws the changed pieces in one transaction, so FreeCAD's undo restores both together. The engine is rebuilt from the property when needed, so it can never disagree with the document.
- **Hand edits.** The boards are drawn from the design, so a furniture change redraws them and replaces hand edits to those boards. Other objects in the document are never touched. Feeding hand edits back into the design is still for later.

## What goes away

The watched design file, `JOINWRIGHT_DESIGN`, and the server's own `--project` autosave go away, because the design is in the FreeCAD document now. The engine, the joinery, the checks, the outputs and the scene code stay as they are.

## Out of scope for now

Sketcher constraints and PartDesign bodies, TechDraw sheets, assemblies, Mac and Linux builds, and the Addon Manager listing.
