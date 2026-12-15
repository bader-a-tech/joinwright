//! Engine pieces turned into simple solids: a block per board, minus a cylinder per
//! hole and a block per groove. Coordinates are millimeters as `f64`, the unit FreeCAD
//! works in, converted from the engine's exact micrometers only here, at the edge.

use joinwright_core::catalog::Catalog;
use joinwright_core::connection::Joint;
use joinwright_core::feature::{Feature, Hole, HoleKind};
use joinwright_core::geometry::{Aabb, Axis, Direction, Vec3};
use joinwright_core::hardware::HardwareKind;
use joinwright_core::part::{Part, Role};
use joinwright_core::piece::{Piece, Placement};
use joinwright_core::units::Length;
use std::collections::BTreeMap;
use std::hash::{DefaultHasher, Hash, Hasher};

/// Space between unplaced pieces laid out side by side.
pub const PIECE_GAP: Length = Length::mm(300);

/// `PIECE_GAP` in millimeters.
pub const PIECE_GAP_MM: f64 = PIECE_GAP.um() as f64 / 1000.0;

/// How far a cutting tool reaches past a face it is flush with. A cut that stops exactly
/// at a face can leave a skin of zero thickness, so tools go 10 micrometers further.
pub const OVERCUT: Length = Length::from_um(10);

/// An axis-aligned box in millimeters.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Block {
    /// The lowest corner.
    pub origin: [f64; 3],
    /// The extent along X, Y and Z.
    pub size: [f64; 3],
}

/// Material to remove from a board.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Cut {
    /// A drilled hole.
    Cylinder {
        /// The center of the circle the drill starts from, just outside the face.
        base: [f64; 3],
        /// A unit vector along the drilling direction.
        axis: [f64; 3],
        /// Half the drill diameter.
        radius: f64,
        /// How far the drill goes from `base`, overcut included.
        height: f64,
    },
    /// A groove or rebate.
    Block(Block),
}

/// One board, ready to draw.
#[derive(Debug, Clone, PartialEq)]
pub struct Solid {
    /// Unique and ASCII, so it can be a FreeCAD object name: `jw<piece id>_<label>`.
    pub key: String,
    /// What the user sees, the piece name first so every label in a document is
    /// different, such as "Bookcase: A side".
    pub label: String,
    /// What the board does in the piece.
    pub role: Role,
    /// The catalog id of the board's material, such as "melamine-white-18".
    pub material: String,
    /// Red, green and blue from 0 to 1.
    pub color: (f32, f32, f32),
    /// The whole board before any cuts.
    pub block: Block,
    /// Holes and grooves to remove from `block`.
    pub cuts: Vec<Cut>,
}

impl Solid {
    /// The board's volume in cubic millimeters once its cuts are made, counting only the
    /// part of each cut inside the board. Cuts that overlap each other are counted twice,
    /// so this is a close estimate, not exact; it is for checking a drawing.
    pub fn expected_volume(&self) -> f64 {
        let board = &self.block;
        let mut volume = board.size.iter().product::<f64>();
        for cut in &self.cuts {
            volume -= match cut {
                Cut::Block(groove) => (0..3)
                    .map(|i| {
                        overlap(
                            board,
                            i,
                            groove.origin[i],
                            groove.origin[i] + groove.size[i],
                        )
                    })
                    .product::<f64>(),
                Cut::Cylinder {
                    base,
                    axis,
                    radius,
                    height,
                } => {
                    let i = (0..3).find(|&i| axis[i] != 0.0).unwrap_or(0);
                    let end = base[i] + axis[i] * height;
                    let inside = overlap(board, i, base[i].min(end), base[i].max(end));
                    std::f64::consts::PI * radius * radius * inside
                }
            };
        }
        volume
    }
}

/// How much of `low..high` along axis `i` lies within the board.
fn overlap(board: &Block, i: usize, low: f64, high: f64) -> f64 {
    let start = low.max(board.origin[i]);
    let end = high.min(board.origin[i] + board.size[i]);
    (end - start).max(0.0)
}

/// The shape of a fitting, added to the drawing rather than cut from a board.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum FittingShape {
    /// A bar, such as a handle.
    Block(Block),
    /// A round post, such as a leg.
    Cylinder {
        /// The center of one end.
        base: [f64; 3],
        /// A unit vector from that end toward the other.
        axis: [f64; 3],
        radius: f64,
        height: f64,
    },
}

