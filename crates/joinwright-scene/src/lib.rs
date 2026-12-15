//! A drawable picture of a Joinwright design: one block per board minus its holes and
//! grooves, in millimeters, laid out ready for FreeCAD or any other viewer.

pub mod scene;

pub use scene::{
    Block, Cut, Fitting, FittingShape, Group, OVERCUT, PIECE_GAP, PIECE_GAP_MM, Scene, Solid,
    build, layout,
};
