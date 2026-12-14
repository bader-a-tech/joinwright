//! The command layer. Every change is applied to a copy of the project, every piece is
//! rebuilt from its template, compiled and validated, and only a fully valid result is
//! kept. A rejected change leaves the design untouched.

mod changes;

pub use changes::{Change, ChangeKind};

use joinwright_check::{Issue, Report, validate};
use joinwright_core::catalog::Catalog;
use joinwright_core::piece::{Piece, PieceId};
use joinwright_core::project::{PieceSpec, Project, SCHEMA_VERSION};
use joinwright_core::template::{Template, TemplateError};
use joinwright_joinery::{JoineryError, compile};
use joinwright_output::cutlist::{CutListError, CutListRow, cut_list};
use joinwright_output::hardware::{HardwareListError, HardwareRow, hardware_list};
use std::collections::BTreeSet;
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
    #[error("two pieces share id {}", .0 .0)]
    DuplicatePieceId(PieceId),
    #[error("project schema {found} is not one this build supports (1 to {supported})")]
    UnsupportedSchema { found: u32, supported: u32 },
    #[error("the saved design no longer passes its checks: {0}")]
    HistoryInvalid(String),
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

    /// Steps back to the design before the last kept change.
    pub fn undo(&mut self) -> Result<Applied, Rejection> {
        let previous = self.undo.pop().ok_or(Rejection::NothingToUndo)?;
        self.restore(previous, Direction::Back)
    }

    /// Steps forward again after an undo.
    pub fn redo(&mut self) -> Result<Applied, Rejection> {
        let next = self.redo.pop().ok_or(Rejection::NothingToRedo)?;
        self.restore(next, Direction::Forward)
    }

    /// Makes a project from the history current. It was valid when it was kept, so a
    /// failure here is a bug; the entry goes back on its stack and nothing changes.
    fn restore(&mut self, project: Project, direction: Direction) -> Result<Applied, Rejection> {
        let (pieces, report) = match evaluate(&project, &self.catalog) {
            Ok(result) => result,
            Err(rejection) => {
                match direction {
                    Direction::Back => self.undo.push(project),
                    Direction::Forward => self.redo.push(project),
                }
                return Err(Rejection::HistoryInvalid(rejection.to_string()));
            }
        };
        let current = std::mem::replace(&mut self.project, project);
        match direction {
            Direction::Back => self.redo.push(current),
            Direction::Forward => self.undo.push(current),
        }
        Ok(self.replace(pieces, report, None))
    }

    /// Replaces the whole design with a loaded project and clears the history.
    pub fn load(&mut self, project: Project) -> Result<Applied, Rejection> {
        if project.schema_version == 0 || project.schema_version > SCHEMA_VERSION {
            return Err(Rejection::UnsupportedSchema {
                found: project.schema_version,
                supported: SCHEMA_VERSION,
            });
        }
        if project.catalog_version != self.catalog.version {
            return Err(Rejection::CatalogMismatch {
                project: project.catalog_version,
                loaded: self.catalog.version.clone(),
            });
        }
        let mut seen = BTreeSet::new();
        if let Some(spec) = project.pieces.iter().find(|spec| !seen.insert(spec.id)) {
            return Err(Rejection::DuplicatePieceId(spec.id));
        }
        let (pieces, report) = evaluate(&project, &self.catalog)?;
        self.project = project;
        self.undo.clear();
        self.redo.clear();
        Ok(self.replace(pieces, report, None))
    }

    /// The cut list of the current, compiled pieces.
    pub fn cut_list(&self) -> Result<Vec<CutListRow>, CutListError> {
        cut_list(&self.pieces, &self.catalog)
    }

    /// The hardware list of the current, compiled pieces.
    pub fn hardware_list(&self) -> Result<Vec<HardwareRow>, HardwareListError> {
        hardware_list(&self.pieces, &self.catalog)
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

/// Which way through the history a restore goes.
#[derive(Clone, Copy)]
enum Direction {
    Back,
    Forward,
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

    /// Everything a failed restore must leave as it was.
    fn state(engine: &Engine) -> (Project, Vec<Piece>, u64, Vec<Project>, Vec<Project>) {
        (
            engine.project.clone(),
            engine.pieces.clone(),
            engine.revision,
            engine.undo.clone(),
            engine.redo.clone(),
        )
    }

    /// A bookcase, then the same bookcase widened, with the back's material then
    /// taken out of the catalog so no saved design builds any more.
    fn engine_with_a_broken_catalog(undo_once: bool) -> Engine {
        let mut engine = Engine::new(Catalog::builtin());
        engine
            .apply(Command::AddPiece {
                name: "Bookcase".to_string(),
                template: bookcase(),
            })
            .unwrap();
        let Template::Carcass(mut params) = bookcase();
        params.width = Length::mm(900);
        engine
            .apply(Command::UpdatePiece {
                piece: PieceId(0),
                template: Template::Carcass(params),
            })
            .unwrap();
        if undo_once {
            engine.undo().unwrap();
        }
        engine.catalog.materials.retain(|m| m.id.0 != "hdf-3");
        engine
    }

    #[test]
    fn a_failed_undo_changes_nothing() {
        let mut engine = engine_with_a_broken_catalog(false);
        let before = state(&engine);
        assert!(matches!(engine.undo(), Err(Rejection::HistoryInvalid(_))));
        assert_eq!(state(&engine), before);
        assert_eq!(before.3.len(), 2);
        assert!(before.4.is_empty());
    }

    #[test]
    fn a_failed_redo_changes_nothing() {
        let mut engine = engine_with_a_broken_catalog(true);
        let before = state(&engine);
        assert!(matches!(engine.redo(), Err(Rejection::HistoryInvalid(_))));
        assert_eq!(state(&engine), before);
        assert_eq!((before.3.len(), before.4.len()), (1, 1));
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