/// A handle or a leg, drawn so the furniture looks whole. It is a simple stand in for
/// the real fitting, not a model of it.
#[derive(Debug, Clone, PartialEq)]
pub struct Fitting {
    /// Unique and ASCII, like a board's: `jw<piece id>_<label>_handle` for the handle on
    /// front `<label>`, `jw<piece id>_<label>_leg<n>` for the legs under board `<label>`.
    pub key: String,
    /// What the user sees, the piece name first, such as "Chest: G handle" or
    /// "Chest: C leg 1".
    pub label: String,
    /// Red, green and blue from 0 to 1.
    pub color: (f32, f32, f32),
    /// The pieces it is made of, drawn as one object. They touch but don't overlap.
    pub shapes: Vec<FittingShape>,
}

impl Fitting {
    /// The fitting's volume in cubic millimeters.
    pub fn volume(&self) -> f64 {
        self.shapes
            .iter()
            .map(|shape| match *shape {
                FittingShape::Block(block) => block.size.iter().product(),
                FittingShape::Cylinder { radius, height, .. } => {
                    std::f64::consts::PI * radius * radius * height
                }
            })
            .sum()
    }
}

/// One piece of furniture.
#[derive(Debug, Clone, PartialEq)]
pub struct Group {
    /// `jw<piece id>`, a FreeCAD object name.
    pub key: String,
    /// The piece's name, such as "Bookcase".
    pub name: String,
    /// One per board, in the engine's part order.
    pub solids: Vec<Solid>,
    /// Handles and legs, which aren't boards: one per handle or leg connection.
    pub fittings: Vec<Fitting>,
}

impl Group {
    /// A number that changes whenever anything drawn for this piece changes: its key,
    /// name, labels, colors, boards, cuts or fittings, positions included. A viewer that stores it
    /// can skip redrawing a piece whose fingerprint is the same. It is stable within one
    /// build of this crate, not across versions, so store it only for the session.
    pub fn fingerprint(&self) -> u64 {
        let mut hasher = DefaultHasher::new();
        self.key.hash(&mut hasher);
        self.name.hash(&mut hasher);
        for solid in &self.solids {
            solid.key.hash(&mut hasher);
            solid.label.hash(&mut hasher);
            solid.role.hash(&mut hasher);
            solid.material.hash(&mut hasher);
            for channel in [solid.color.0, solid.color.1, solid.color.2] {
                channel.to_bits().hash(&mut hasher);
            }
            hash_block(&solid.block, &mut hasher);
            solid.cuts.len().hash(&mut hasher);
            for cut in &solid.cuts {
                match cut {
                    Cut::Cylinder {
                        base,
                        axis,
                        radius,
                        height,
                    } => {
                        0u8.hash(&mut hasher);
                        for value in base.iter().chain(axis).chain([radius, height]) {
                            value.to_bits().hash(&mut hasher);
                        }
                    }
                    Cut::Block(block) => {
                        1u8.hash(&mut hasher);
                        hash_block(block, &mut hasher);
                    }
                }
            }
        }
        self.fittings.len().hash(&mut hasher);
        for fitting in &self.fittings {
            fitting.key.hash(&mut hasher);
            fitting.label.hash(&mut hasher);
            for channel in [fitting.color.0, fitting.color.1, fitting.color.2] {
                channel.to_bits().hash(&mut hasher);
            }
            fitting.shapes.len().hash(&mut hasher);
            for shape in &fitting.shapes {
                match shape {
                    FittingShape::Block(block) => {
                        0u8.hash(&mut hasher);
                        hash_block(block, &mut hasher);
                    }
                    FittingShape::Cylinder {
                        base,
                        axis,
                        radius,
                        height,
                    } => {
                        1u8.hash(&mut hasher);
                        for value in base.iter().chain(axis).chain([radius, height]) {
                            value.to_bits().hash(&mut hasher);
                        }
                    }
                }
            }
        }
        hasher.finish()
    }
}

fn hash_block(block: &Block, hasher: &mut DefaultHasher) {
    for value in block.origin.iter().chain(&block.size) {
        value.to_bits().hash(hasher);
    }
}

/// Everything to draw for a design.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Scene {
    /// One per piece, in the engine's piece order.
    pub groups: Vec<Group>,
}

/// Builds the scene for a design. A placed piece is drawn where its placement puts it.
/// The unplaced pieces are moved along X so they stand side by side, `PIECE_GAP` apart,
/// in the order the engine keeps them, starting `PIECE_GAP` to the right of every placed
/// piece. Moving is only for showing them; the design itself is untouched. Fittings
/// take their sizes from `catalog`.
///
/// The pieces must come from the engine, which has validated them: unique part labels
/// within a piece and sizes far from overflow are taken as given here.
pub fn build(pieces: &[Piece], catalog: &Catalog) -> Scene {
    let groups = pieces
        .iter()
        .zip(layout(pieces))
        .filter(|(piece, _)| !piece.parts.is_empty())
        .map(|(piece, place)| Group {
            key: format!("jw{}", piece.id.0),
            name: piece.name.clone(),
            solids: piece
                .parts
                .iter()
                .map(|part| solid(piece, part, place))
                .collect(),
            fittings: fittings(piece, catalog, place),
        })
        .collect();
    Scene { groups }
}

