# Changelog

What changed in each release of Joinwright.

## 0.2.0, 2026-12-15

Cabinets can now stand where they belong in a room.

- `place_piece` stands a cabinet in the room by the front left bottom corner of its carcass, in millimeters, and turns it in quarter turns. `add_carcass` takes the same `placement`, so a kitchen run can be laid out along a wall, round a corner and with wall units above. A cabinet without a placement stands in a row beside the placed ones, as before.
- Moving a cabinet changes none of its boards, so the cut list and hardware list stay the same, and FreeCAD redraws only the cabinet that moved.
- `get_design` shows where each cabinet stands and the box its boards fill in the room.
- Placed cabinets whose boards share space come back with a `PIECES_OVERLAP` warning that says by how much. Cabinets that only touch are fine.
- The design guide, the resource `joinwright://design-guide`, gives agents the sizes I start from for kitchens, wardrobes, bookcases and desks, and how to lay out a run and a corner so every door can open. The `design_furniture` prompt starts a session with it.
- The stdio bridge passes the prompt and the guide on, and serves its own copies when FreeCAD isn't running or runs an older Joinwright.
- Project files without placements load and save exactly as before.

## 0.1.0, 2026-12-15

The first release.

- An MCP server inside FreeCAD, with a stdio bridge for clients that start servers as programs.
- General FreeCAD tools: documents, shapes, extrusions, booleans, fillets and chamfers, placement and properties, measuring, export to STEP, IGES, STL, OBJ and BREP, undo and redo, and a picture of the 3D view.
- Furniture tools: cabinets with shelves and backs, plinths or legs, doors on cup hinges, drawers on runners and handles, every hole and groove drilled, with the cut list and hardware list.
- Checks that refuse designs that can't be built, and warnings for ones that work but aren't wise, such as a shelf that sags or a door too wide.
- Every change is one undo step, a failed change leaves the document as it was, and the agent never undoes your own edits.
