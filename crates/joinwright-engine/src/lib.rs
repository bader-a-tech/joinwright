//! The command layer. Every change is applied to a copy of the project, every piece is
//! rebuilt from its template, compiled and validated, and only a fully valid result is
//! kept. A rejected change leaves the design untouched.

mod changes;

pub use changes::{Aspect, Change, ChangeKind};

use joinwright_check::{Code, Issue, Report, validate};
use joinwright_core::catalog::Catalog;
use joinwright_core::piece::{Piece, PieceId, Placement};
use joinwright_core::project::{PieceSpec, Project, SCHEMA_VERSION};
use joinwright_core::template::{Template, TemplateError};
use joinwright_joinery::{JoineryError, compile};
use joinwright_output::cutlist::{CutListError, CutListRow, cut_list};
use joinwright_output::hardware::{HardwareListError, HardwareRow, hardware_list};
use serde::Serialize;
use std::collections::BTreeSet;
use std::fmt::Write;
use thiserror::Error;

/// The most kept changes undo can step back through. Older ones are dropped.
pub const HISTORY_LIMIT: usize = 200;

/// The most pieces a project can hold.
pub const PIECE_LIMIT: usize = 200;

/// The longest piece name, in characters.
pub const NAME_LIMIT: usize = 200;

/// How many issues a rejected design lists in its message.
const SHOWN_ISSUES: usize = 10;

/// A change to the design.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Command {
    /// Adds a piece built from `template`, standing at `placement` if there is one. The
    /// engine picks its id.
    AddPiece {
        name: String,
        template: Template,
        placement: Option<Placement>,
    },
    /// Gives a piece new template parameters.
    UpdatePiece { piece: PieceId, template: Template },
    /// Gives a piece a new name.
    RenamePiece { piece: PieceId, name: String },
    /// Takes a piece out of the project.
    RemovePiece { piece: PieceId },
    /// Stands a piece where `placement` says in the room, or with `None` takes its
    /// placement away. Its parts, and so the cut and hardware lists, don't change.
    PlacePiece {
        piece: PieceId,
        placement: Option<Placement>,
    },
}

/// What a kept change did.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Applied {
    /// The revision the design is at now.
    pub revision: u64,
    /// The id given to a piece this change added.
    pub added: Option<PieceId>,
    /// Every part the change touched.
    pub changes: Vec<Change>,
    /// Issues that don't block the change.
    pub warnings: Vec<Issue>,
}

/// Why a change, undo, redo or load was refused. The design is untouched, and the
/// message says everything a client needs to put it right.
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
    #[error("every piece id has been used, so no new piece can be added")]
    TooManyPieces,
    #[error("the project would hold {count} pieces, more than the {limit} allowed")]
    PieceLimit { count: usize, limit: usize },
    #[error("a piece name can't be empty")]
    EmptyName,
    #[error("a piece name can be at most {limit} characters, this one has {length}")]
    NameTooLong { length: usize, limit: usize },
    #[error("another piece is already called {0:?}")]
    NameTaken(String),
    #[error("the saved design no longer passes its checks: {0}")]
    HistoryInvalid(String),
    #[error("piece {} {piece:?}: {error}", .id.0)]
    Template {
        id: PieceId,
        piece: String,
        error: TemplateError,
    },
    #[error("piece {} {piece:?}: {error}", .id.0)]
    Joinery {
        id: PieceId,
        piece: String,
        error: JoineryError,
    },
    #[error("{}", describe(.0))]
    Invalid(Report),
    #[error("there is nothing to undo")]
    NothingToUndo,
    #[error("there is nothing to redo")]
    NothingToRedo,
    #[error("piece {} {piece:?}: placement {problem}", .id.0)]
    BadPlacement {
        id: PieceId,
        piece: String,
        problem: String,
    },
}

impl Rejection {
    /// A stable code clients can match on, such as `UNKNOWN_PIECE`. Codes are part of
    /// the public interface: a released code is never renamed.
    pub fn code(&self) -> &'static str {
        match self {
            Rejection::UnknownPiece(_) => "UNKNOWN_PIECE",
            Rejection::CatalogMismatch { .. } => "CATALOG_MISMATCH",
            Rejection::DuplicatePieceId(_) => "DUPLICATE_PIECE_ID",
            Rejection::UnsupportedSchema { .. } => "UNSUPPORTED_SCHEMA",
            Rejection::TooManyPieces => "TOO_MANY_PIECES",
            Rejection::PieceLimit { .. } => "PIECE_LIMIT",
            Rejection::EmptyName => "EMPTY_NAME",
            Rejection::NameTooLong { .. } => "NAME_TOO_LONG",
            Rejection::NameTaken(_) => "NAME_TAKEN",
            Rejection::HistoryInvalid(_) => "HISTORY_INVALID",
            Rejection::Template { .. } => "TEMPLATE",
            Rejection::Joinery { .. } => "JOINERY",
            Rejection::Invalid(_) => "INVALID_DESIGN",
            Rejection::NothingToUndo => "NOTHING_TO_UNDO",
            Rejection::NothingToRedo => "NOTHING_TO_REDO",
            Rejection::BadPlacement { .. } => "BAD_PLACEMENT",
        }
    }
}