/// Where [`build`] draws each piece, in the engine's piece order: a placed piece's own
/// placement, and for an unplaced piece the move along X that stands it in the row.
/// Placed pieces never move when other pieces change; the row moves with the placed
/// pieces' right hand end.
pub fn layout(pieces: &[Piece]) -> Vec<Placement> {
    let mut next_x = pieces
        .iter()
        .filter(|piece| piece.placement.is_some())
        .filter_map(Piece::world_bounds)
        .map(|bounds| bounds.max.x + PIECE_GAP)
        .max()
        .unwrap_or(Length::ZERO);
    pieces
        .iter()
        .map(|piece| {
            if let Some(placement) = piece.placement {
                return placement;
            }
            let Some(bounds) = piece.bounds() else {
                return Placement::default();
            };
            let place = Placement {
                x: next_x - bounds.min.x,
                ..Placement::default()
            };
            next_x += bounds.extent(Axis::X) + PIECE_GAP;
            place
        })
        .collect()
}

fn solid(piece: &Piece, part: &Part, place: Placement) -> Solid {
    let cuts = part
        .features
        .iter()
        .map(|feature| match feature {
            Feature::Hole(hole) => {
                let back = hole.direction.opposite();
                let start = hole.entry.moved(back, OVERCUT);
                let extra = if hole.through { OVERCUT * 2 } else { OVERCUT };
                Cut::Cylinder {
                    base: point(start, place),
                    axis: unit(place.direction(hole.direction)),
                    radius: mm(hole.diameter) / 2.0,
                    height: mm(hole.depth + extra),
                }
            }
            Feature::Groove(groove) => {
                Cut::Block(block(&overcut(&groove.region, &part.bounds), place))
            }
        })
        .collect();
    Solid {
        key: format!("jw{}_{}", piece.id.0, ascii(&part.label)),
        label: format!(
            "{}: {} {}",
            piece.name,
            part.label,
            part.role.as_str().replace('_', " ")
        ),
        role: part.role,
        material: part.material.0.clone(),
        color: color(part.role),
        block: block(&part.bounds, place),
        cuts,
    }
}

/// Fittings are drawn dark grey, like metal.
const FITTING_COLOR: (f32, f32, f32) = (0.25, 0.25, 0.27);

/// The square section of a drawn handle bar.
const HANDLE_BAR: Length = Length::mm(12);

/// How far a drawn handle bar reaches past each of its bolt holes.
const HANDLE_END: Length = Length::mm(16);

/// The square section of the posts that hold a drawn handle bar off the front.
const HANDLE_POST: Length = Length::mm(8);

