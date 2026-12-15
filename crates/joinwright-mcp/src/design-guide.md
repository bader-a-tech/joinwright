# Joinwright design guide

Read this before you design furniture with Joinwright.

Joinwright builds the cabinets: every board, hole, hinge, runner and handle, checked against the catalog, so they can be cut and put together. You decide what to build, how big each piece is and where it stands in the room. These are the sizes I start from. When the user's room or wishes say otherwise, follow the user, and ask when you don't know.

## How I work through a design

1. Ask what the user wants and how big the room or the wall is.
2. Call get_catalog for the material, edge band and hardware ids.
3. Add each piece with add_carcass, giving its `placement` so it stands where it goes.
4. Read every warning that comes back and tell the user about it with its fix.
5. Check get_design: each piece's `world_bounds` is the box its boards fill in the room.
6. When the user is happy, get_cut_list and get_hardware_list say what to cut and buy.

## Sizes that work

### Kitchens

- Base units: a 720 mm carcass on a 100 to 150 mm plinth, 560 to 580 deep. `height` is floor to top with the plinth, so it is 820 to 870.
- Worktop: 38 mm thick on top of the base units, overhanging the fronts by 20 to 30 mm.
- Wall units: 300 to 350 deep and usually 720 high, their bottoms 500 to 600 mm above the worktop. Give their fronts `"handle_at": "bottom"` so the handles sit where a hand reaches.
- A drawer over a door is the usual base unit; a stack of drawers suits pans.

### Wardrobes

580 to 650 deep. A rail at 1700 to 1800 mm takes long clothes; rails at 1000 and 2000 mm give two tiers. Joinwright doesn't fit hanging rails yet, so tell the user the rail is theirs to add.

### Bookcases

280 to 350 deep, with 250 to 350 mm between shelves. A long shelf sags under books; Joinwright warns with SHELF_SAG, and a fixed shelf, a divider or a narrower carcass fixes it.

### Desks

720 to 760 high and 600 to 800 deep. Joinwright has no desk yet.

### Fronts

- A single door no wider than 600 mm. Wider than that, use a pair of doors; Joinwright warns with DOOR_TOO_WIDE.
- Leave drawer heights out and the drawers are graduated, the deepest at the bottom, which looks calmer than equal fronts. Four graduated drawers make a chest.

## The room

Lengths are millimeters. The room has three axes: +x to the right along the front of the furniture, +y from the front toward the back, and +z up from the floor.

Every piece has an origin: the front left bottom corner of the carcass, on the floor under the front edge of its left side. Doors and drawer fronts stand in front of that edge, so they reach to y minus their thickness (18 mm for the usual fronts). A plinth or legs stand on the floor at z 0.

A placement is `x`, `y` and `z`, where the origin stands in the room, and `rotation`, in quarter turns counterclockwise seen from above, about the origin, before it moves:

| rotation | the fronts face | the piece runs from its origin |
|---|---|---|
| 0 | -y | toward +x, its back toward +y |
| 1 | +x | toward +y, its back toward -x |
| 2 | +y | toward -x, its back toward -y |
| 3 | -x | toward -y, its back toward +x |

place_piece moves a piece that is already there, or takes its placement away. A piece without a placement stands in a row to the right of the placed ones, which is fine for a single piece but says nothing about the room.

### A run along a wall

I put the back wall on the line y = 0 and the left wall on the line x = 0, so the room is at x above 0 and y below 0.

- Back of the units against the wall: rotation 0 and y = minus the carcass depth, so -560 for a 560 deep unit.
- Units touch side by side: each unit's x is the one before plus that one's width. Touching is fine. Boards that share space get a PIECES_OVERLAP warning that says by how much; move one with place_piece.
- Wall units: z = the top of the worktop plus 500 to 600. With 870 base units and a 38 mm worktop the top is at 908, so z is 1408 to 1508, and y = minus the wall unit's depth.
- A worktop is a plain create_shape box, 38 mm high, as long as the run and as deep as the units plus their fronts plus the overhang: 600 for 560 deep units, 18 mm fronts and a 22 mm overhang. Put its corner at x = where the run starts, y = minus its depth and z = the base units' height.

A run of two base units with a wall unit over the first:

| piece | made with | placement |
|---|---|---|
| Base unit 1 | add_carcass: 600 wide, 870 high, 560 deep, 150 mm plinth | x 0, y -560, z 0 |
| Base unit 2 | add_carcass: 600 wide, 870 high, 560 deep, 150 mm plinth | x 600, y -560, z 0 |
| Wall unit 1 | add_carcass: 600 wide, 720 high, 330 deep, no base | x 0, y -330, z 1458 |
| Worktop | create_shape: box 1200 long, 600 wide, 38 high | position x 0, y -600, z 870 |

### Corners

A corner needs a 90 degree turn, and the corner itself stays empty. Joinwright has no corner units yet, so nothing stands in the corner square under the worktop.

The rule behind this: no door may open against another cabinet. In front of every door there must be open room at least as deep as the door is wide, so it can swing all the way open. A unit standing in the corner square would face the side of the first unit of the other run, a few centimeters away, and its door could not open. So check every door: the box as wide and high as the door and as deep as the door is wide, in front of it, must be clear of every other cabinet.

With a back wall run and a left wall run of 560 deep units with 18 mm fronts:

- The corner square is 628 by 628: the units' depth plus their fronts, 578, plus a filler of about 50 mm so the doors and handles of the two runs clear each other.
- The back run starts at x = 628, with rotation 0 and y = -560, and runs toward +x as usual.
- The left run turns 1, so its fronts face +x, and stands at x = 560 so its backs are on the wall. It starts at y = -628 and runs toward -y. A unit turned 1 runs from its origin toward +y, so its y is where it ends nearest the corner minus its width: the first unit's y is -628 minus its width, and each next unit's y is the one before minus its width.
- The worktops cover the corner: one along the left wall from the far end of the left run up to the back wall, and one along the back wall from the left worktop's edge to the end of the back run.
- Wall units in a corner follow the same rule with their own depth: 330 deep units with 18 mm fronts leave a corner square of 398.

An L kitchen with one unit on the left wall and two on the back wall:

| piece | made with | placement |
|---|---|---|
| Left unit | add_carcass: 600 wide, 870 high, 560 deep, 150 mm plinth, a drawer over a door | x 560, y -1228, z 0, rotation 1 |
| Sink unit | add_carcass: 800 wide, 870 high, 560 deep, 150 mm plinth, a pair of doors | x 628, y -560, z 0 |
| Drawer unit | add_carcass: 600 wide, 870 high, 560 deep, 150 mm plinth, three drawers | x 1428, y -560, z 0 |
| Left worktop | create_shape: box 600 long, 1228 wide, 38 high | position x 0, y -1228, z 870 |
| Back worktop | create_shape: box 1428 long, 600 wide, 38 high | position x 600, y -600, z 870 |

The left unit fills x 0 to 578 and y -1228 to -628, and its door faces open floor. The sink unit fills x 628 to 1428 and y -578 to 0, and the drawer unit x 1428 to 2028.

On a right wall, the line x = W, everything is mirrored. The back run ends at x = W - 628. The right run turns 3, so its fronts face -x, and stands at x = W - 560. A unit turned 3 runs from its origin toward -y, so the first unit's y is -628 and each next unit's y is the one before minus that one's width. The right worktop is a box 600 long at x = W - 600, and the back worktop stops there.
