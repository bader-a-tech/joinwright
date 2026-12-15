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

A corner needs a 90 degree turn. Units on the left wall turn 1, so their fronts face +x: x = their depth puts their backs on the wall, and each runs from its y toward +y for its width. On a right wall, the line x = W, turn them 3: x = W minus their depth, and each runs from its y toward -y.

Where two runs meet, the corner square belongs to one of them. Start the other run past that run's depth plus its fronts, 578 for a 560 deep unit with 18 mm fronts, plus a filler of about 50 mm so the doors and handles clear each other. Joinwright has no corner units yet.

For a run on the left wall that reaches the back wall: a 600 wide unit turned 1 at x 560, y -600 fills x 0 to 578 and y -600 to 0, and the run along the back wall starts at x 628.
