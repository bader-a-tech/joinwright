# Joinwright design: more furniture (plan 1G)

- Date: 2026-12-15
- Author: Bader Aldoseri
- Status: Approved design for plan 1G.

## What this adds

Until now Joinwright builds one thing: a carcass, which is a box with shelves and a back. That is enough for a bookcase, but most furniture people actually order has a face: doors, drawers, a plinth or legs, handles, a worktop on top, a rail to hang clothes on. Plan 1G teaches the engine those, so an AI can design a kitchen, a wardrobe, a chest of drawers or a desk that looks finished and is built the way a workshop would build it.

The rule from the main design stays: the AI states intent, the engine decides every dimension, hole and fitting, and the validators check the result. Good looks come from the engine too. Gaps, hinge positions, drawer heights, handle positions and shelf spans follow fixed rules, so a weaker model still gets a tidy piece.

## What an AI can ask for after 1G

- A carcass with a **plinth** or **legs** under it.
- **Fronts** on a carcass: doors (one or a pair) on cup hinges, drawers on side mounted runners, or a stack of both, such as a drawer over a door in a kitchen base unit or four graduated drawers in a chest.
- **Handles** on every front, placed by rule, or none for push to open fronts.
- **Hanging rails** in a wardrobe.
- A **worktop**: a single thick slab, for a kitchen run or a desk top.
- A **desk**: two side panels, a top and a modesty panel.
- **Placement**: each piece can stand at a position in the room and turn in quarter turns, so several base units, wall units and a worktop form a kitchen run, and FreeCAD shows them where they will stand.
- Several pieces added in **one change**, so a whole kitchen run is one undo step.
- **Proportion and spacing checks** that warn about shelves that will sag, doors that are too wide and openings too shallow to hang clothes, with the fix in the message.
- A **design guide** the AI reads before it designs: standard heights, depths and spacing for each kind of furniture.

Out of scope for 1G: lift up and sliding doors, inset fronts, corner units, drawer dividers, solid wood tables with aprons (phase 4), appliances and sinks, wall fixing hardware, and editing in FreeCAD by hand.

## Fronts

Fronts are full overlay. Every front sits in front of the carcass and covers the front edges of the sides, top and bottom, leaving one even gap all round. The catalog rule `front_gap` (3 mm in the built-in catalog) is the gap between two fronts, and each front stops half a gap short of the carcass's outer edges. Two cabinets standing side by side therefore show the same 3 mm gap between their fronts as two doors on one cabinet. Fronts cover the carcass from the underside of the bottom panel to the top of the top panel; a plinth or legs stay visible below.

A carcass gets fronts through an optional `fronts` field:

- `material` (defaults to the carcass material) and `edge_band` (banded on all four edges, defaults to the carcass front edge band).
- `handle`: a catalog handle, or none.
- `sections`: stacked from the bottom up. Each section is a `door` (one door hinged `left` or `right`, or a pair) or `drawers` (a count). A section may give its `height`; sections without one share the rest. Unsized drawers in one section are graduated by default: each drawer front is the one above it times the catalog's `drawer_grading` ratio (1.2), the deepest at the bottom, which reads as calmer than equal fronts. `even` is the other choice.

A front narrower than 100 mm, or a drawer front lower than the runner needs, is refused with the numbers. Sections are drawn and numbered bottom up, so labels stay put when the AI changes the top section.

### Doors

A door hangs on cup hinges from the side it is hinged on. The catalog hinge gives the cup (35 mm across, 13 mm deep, its edge 4 mm from the door edge) and the mounting plate (two holes 32 mm apart on the System 32 line 37 mm from the front edge of the side).

- **How many hinges**: two up to 900 mm of door height, three up to 1600, four up to 2000, five above. The counts come from the catalog's `hinge_count` table, after the usual maker charts.
- **Where**: the top and bottom hinges sit `hinge_end_distance` (100 mm) from the door ends, and the others share the space between them evenly.
- **Clear of everything else on the side**: a plate's holes may not land within one System 32 pitch of a panel joined to the side or of a shelf pin. A hinge that would is moved along the side in 32 mm steps, toward the middle of the door, to the nearest clear row. If none is clear, the change is refused with the hinge and the panel that block it.
- A door must be thick enough for the cup plus 3 mm of material behind it.

