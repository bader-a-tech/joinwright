//! The command layer. Every change is applied to a copy of the project, every piece is
//! rebuilt from its template, compiled and validated, and only a fully valid result is
//! kept. A rejected change leaves the design untouched.

mod changes;

pub use changes::{Change, ChangeKind};

use joinwright_check::{Issue, Report, validate};
use joinwright_core::catalog::Catalog;
use joinwright_core::piece::{Piece, PieceId};
use joinwright_core::project::{PieceSpec, Project};
use joinwright_core::template::{Template, TemplateError};
use joinwright_joinery::{JoineryError, compile};
use thiserror::Error;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Command {
    AddPiece { name: String, template: Template },
    UpdatePiece { piece: PieceId, template: Template },
    RenamePiece { piece: PieceId, name: String },
    RemovePiece { piece: PieceId },
}

/// What a kept change did.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Applied {
    pub revision: u64,
    /// The id given to a piece this change added.
    pub added: Option<PieceId>,
    pub changes: Vec<Change>,
    /// Issues that don't block the change.
    pub warnings: Vec<Issue>,
}

#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum Rejection {
    #[error("there is no piece {}", .0 .0)]
    UnknownPiece(PieceId),
    #[error("the project was designed with catalog {project}, but catalog {loaded} is loaded")]
    CatalogMismatch { project: String, loaded: String },
    #[error("piece {piece:?}: {source}")]
    Template {
        piece: String,
        #[source]
        source: TemplateError,
    },
    #[error("piece {piece:?}: {source}")]
    Joinery {
        piece: String,
        #[source]
        source: JoineryError,
    },
    #[error("the design has {} problem(s)", .0.issues.len())]
    Invalid(Report),
    #[error("there is nothing to undo")]
    NothingToUndo,
    #[error("there is nothing to redo")]
    NothingToRedo,
}

#[derive(Debug)]
pub struct Engine {
    catalog: Catalog,
    project: Project,
    pieces: Vec<Piece>,
    revision: u64,
    undo: Vec<Project>,
    redo: Vec<Project>,
}

impl Engine {
    /// An engine with an empty project.
    pub fn new(catalog: Catalog) -> Engine {
        let project = Project::new(&catalog);
        Engine {
            catalog,
            project,
            pieces: Vec::new(),
            revision: 0,
            undo: Vec::new(),
            redo: Vec::new(),
        }
    }

    pub fn catalog(&self) -> &Catalog {
        &self.catalog
    }

    pub fn project(&self) -> &Project {
        &self.project
    }

    /// The current pieces, built and compiled. Outputs must read these, never stale copies.
    pub fn pieces(&self) -> &[Piece] {
        &self.pieces
    }

    /// Goes up by one for every kept change, undo and redo.
    pub fn revision(&self) -> u64 {
        self.revision
    }

    /// Applies a change, or rejects it and leaves everything as it was.
    pub fn apply(&mut self, command: Command) -> Result<Applied, Rejection> {
        let mut next = self.project.clone();
        let added = edit(&mut next, command)?;
        let (pieces, report) = evaluate(&next, &self.catalog)?;
        let previous = std::mem::replace(&mut self.project, next);
        self.undo.push(previous);
        self.redo.clear();
        Ok(self.replace(pieces, report, added))
    }

    fn replace(&mut self, pieces: Vec<Piece>, report: Report, added: Option<PieceId>) -> Applied {
        let changes = changes::diff(&self.pieces, &pieces);
        self.pieces = pieces;
        self.revision += 1;
        Applied {
            revision: self.revision,
            added,
            changes,
            warnings: report.issues,
        }
    }
}

fn edit(project: &mut Project, command: Command) -> Result<Option<PieceId>, Rejection> {
    match command {
        Command::AddPiece { name, template } => {
            let id = PieceId(project.pieces.iter().map(|p| p.id.0 + 1).max().unwrap_or(0));
            project.pieces.push(PieceSpec { id, name, template });
            Ok(Some(id))
        }
        Command::UpdatePiece { piece, template } => {
            spec(project, piece)?.template = template;
            Ok(None)
        }
        Command::RenamePiece { piece, name } => {
            spec(project, piece)?.name = name;
            Ok(None)
        }
        Command::RemovePiece { piece } => {
            let before = project.pieces.len();
            project.pieces.retain(|s| s.id != piece);
            if project.pieces.len() == before {
                return Err(Rejection::UnknownPiece(piece));
            }
            Ok(None)
        }
    }
}

