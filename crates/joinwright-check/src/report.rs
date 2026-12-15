//! What validation finds: issues with stable codes an AI client can act on.

use joinwright_core::piece::Piece;
use serde::Serialize;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Severity {
    Error,
    Warning,
}

/// Stable issue codes. Never rename one: clients match on them.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum Code {
    PartSize,
    DuplicateId,
    DuplicateLabel,
    MissingPart,
    SelfConnection,
    BandOnFace,
    UnknownMaterial,
    ThicknessMismatch,
    ThicknessAxis,
    GrainAxis,
    CutList,
    PanelExceedsSheet,
    Unconnected,
    Collision,
    HolesCollide,
    HolesMeet,
    FeatureOutOfRange,
    SinglePartJoint,
    ShelfSag,
    DoorTooWide,
    DrawerTooWide,
    PiecesOverlap,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Issue {
    pub code: Code,
    pub severity: Severity,
    /// The name of the piece the issue is in.
    pub piece: String,
    /// The labels of the parts involved, if any.
    pub parts: Vec<String>,
    pub message: String,
}

impl Issue {
    pub(crate) fn error(code: Code, piece: &Piece, parts: &[&str], message: String) -> Issue {
        Issue {
            code,
            severity: Severity::Error,
            piece: piece.name.clone(),
            parts: parts.iter().map(|label| label.to_string()).collect(),
            message,
        }
    }

    pub(crate) fn warning(code: Code, piece: &Piece, parts: &[&str], message: String) -> Issue {
        Issue {
            severity: Severity::Warning,
            ..Issue::error(code, piece, parts, message)
        }
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
pub struct Report {
    pub issues: Vec<Issue>,
}

impl Report {
    pub fn has_errors(&self) -> bool {
        self.issues
            .iter()
            .any(|issue| issue.severity == Severity::Error)
    }

    /// The distinct codes in the report, sorted.
    pub fn codes(&self) -> Vec<Code> {
        let mut codes: Vec<Code> = self.issues.iter().map(|issue| issue.code).collect();
        codes.sort();
        codes.dedup();
        codes
    }
}