A pair of doors hangs one from each side, meeting in the middle with one `front_gap` between them.

### Drawers

A drawer is a front, a box and a pair of runners.

- **Runners** are side mounted, from the catalog, each with its length, the clearance it needs on each side of the box (12.5 mm), its screw holes in the carcass side and in the box side (positions measured from the front), and the lowest box it fits. The template picks the longest runner that fits the inside depth of the carcass, unless the AI names one.
- **The box** is two sides, a front and a back between the sides, and a 3 mm bottom in a groove, all in the catalog's `drawer_box_material` (16 mm white melamine). Its width is the inside width minus the runner clearance on each side, its length is the runner's, and its height is the front height minus `drawer_box_top_clearance` (30 mm), but never higher than the opening behind the front allows. A drawer box lower than the runner needs is refused.
- The box sides take the front and back with confirmat screws; the front is screwed to the box from inside with short screws.
- **Runner holes** go on the System 32 line, so they line up with hinges and shelf pins on a workshop's line boring machine.
- A fixed shelf behind a drawer section is refused, because the box would hit it.

### Handles

A catalog handle has its hole spacing (96, 128 or 160 mm) and screw hole size. Handles go through the front:

- on a drawer, centered left to right, and centered top to bottom up to a front height of 250 mm, otherwise `handle_edge_distance` (50 mm) below the top edge;
- on a door, vertical, `handle_edge_distance` in from the edge away from the hinges, with its top end at the door's top minus `handle_edge_distance` on low doors, and centered on doors taller than 1200 mm.

Wall units turn this round: a carcass with `handle_at: bottom` puts door handles near the bottom instead. A front too small for the handle is refused.

## Plinths and legs

A carcass gets an optional `base`:

- `plinth`: the sides run to the floor, the bottom is raised to the plinth `height`, and a plinth board between the sides stands `setback` (50 mm by default) behind the front, joined to the sides like the top and bottom. It only works with the top and bottom between the sides.
- `legs`: catalog legs (such as adjustable 100 mm kitchen legs) screwed under the bottom, one in from each corner by `leg_inset`, with a fifth and sixth under the middle when the carcass is wider than 1000 mm. The whole carcass stands on them.

`height` stays the overall height, floor to top, so the AI never has to add the base itself.

## Hanging rails

`hanging_rails` lists rail heights in a carcass. Each rail is an oval steel tube from the catalog, cut to the inside width less 2 mm and held by two end supports screwed to the sides, centered front to back. The tube appears in the cut list as a part with its cut length, and the supports and screws in the hardware list. A rail closer than its catalog clearance (60 mm) to the panel above it is refused, because hangers would not fit.

## Worktops and desks

- **Worktop**: one slab, a template of its own with `width`, `depth` and a catalog worktop material (38 mm laminate). It has no joints of its own; it rests on the units below.
- **Desk**: two side panels, a top over them and a modesty panel set back between the sides, joined with the usual connector. Its `modesty_height` and `modesty_setback` have defaults that leave knee room.

## Placement and kitchen runs

Every piece gets an optional `placement`: `x`, `y` and `z` of its origin in the room in millimeters, and `rotation` in quarter turns about the vertical. Pieces without a placement keep today's behavior: FreeCAD lays them out side by side, to the right of any placed pieces. Placement does not change any part, so the cut list and hardware list don't change when a piece moves.

A new validator warns when two placed pieces overlap.

The MCP server gets `add_pieces`, which adds a list of pieces in one change, so a kitchen run of three base units, two wall units and a worktop is one undo step and is refused or kept as a whole. `add_piece` and `update_piece` take any template, and `add_carcass` and `update_carcass` stay for compatibility.

## Proportion and spacing checks

These are warnings, not refusals. They name the part, the number and the fix.