fn spec(project: &mut Project, id: PieceId) -> Result<&mut PieceSpec, Rejection> {
    project
        .pieces
        .iter_mut()
        .find(|s| s.id == id)
        .ok_or(Rejection::UnknownPiece(id))
}

/// Builds, compiles and validates every piece. Any error rejects the whole project.
fn evaluate(project: &Project, catalog: &Catalog) -> Result<(Vec<Piece>, Report), Rejection> {
    let mut pieces = Vec::new();
    for spec in &project.pieces {
        let built = spec
            .template
            .build(spec.id, &spec.name, catalog)
            .map_err(|source| Rejection::Template {
                piece: spec.name.clone(),
                source,
            })?;
        let compiled = compile(&built, catalog).map_err(|source| Rejection::Joinery {
            piece: spec.name.clone(),
            source,
        })?;
        pieces.push(compiled);
    }
    let report = check(&pieces, catalog)?;
    Ok((pieces, report))
}

/// Validates compiled pieces, rejecting them if the report has any error.
fn check(pieces: &[Piece], catalog: &Catalog) -> Result<Report, Rejection> {
    let report = validate(pieces, catalog);
    if report.has_errors() {
        return Err(Rejection::Invalid(report));
    }
    Ok(report)
}

#[cfg(test)]
mod tests {
    use super::*;
    use joinwright_check::Code;
    use joinwright_core::hardware::HardwareId;
    use joinwright_core::material::{EdgeBandId, MaterialId};
    use joinwright_core::template::{BackStyle, CarcassParams, Connector, TopBottomStyle};
    use joinwright_core::units::Length;

    fn bookcase() -> Template {
        Template::Carcass(CarcassParams {
            width: Length::mm(800),
            height: Length::mm(2000),
            depth: Length::mm(300),
            material: MaterialId::new("melamine-white-18"),
            top_bottom: TopBottomStyle::BetweenSides,
            back: BackStyle::Grooved {
                material: MaterialId::new("hdf-3"),
            },
            connector: Connector::CamDowel {
                cam: HardwareId::new("cam-15"),
                dowel: HardwareId::new("dowel-8x30"),
            },
            front_edge_band: Some(EdgeBandId::new("pvc-2")),
            fixed_shelves: vec![Length::mm(1000)],
            adjustable_shelves: vec![Length::mm(400), Length::mm(1500)],
            shelf_pin: HardwareId::new("shelf-pin-5"),
        })
    }

    fn compiled_bookcase(catalog: &Catalog) -> Piece {
        let built = bookcase().build(PieceId(0), "Bookcase", catalog).unwrap();
        compile(&built, catalog).unwrap()
    }

    #[test]
    fn a_valid_design_passes_the_check() {
        let catalog = Catalog::builtin();
        let report = check(&[compiled_bookcase(&catalog)], &catalog).unwrap();
        assert!(report.issues.is_empty());
    }

    /// No design the template accepts fails validation, so the check is tested on a
    /// piece changed by hand: the fixed shelf is moved onto the adjustable shelf G.
    #[test]
    fn an_invalid_design_is_rejected_with_its_report() {
        let catalog = Catalog::builtin();
        let mut piece = compiled_bookcase(&catalog);
        let g = piece.part_by_label("G").unwrap().bounds;
        let f = piece.parts.iter_mut().find(|p| p.label == "F").unwrap();
        f.bounds = g;
        f.features.clear();
        match check(&[piece], &catalog) {
            Err(Rejection::Invalid(report)) => {
                assert!(report.has_errors());
                assert!(report.codes().contains(&Code::Collision), "{report:?}");
            }
            other => panic!("expected an invalid design, got {other:?}"),
        }
    }
}