/// The problems in a rejected design, one per line, at most `SHOWN_ISSUES` of them.
fn describe(report: &Report) -> String {
    let count = report.issues.len();
    let plural = if count == 1 { "" } else { "s" };
    let mut text = format!("the design has {count} problem{plural}:");
    for issue in report.issues.iter().take(SHOWN_ISSUES) {
        let _ = write!(
            text,
            "\n  {} {:?} [{}]: {}",
            code_name(issue.code),
            issue.piece,
            issue.parts.join(", "),
            issue.message
        );
    }
    if count > SHOWN_ISSUES {
        let _ = write!(text, "\n  and {} more", count - SHOWN_ISSUES);
    }
    text
}

/// A code as clients see it in JSON, such as `HOLES_COLLIDE`.
fn code_name(code: Code) -> String {
    let mut name = String::new();
    for (i, c) in format!("{code:?}").chars().enumerate() {
        if c.is_ascii_uppercase() && i > 0 {
            name.push('_');
        }
        name.push(c.to_ascii_uppercase());
    }
    name
}

/// Owns the project and its compiled pieces, and keeps the undo history.
#[derive(Debug)]
pub struct Engine {
    catalog: Catalog,
    project: Project,
    pieces: Vec<Piece>,
    warnings: Vec<Issue>,
    revision: u64,
    /// The id the next added piece gets. It only grows, so an id is never reused,
    /// even after a removal or an undo.
    next_id: u64,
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
            warnings: Vec::new(),
            revision: 0,
            next_id: 0,
            undo: Vec::new(),
            redo: Vec::new(),
        }
    }

    /// The catalog every piece is built against.
    pub fn catalog(&self) -> &Catalog {
        &self.catalog
    }

    /// The current design's decisions.
    pub fn project(&self) -> &Project {
        &self.project
    }

    /// The current pieces, built and compiled. Outputs must read these, never stale copies.
    pub fn pieces(&self) -> &[Piece] {
        &self.pieces
    }

    /// Goes up by one for every kept change, undo, redo and load.
    pub fn revision(&self) -> u64 {
        self.revision
    }

    /// Applies a change, or rejects it and leaves everything as it was. A change that
    /// alters nothing returns the current state and adds nothing to the history.
    pub fn apply(&mut self, command: Command) -> Result<Applied, Rejection> {
        let mut next = self.project.clone();
        let added = edit(&mut next, command, self.next_id)?;
        if added.is_none() && next == self.project {
            return Ok(self.current());
        }
        check_project(&next)?;
        let (pieces, report) = evaluate(&next, &self.catalog)?;
        if let Some(id) = added {
            self.next_id = u64::from(id.0) + 1;
        }
        let previous = std::mem::replace(&mut self.project, next);
        remember(&mut self.undo, previous);
        self.redo.clear();
        let changes = changes::diff(&self.pieces, &pieces);
        Ok(self.replace(pieces, report, added, changes))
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
            Direction::Back => remember(&mut self.redo, current),
            Direction::Forward => remember(&mut self.undo, current),
        }
        let changes = changes::diff(&self.pieces, &pieces);
        Ok(self.replace(pieces, report, None, changes))
    }

    /// Replaces the whole design with a loaded project and clears the history. Every
    /// old part is reported removed and every new one added. A project made with a
    /// catalog version this catalog lists as compatible is kept with this catalog's
    /// version from then on.
    pub fn load(&mut self, mut project: Project) -> Result<Applied, Rejection> {
        if project.schema_version == 0 || project.schema_version > SCHEMA_VERSION {
            return Err(Rejection::UnsupportedSchema {
                found: project.schema_version,
                supported: SCHEMA_VERSION,
            });
        }
        if !self.catalog.accepts_version(&project.catalog_version) {
            return Err(Rejection::CatalogMismatch {
                project: project.catalog_version,
                loaded: self.catalog.version.clone(),
            });
        }
        project.catalog_version = self.catalog.version.clone();
        check_project(&project)?;
        let (pieces, report) = evaluate(&project, &self.catalog)?;
        self.next_id = project
            .pieces
            .iter()
            .map(|spec| u64::from(spec.id.0) + 1)
            .max()
            .unwrap_or(0);
        self.project = project;
        self.undo.clear();
        self.redo.clear();
        let changes = changes::replaced(&self.pieces, &pieces);
        Ok(self.replace(pieces, report, None, changes))
    }

    /// The cut list of the current, compiled pieces.
    pub fn cut_list(&self) -> Result<Vec<CutListRow>, CutListError> {
        cut_list(&self.pieces, &self.catalog)
    }

    /// The hardware list of the current, compiled pieces.
    pub fn hardware_list(&self) -> Result<Vec<HardwareRow>, HardwareListError> {
        hardware_list(&self.pieces, &self.catalog)
    }

    fn current(&self) -> Applied {
        Applied {
            revision: self.revision,
            added: None,
            changes: Vec::new(),
            warnings: self.warnings.clone(),
        }
    }

    fn replace(
        &mut self,
        pieces: Vec<Piece>,
        report: Report,
        added: Option<PieceId>,
        changes: Vec<Change>,
    ) -> Applied {
        self.pieces = pieces;
        self.warnings = report.issues;
        self.revision += 1;
        Applied {
            changes,
            added,
            ..self.current()
        }
    }
}

