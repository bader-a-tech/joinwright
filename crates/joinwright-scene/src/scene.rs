//! Engine pieces turned into simple solids: a block per board, minus a cylinder per
//! hole and a block per groove. Coordinates are millimeters as `f64`, the unit FreeCAD
//! works in, converted from the engine's exact micrometers only here, at the edge.

use joinwright_core::feature::Feature;
use joinwright_core::geometry::{Aabb, Axis, Direction, Vec3};
use joinwright_core::part::{Part, Role};
use joinwright_core::piece::Piece;
use joinwright_core::units::Length;
use std::hash::{DefaultHasher, Hash, Hasher};

/// Space between pieces laid out side by side.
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
    /// What the user sees, such as "A side".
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

/// One piece of furniture.
#[derive(Debug, Clone, PartialEq)]
pub struct Group {
    /// `jw<piece id>`, a FreeCAD object name.
    pub key: String,
    /// The piece's name, such as "Bookcase".
    pub name: String,
    /// One per board, in the engine's part order.
    pub solids: Vec<Solid>,
}

impl Group {
    /// A number that changes whenever anything drawn for this piece changes: its key,
    /// name, labels, colors, boards or cuts, positions included. A viewer that stores it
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

/// Builds the scene for a design. Each piece is moved along X so the pieces stand side
/// by side, `PIECE_GAP` apart, in the order the engine keeps them. Moving is only for
/// showing them; the design itself is untouched.
///
/// The pieces must come from the engine, which has validated them: unique part labels
/// within a piece and sizes far from overflow are taken as given here.
pub fn build(pieces: &[Piece]) -> Scene {
    let mut groups = Vec::new();
    let mut next_x = Length::ZERO;
    for piece in pieces {
        let Some(bounds) = piece.bounds() else {
            continue;
        };
        let shift = next_x - bounds.min.x;
        groups.push(Group {
            key: format!("jw{}", piece.id.0),
            name: piece.name.clone(),
            solids: piece
                .parts
                .iter()
                .map(|part| solid(piece, part, shift))
                .collect(),
        });
        next_x += bounds.extent(Axis::X) + PIECE_GAP;
    }
    Scene { groups }
}

fn solid(piece: &Piece, part: &Part, shift: Length) -> Solid {
    let cuts = part
        .features
        .iter()
        .map(|feature| match feature {
            Feature::Hole(hole) => {
                let back = hole.direction.opposite();
                let start = hole.entry.moved(back, OVERCUT);
                let extra = if hole.through { OVERCUT * 2 } else { OVERCUT };
                Cut::Cylinder {
                    base: point(start, shift),
                    axis: unit(hole.direction),
                    radius: mm(hole.diameter) / 2.0,
                    height: mm(hole.depth + extra),
                }
            }
            Feature::Groove(groove) => {
                Cut::Block(block(&overcut(&groove.region, &part.bounds), shift))
            }
        })
        .collect();
    Solid {
        key: format!("jw{}_{}", piece.id.0, ascii(&part.label)),
        label: format!("{} {}", part.label, part.role.as_str().replace('_', " ")),
        role: part.role,
        material: part.material.0.clone(),
        color: color(part.role),
        block: block(&part.bounds, shift),
        cuts,
    }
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

/// A point in millimeters, moved `shift` along X first, in exact micrometers.
fn point(v: Vec3, shift: Length) -> [f64; 3] {
    [mm(v.x + shift), mm(v.y), mm(v.z)]
}

fn block(b: &Aabb, shift: Length) -> Block {
    let size = b.size();
    Block {
        origin: point(b.min, shift),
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