- `SHELF_SAG`: a shelf's expected sag under a full load of books, from its span, thickness and material stiffness, exceeds `span / max_sag_ratio`. The load (1000 N per square meter) and ratio (200) are catalog rules. The fix is a thicker board, a narrower span or a fixed divider.
- `DOOR_TOO_WIDE`: a single door wider than `max_door_width` (600 mm). Use a pair.
- `DRAWER_TOO_WIDE`: a drawer wider than `max_drawer_width` (1000 mm).
- `TOO_SHALLOW_TO_HANG`: a hanging rail in a carcass shallower inside than `min_hanging_depth` (530 mm).
- `PIECES_OVERLAP`: two placed pieces overlap.

## The design guide

The MCP server serves `joinwright://design-guide`, a short reference the AI reads before designing: kitchen base units 720 mm carcasses on a 100 to 150 mm plinth under a 38 mm worktop with a 20 to 30 mm front overhang, 560 to 580 deep; wall units 300 to 350 deep, their bottoms 500 to 600 mm above the worktop; wardrobes 580 to 650 deep with rails at 1700 to 1800 mm for long clothes or 1000 mm and 2000 mm for two tiers; bookcases 280 to 350 deep with 250 to 350 mm between shelves; desks 720 to 760 high and 600 to 800 deep; doors no wider than 600 mm; drawers graduated. A `design_furniture` prompt starts a session with the guide.

## Catalog changes

New hardware kinds (hinge, runner, handle, leg, rail support), new materials (16 mm drawer box board, 38 mm worktop, oval rail tube) and new rules (front gap, hinge distances and count table, drawer box clearance and grading, handle distance, plinth setback, leg inset, rail clearance, shelf load and sag ratio, widest door and drawer, hanging depth).

Adding to the catalog changes its version. A project made with the previous built-in catalog version still loads, because the new catalog lists that version as compatible and every old entry is unchanged; it is saved with the new version from then on. Any other mismatch is still refused.

## How it fits the engine

- **New joints.** `Hinge` (door on a side: cup in the door's back face, plate holes in the side's inside face across a gap), `Runner` (box side on a carcass side across the runner clearance), `FrontScrews` (drawer front to box front), `Handle`, `Leg` and `RailSupport`. Joinery today needs parts that touch, so these get their own placement code; the joints that exist keep theirs.
- **Fittings on one part.** A handle or a leg belongs to one board, so its connection names that board as host and guest. The `SELF_CONNECTION` check allows this for those two joints only.
- **Groove side.** The extra width of a back groove goes toward the middle of the parts that hold the back, not toward the middle of the whole piece, so the same code grooves a drawer bottom and adding fronts or a plinth never moves a groove.
- **Cam side.** Cam housings face the middle of the carcass box, not of the whole piece, for the same reason. A golden test pins that every carcass part keeps exactly the holes and grooves it has today when fronts, a plinth or legs are added.
- **Counting fittings.** The hardware list counts per connection: a hinge per cup hole, one runner per runner connection, one handle per handle, one leg per leg, two supports per rail. The existing fittings count exactly as they do now.
- **Warnings.** The engine already returns warnings with kept changes; the new checks are the first to use them.
- **Rails as parts.** The rail tube is a part with a `tube` material, so the cut list gives its length. It has no edge banding and no sheet to nest on.
- **Placement** lives on the piece, outside the piece frame. Joinery, checks, the cut list and the change list all work in the piece frame, so moving a piece changes none of them; only FreeCAD and the overlap check use it.

## Labels and old projects

Every new field is optional and defaults to what a carcass does today, so every existing project loads and builds exactly as before. New parts get letters after the carcass's own parts, in a fixed order: fronts bottom up, then drawer boxes, plinth, rails. Plan 1E still has to settle how labels survive edits.

## How it is split

1G is three plans, each ending in working software:

- **1G1 fronts and bases**: doors, drawers, handles, plinths, legs, the catalog additions and compatibility, and the sag, door and drawer checks. FreeCAD draws the fronts and handles.
- **1G2 rooms**: placement, `add_pieces`, `add_piece` and `update_piece`, worktops, desks, hanging rails, the overlap and hanging checks, the design guide and prompt. FreeCAD draws pieces where they stand.
- **1G3 the finish**: a gallery of reference designs (a kitchen run, a wardrobe, a chest of drawers, a desk, a bookcase with doors) kept as golden tests and screenshots, and any looks problems they show.