/// Which way through the history a restore goes.
#[derive(Clone, Copy)]
enum Direction {
    Back,
    Forward,
}

/// Pushes onto a history stack, dropping the oldest entry past `HISTORY_LIMIT`.
fn remember(stack: &mut Vec<Project>, project: Project) {
    stack.push(project);
    if stack.len() > HISTORY_LIMIT {
        stack.remove(0);
    }
}

fn edit(
    project: &mut Project,
    command: Command,
    next_id: u64,
) -> Result<Option<PieceId>, Rejection> {
    match command {
        Command::AddPiece {
            name,
            template,
            placement,
        } => {
            let id = PieceId(u32::try_from(next_id).map_err(|_| Rejection::TooManyPieces)?);
            project.pieces.push(PieceSpec {
                id,
                name,
                placement,
                template,
            });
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
        Command::PlacePiece { piece, placement } => {
            spec(project, piece)?.placement = placement;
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

/// The limits and rules on the project as a whole: how many pieces, unique ids, names
/// that are present, short enough and not shared, and placements within the room.
fn check_project(project: &Project) -> Result<(), Rejection> {
    let count = project.pieces.len();
    if count > PIECE_LIMIT {
        return Err(Rejection::PieceLimit {
            count,
            limit: PIECE_LIMIT,
        });
    }
    let mut ids = BTreeSet::new();
    let mut names = BTreeSet::new();
    for spec in &project.pieces {
        if !ids.insert(spec.id) {
            return Err(Rejection::DuplicatePieceId(spec.id));
        }
        if spec.name.trim().is_empty() {
            return Err(Rejection::EmptyName);
        }
        let length = spec.name.chars().count();
        if length > NAME_LIMIT {
            return Err(Rejection::NameTooLong {
                length,
                limit: NAME_LIMIT,
            });
        }
        if !names.insert(spec.name.as_str()) {
            return Err(Rejection::NameTaken(spec.name.clone()));
        }
        if let Some(problem) = spec.placement.and_then(|placement| placement.problem()) {
            return Err(Rejection::BadPlacement {
                id: spec.id,
                piece: spec.name.clone(),
                problem,
            });
        }
    }
    Ok(())
}

/// Builds, compiles and validates every piece. Any error rejects the whole project.
fn evaluate(project: &Project, catalog: &Catalog) -> Result<(Vec<Piece>, Report), Rejection> {
    let mut pieces = Vec::new();
    for spec in &project.pieces {
        let built = spec
            .template
            .build(spec.id, &spec.name, catalog)
            .map_err(|error| Rejection::Template {
                id: spec.id,
                piece: spec.name.clone(),
                error,
            })?;
        let mut compiled = compile(&built, catalog).map_err(|error| Rejection::Joinery {
            id: spec.id,
            piece: spec.name.clone(),
            error,
        })?;
        compiled.placement = spec.placement;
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
    use joinwright_check::Severity;
    use joinwright_core::connection::ConnectionId;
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
            base: None,
            fronts: None,
        })
    }

    fn compiled_bookcase(catalog: &Catalog) -> Piece {
        let built = bookcase().build(PieceId(0), "Bookcase", catalog).unwrap();
        compile(&built, catalog).unwrap()
    }

    /// Everything a failed restore must leave as it was.
    fn state(engine: &Engine) -> (Project, Vec<Piece>, u64, u64, Vec<Project>, Vec<Project>) {
        (
            engine.project.clone(),
            engine.pieces.clone(),
            engine.revision,
            engine.next_id,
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
                placement: None,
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
        let rejection = engine.undo().unwrap_err();
        assert_eq!(
            rejection.to_string(),
            "the saved design no longer passes its checks: \
             piece 0 \"Bookcase\": unknown material \"hdf-3\""
        );
        assert_eq!(state(&engine), before);
        assert_eq!(before.4.len(), 2);
        assert!(before.5.is_empty());
    }

    #[test]
    fn a_failed_redo_changes_nothing() {
        let mut engine = engine_with_a_broken_catalog(true);
        let before = state(&engine);
        assert!(matches!(engine.redo(), Err(Rejection::HistoryInvalid(_))));
        assert_eq!(state(&engine), before);
        assert_eq!((before.4.len(), before.5.len()), (1, 1));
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
                let text = Rejection::Invalid(report).to_string();
                assert!(
                    text.contains("\n  COLLISION \"Bookcase\" [F, G]: "),
                    "{text}"
                );
            }
            other => panic!("expected an invalid design, got {other:?}"),
        }
    }

    fn issue(n: usize) -> Issue {
        Issue {
            code: Code::HolesCollide,
            severity: Severity::Error,
            piece: "Hall".to_string(),
            parts: vec!["A".to_string(), "C".to_string()],
            message: format!("problem {n}"),
        }
    }

    #[test]
    fn a_rejected_design_lists_its_first_ten_problems() {
        let one = Rejection::Invalid(Report {
            issues: vec![issue(1)],
        });
        assert_eq!(
            one.to_string(),
            "the design has 1 problem:\n  HOLES_COLLIDE \"Hall\" [A, C]: problem 1"
        );

        let many = Rejection::Invalid(Report {
            issues: (1..=12).map(issue).collect(),
        });
        let text = many.to_string();
        let lines: Vec<&str> = text.lines().collect();
        assert_eq!(lines.len(), 12);
        assert_eq!(lines[0], "the design has 12 problems:");
        assert_eq!(lines[10], "  HOLES_COLLIDE \"Hall\" [A, C]: problem 10");
        assert_eq!(lines[11], "  and 2 more");
    }

    #[test]
    fn template_and_joinery_rejections_name_the_piece() {
        let template = Rejection::Template {
            id: PieceId(3),
            piece: "Hall".to_string(),
            error: TemplateError::UnknownMaterial("oak".to_string()),
        };
        assert_eq!(
            template.to_string(),
            "piece 3 \"Hall\": unknown material \"oak\""
        );
        let joinery = Rejection::Joinery {
            id: PieceId(3),
            piece: "Hall".to_string(),
            error: JoineryError::MissingPart {
                connection: ConnectionId(4),
            },
        };
        assert_eq!(
            joinery.to_string(),
            "piece 3 \"Hall\": connection 4 refers to a part that does not exist"
        );
        assert!(std::error::Error::source(&joinery).is_none());
    }

    #[test]
    fn rejection_codes_are_stable() {
        assert_eq!(Rejection::NothingToUndo.code(), "NOTHING_TO_UNDO");
        assert_eq!(Rejection::UnknownPiece(PieceId(3)).code(), "UNKNOWN_PIECE");
        assert_eq!(
            Rejection::Invalid(Report::default()).code(),
            "INVALID_DESIGN"
        );

        // Every variant, with the code it has had since release. Never rename one.
        let all = [
            (Rejection::UnknownPiece(PieceId(0)), "UNKNOWN_PIECE"),
            (
                Rejection::CatalogMismatch {
                    project: "a".to_string(),
                    loaded: "b".to_string(),
                },
                "CATALOG_MISMATCH",
            ),
            (
                Rejection::DuplicatePieceId(PieceId(0)),
                "DUPLICATE_PIECE_ID",
            ),
            (
                Rejection::UnsupportedSchema {
                    found: 9,
                    supported: 1,
                },
                "UNSUPPORTED_SCHEMA",
            ),
            (Rejection::TooManyPieces, "TOO_MANY_PIECES"),
            (
                Rejection::PieceLimit {
                    count: 201,
                    limit: 200,
                },
                "PIECE_LIMIT",
            ),
            (Rejection::EmptyName, "EMPTY_NAME"),
            (
                Rejection::NameTooLong {
                    length: 201,
                    limit: 200,
                },
                "NAME_TOO_LONG",
            ),
            (Rejection::NameTaken("Hall".to_string()), "NAME_TAKEN"),
            (
                Rejection::HistoryInvalid("x".to_string()),
                "HISTORY_INVALID",
            ),
            (
                Rejection::Template {
                    id: PieceId(0),
                    piece: "Hall".to_string(),
                    error: TemplateError::UnknownMaterial("oak".to_string()),
                },
                "TEMPLATE",
            ),
            (
                Rejection::Joinery {
                    id: PieceId(0),
                    piece: "Hall".to_string(),
                    error: JoineryError::MissingPart {
                        connection: ConnectionId(0),
                    },
                },
                "JOINERY",
            ),
            (Rejection::Invalid(Report::default()), "INVALID_DESIGN"),
            (Rejection::NothingToUndo, "NOTHING_TO_UNDO"),
            (Rejection::NothingToRedo, "NOTHING_TO_REDO"),
            (
                Rejection::BadPlacement {
                    id: PieceId(0),
                    piece: "Hall".to_string(),
                    problem: "x".to_string(),
                },
                "BAD_PLACEMENT",
            ),
        ];
        // Fails to compile when a variant is added, so it gets a line above too.
        fn listed(rejection: &Rejection) {
            match rejection {
                Rejection::UnknownPiece(_)
                | Rejection::CatalogMismatch { .. }
                | Rejection::DuplicatePieceId(_)
                | Rejection::UnsupportedSchema { .. }
                | Rejection::TooManyPieces
                | Rejection::PieceLimit { .. }
                | Rejection::EmptyName
                | Rejection::NameTooLong { .. }
                | Rejection::NameTaken(_)
                | Rejection::HistoryInvalid(_)
                | Rejection::Template { .. }
                | Rejection::Joinery { .. }
                | Rejection::Invalid(_)
                | Rejection::NothingToUndo
                | Rejection::NothingToRedo
                | Rejection::BadPlacement { .. } => {}
            }
        }
        // A new variant must be added to the list above, not only to the match.
        assert_eq!(all.len(), 16, "list every Rejection variant once");
        let mut seen = BTreeSet::new();
        for (rejection, code) in &all {
            listed(rejection);
            assert_eq!(rejection.code(), *code, "{rejection:?}");
            assert!(seen.insert(*code), "{code} is used twice");
            assert!(
                !code.is_empty()
                    && !code.starts_with('_')
                    && !code.ends_with('_')
                    && !code.contains("__")
                    && code.chars().all(|c| c.is_ascii_uppercase() || c == '_'),
                "{code} is not SCREAMING_SNAKE_CASE"
            );
        }
    }

    #[test]
    fn applied_results_serialize_for_clients() {
        let applied = Applied {
            revision: 4,
            added: Some(PieceId(1)),
            changes: vec![Change {
                piece: PieceId(1),
                label: "A".to_string(),
                kind: ChangeKind::Added,
            }],
            warnings: vec![Issue {
                code: Code::PanelExceedsSheet,
                severity: Severity::Warning,
                piece: "Wardrobe".to_string(),
                parts: vec!["A".to_string()],
                message: "part A is longer than a sheet".to_string(),
            }],
        };
        assert_eq!(
            serde_json::to_value(&applied).unwrap(),
            serde_json::json!({
                "revision": 4,
                "added": 1,
                "changes": [{ "piece": 1, "label": "A", "change": "added" }],
                "warnings": [{
                    "code": "PANEL_EXCEEDS_SHEET",
                    "severity": "warning",
                    "piece": "Wardrobe",
                    "parts": ["A"],
                    "message": "part A is longer than a sheet"
                }]
            })
        );
        let unchanged = Applied {
            added: None,
            changes: Vec::new(),
            warnings: Vec::new(),
            ..applied
        };
        assert_eq!(
            serde_json::to_value(&unchanged).unwrap(),
            serde_json::json!({ "revision": 4, "added": null, "changes": [], "warnings": [] })
        );
    }

    #[test]
    fn code_names_match_the_json_names() {
        use Code::*;
        for code in [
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
        ] {
            assert_eq!(serde_json::to_value(code).unwrap(), code_name(code));
        }
    }
}
