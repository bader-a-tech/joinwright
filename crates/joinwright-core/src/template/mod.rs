//! Parametric templates that generate parts and connections.

mod base;
mod builder;
mod carcass;

pub use base::Base;
pub use carcass::{BackStyle, CarcassParams, Connector, MAX_SHELVES, TopBottomStyle};

use crate::catalog::Catalog;
use crate::piece::{Piece, PieceId};
use crate::units::Length;
use serde::{Deserialize, Serialize};
use thiserror::Error;

/// A parametric template that builds a piece, chosen by `template`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(tag = "template", rename_all = "snake_case")]
pub enum Template {
    /// A box of two sides, a top, a bottom, an optional back and shelves: the base of
    /// cabinets, bookcases and wardrobes.
    Carcass(CarcassParams),
}

/// What two crowded panels would share on the sides of a carcass.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Crowding {
    /// The inside face: the panels themselves, pin holes or cam housings.
    Faces,
    /// Holes drilled inside the sides for the fittings.
    Fittings,
}

impl std::fmt::Display for Crowding {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Crowding::Faces => "panel faces",
            Crowding::Fittings => "fittings",
        })
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum TemplateError {
    #[error("unknown material {0:?}")]
    UnknownMaterial(String),
    #[error("unknown edge band {0:?}")]
    UnknownEdgeBand(String),
    #[error("unknown hardware {0:?}")]
    UnknownHardware(String),
    #[error("hardware {id:?} is not a {expected}")]
    WrongHardwareKind { id: String, expected: &'static str },
    #[error("{dimension} must be at least {min} mm, got {actual} mm")]
    TooSmall {
        dimension: &'static str,
        min: Length,
        actual: Length,
    },
    #[error("{dimension} must be at most {max} mm, got {actual} mm")]
    TooLarge {
        dimension: &'static str,
        max: Length,
        actual: Length,
    },
    #[error("a carcass can have at most {max} {kind} shelves, got {count}")]
    TooManyShelves {
        /// "fixed" or "adjustable".
        kind: &'static str,
        max: usize,
        count: usize,
    },
    #[error("fixed shelf {index} at {height} mm must sit between {low} and {high} mm")]
    ShelfOutsideOpening {
        index: usize,
        height: Length,
        low: Length,
        high: Length,
    },
    #[error(
        "adjustable shelf {index} at {requested} mm must sit between {low} and {high} mm once snapped to the pin grid"
    )]
    AdjustableShelfOutsideOpening {
        index: usize,
        requested: Length,
        low: Length,
        high: Length,
    },
    #[error("two adjustable shelves snap to the same pin row at {row} mm")]
    AdjustableShelvesShareRow { row: Length },
    #[error(
        "{first} and {second} are too close: on the sides, their {kind} would overlap between {from} and {to} mm; the nearest height clear of {first} for {second} is {clear_at} mm"
    )]
    ShelvesTooClose {
        first: String,
        second: String,
        kind: Crowding,
        from: Length,
        to: Length,
        /// The nearest underside height for `second` that clears `first`. It does not
        /// look at other panels or the pin grid.
        clear_at: Length,
    },
    #[error(
        "{covered} has cam housings in its face at {face} mm, and {by} comes within {needed} mm of that face, too close to fit the cams"
    )]
    HousingsCovered {
        covered: String,
        by: String,
        face: Length,
        needed: Length,
    },
    #[error(
        "a board {thickness} mm thick is too thin for a {groove} mm back groove; it needs at least {required} mm"
    )]
    TooThinForGroove {
        thickness: Length,
        groove: Length,
        required: Length,
    },
    #[error("a board {thickness} mm thick does not suit {hardware:?}: {reason}")]
    BoardDoesNotFit {
        hardware: String,
        thickness: Length,
        reason: String,
    },
    #[error("screw {screw:?} is {length} mm long, too short to fix a back {thickness} mm thick")]
    ScrewTooShortForBack {
        screw: String,
        length: Length,
        thickness: Length,
    },
    #[error(
        "a plinth stands between sides that run down to the floor; set top_bottom to \"between_sides\" or use legs"
    )]
    PlinthNeedsSidesToFloor,
    #[error(
        "a plinth {height} mm high is too low to stand on and hold its connectors; make it at least {min} mm"
    )]
    PlinthTooLow { height: Length, min: Length },
    #[error(
        "a plinth {height} mm high leaves only {inside} mm inside the carcass, less than 100; make it at most {max} mm or the carcass taller"
    )]
    PlinthTooTall {
        height: Length,
        max: Length,
        inside: Length,
    },
}

impl Template {
    pub fn build(
        &self,
        id: PieceId,
        name: &str,
        catalog: &Catalog,
    ) -> Result<Piece, TemplateError> {
        match self {
            Template::Carcass(params) => carcass::build(params, id, name, catalog),
        }
    }
}