/// A handle for each handle connection, from its bolt holes, and a leg for each leg
/// connection, under the middle of its screws. A connection whose hardware or holes are
/// missing is left out, since the engine has checked both.
fn fittings(piece: &Piece, catalog: &Catalog, place: Placement) -> Vec<Fitting> {
    let mut drawn = Vec::new();
    let mut legs: BTreeMap<String, usize> = BTreeMap::new();
    for connection in &piece.connections {
        let Some(part) = piece.part(connection.host) else {
            continue;
        };
        let holes = |kind: HoleKind| -> Vec<&Hole> {
            part.features
                .iter()
                .filter_map(|feature| match feature {
                    Feature::Hole(hole)
                        if hole.connection == connection.id && hole.kind == kind =>
                    {
                        Some(hole)
                    }
                    _ => None,
                })
                .collect()
        };
        let key = format!("jw{}_{}", piece.id.0, ascii(&part.label));
        match &connection.joint {
            Joint::Handle { handle, .. } => {
                let Some(HardwareKind::Handle(spec)) = catalog.hardware(handle).map(|h| &h.kind)
                else {
                    continue;
                };
                let bolts = holes(HoleKind::HandleBolt);
                let (Some(first), Some(last)) = (bolts.first(), bolts.last()) else {
                    continue;
                };
                // The bar runs along the line through the bolts, centered on it across.
                let along = if first.entry.x == last.entry.x {
                    Axis::Z
                } else {
                    Axis::X
                };
                let face = part.bounds.min.y - spec.projection;
                let mut low = first.entry.with(Axis::Y, face);
                let mut high = last.entry.with(Axis::Y, face + HANDLE_BAR);
                for axis in [Axis::X, Axis::Z] {
                    let (reach_low, reach_high) = if axis == along {
                        (HANDLE_END, HANDLE_END)
                    } else {
                        (HANDLE_BAR / 2, HANDLE_BAR / 2)
                    };
                    low = low.with(axis, low.get(axis) - reach_low);
                    high = high.with(axis, high.get(axis) + reach_high);
                }
                let mut shapes = vec![FittingShape::Block(block(
                    &Aabb::from_corners(low, high),
                    place,
                ))];
                // A post at each bolt, from the front's face to the back of the bar.
                let behind_bar = face + HANDLE_BAR;
                if behind_bar < part.bounds.min.y {
                    for bolt in &bolts {
                        let half = HANDLE_POST / 2;
                        let near = bolt.entry.with(Axis::Y, behind_bar);
                        let far = bolt.entry.with(Axis::Y, part.bounds.min.y);
                        let corner = |at: Vec3, by: Length| {
                            at.with(Axis::X, at.x + by).with(Axis::Z, at.z + by)
                        };
                        shapes.push(FittingShape::Block(block(
                            &Aabb::from_corners(corner(near, -half), corner(far, half)),
                            place,
                        )));
                    }
                }
                drawn.push(Fitting {
                    key: format!("{key}_handle"),
                    label: format!("{}: {} handle", piece.name, part.label),
                    color: FITTING_COLOR,
                    shapes,
                });
            }
            Joint::Leg { leg } => {
                let Some(HardwareKind::Leg(spec)) = catalog.hardware(leg).map(|h| &h.kind) else {
                    continue;
                };
                let screws = holes(HoleKind::LegScrew);
                let Some(first) = screws.first() else {
                    continue;
                };
                let count = screws.len() as i64;
                let sum = |axis: Axis| {
                    screws
                        .iter()
                        .map(|hole| hole.entry.get(axis))
                        .fold(Length::ZERO, |total, value| total + value)
                };
                let top = first.entry.z;
                let foot = Vec3::new(
                    sum(Axis::X) / count,
                    sum(Axis::Y) / count,
                    top - spec.height,
                );
                let number = legs.entry(key.clone()).or_default();
                *number += 1;
                drawn.push(Fitting {
                    key: format!("{key}_leg{number}"),
                    label: format!("{}: {} leg {number}", piece.name, part.label),
                    color: FITTING_COLOR,
                    shapes: vec![FittingShape::Cylinder {
                        base: point(foot, place),
                        axis: [0.0, 0.0, 1.0],
                        radius: mm(spec.foot_diameter) / 2.0,
                        height: mm(spec.height),
                    }],
                });
            }
            _ => {}
        }
    }
    drawn
}
/// Extends a groove past every face of the board it is flush with.
fn overcut(region: &Aabb, board: &Aabb) -> Aabb {
    let mut grown = *region;
    for axis in Axis::ALL {
        if region.min.get(axis) <= board.min.get(axis) {
            grown.min = grown.min.with(axis, grown.min.get(axis) - OVERCUT);
        }
        if region.max.get(axis) >= board.max.get(axis) {
            grown.max = grown.max.with(axis, grown.max.get(axis) + OVERCUT);
        }
    }
    grown
}

fn color(role: Role) -> (f32, f32, f32) {
    match role {
        Role::Back | Role::DrawerBottom => (0.78, 0.72, 0.62),
        Role::DrawerSide | Role::DrawerBoxFront | Role::DrawerBoxBack => (0.85, 0.83, 0.80),
        Role::Plinth => (0.55, 0.53, 0.50),
        Role::Door | Role::DrawerFront => (0.97, 0.96, 0.93),
        Role::Side | Role::Bottom | Role::Top | Role::FixedShelf | Role::AdjustableShelf => {
            (0.94, 0.93, 0.90)
        }
    }
}

fn mm(length: Length) -> f64 {
    length.um() as f64 / 1000.0
}

/// A point in millimeters, put where `place` puts it first, in exact micrometers.
fn point(v: Vec3, place: Placement) -> [f64; 3] {
    let p = place.point(v);
    [mm(p.x), mm(p.y), mm(p.z)]
}

fn block(b: &Aabb, place: Placement) -> Block {
    let placed = place.aabb(b);
    let size = placed.size();
    Block {
        origin: point(placed.min, Placement::default()),
        size: [mm(size.x), mm(size.y), mm(size.z)],
    }
}

fn unit(direction: Direction) -> [f64; 3] {
    let sign = if direction.is_positive() { 1.0 } else { -1.0 };
    match direction.axis() {
        Axis::X => [sign, 0.0, 0.0],
        Axis::Y => [0.0, sign, 0.0],
        Axis::Z => [0.0, 0.0, sign],
    }
}

/// Keeps ASCII letters and digits, and turns anything else into `_`.
fn ascii(label: &str) -> String {
    label
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() { c } else { '_' })
        .collect()
}
