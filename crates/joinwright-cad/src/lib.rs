//! What an agent can do in FreeCAD, written once as the [`Cad`] trait. The FreeCAD
//! add-on implements it with FreeCAD's own API, [`fake::FakeCad`] implements it in
//! memory for tests, and the MCP tools are written against the trait alone.
//!
//! FreeCAD's API may only be used from its main thread, so the server never holds a
//! `Cad` itself. It holds a [`CadHandle`] and sends each piece of work as a job that
//! FreeCAD's main thread runs from a [`JobQueue`].
//!
//! Lengths are millimeters and angles degrees, as `f64`, which is what FreeCAD uses.
//! The furniture engine keeps its exact lengths; they become millimeters only in the
//! scene it hands to [`Cad::set_furniture`].

pub mod fake;
pub mod jobs;

pub use jobs::{CadHandle, JobQueue};

use joinwright_scene::Scene;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::panic::{AssertUnwindSafe, catch_unwind, resume_unwind};

/// A point or a direction, in millimeters.
#[derive(Debug, Clone, Copy, PartialEq, Default, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Vector {
    /// Millimeters along X.
    pub x: f64,
    /// Millimeters along Y.
    pub y: f64,
    /// Millimeters along Z, which points up.
    pub z: f64,
}

impl Vector {
    pub const fn new(x: f64, y: f64, z: f64) -> Vector {
        Vector { x, y, z }
    }
}

/// A turn about an axis through the object's origin.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Rotation {
    /// The direction of the axis to turn about, such as {"x": 0, "y": 0, "z": 1} for
    /// the vertical axis. Any length but zero.
    pub axis: Vector,
    /// Degrees, counterclockwise looking down the axis toward the origin.
    pub angle: f64,
}

impl Default for Rotation {
    /// No turn at all.
    fn default() -> Rotation {
        Rotation {
            axis: Vector::new(0.0, 0.0, 1.0),
            angle: 0.0,
        }
    }
}

/// Where an object is and how it is turned.
#[derive(Debug, Clone, Copy, PartialEq, Default, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Placement {
    /// Where the object's origin goes, in millimeters.
    pub position: Vector,
    /// How the object is turned about its origin. Leave it out for no turn.
    #[serde(default)]
    pub rotation: Rotation,
}

/// An axis-aligned box around a shape, in millimeters.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct BoundBox {
    /// The lowest corner.
    pub min: Vector,
    /// The highest corner.
    pub max: Vector,
}

impl BoundBox {
    /// The extent along X, Y and Z.
    pub fn size(&self) -> Vector {
        Vector::new(
            self.max.x - self.min.x,
            self.max.y - self.min.y,
            self.max.z - self.min.z,
        )
    }
}

/// An open FreeCAD document.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct DocumentInfo {
    /// The name other tools take as `document`. FreeCAD makes it unique, so it can
    /// differ from the name asked for.
    pub name: String,
    /// The name the user sees in FreeCAD.
    pub label: String,
    /// The file it was opened from or last saved to, or null if it was never saved.
    pub file: Option<String>,
    /// Whether it has changes that are not saved.
    pub modified: bool,
    /// How many objects it holds.
    pub objects: usize,
}

/// One object in a document.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct ObjectInfo {
    /// The object's name, unique in its document, which other tools take. It never
    /// changes.
    pub name: String,
    /// The name the user sees in FreeCAD's tree. The user can change it.
    pub label: String,
    /// FreeCAD's type, such as "Part::Box", "Part::Cut" or "App::DocumentObjectGroup".
    pub type_id: String,
    /// The name of the group it is in, or null at the top of the tree.
    pub parent: Option<String>,
    /// Whether it is shown in the 3D view. FreeCAD hides the inputs of a boolean or a
    /// fillet once they are used.
    pub visible: bool,
    /// The box around its shape in millimeters, or null if it has no shape (a group).
    pub bounds: Option<BoundBox>,
}

/// One object in full.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct ObjectDetail {
    #[serde(flatten)]
    pub info: ObjectInfo,
    /// Where it is and how it is turned, or null if it has no placement.
    pub placement: Option<Placement>,
    /// The volume of its shape in cubic millimeters, or null if it has no solid shape.
    pub volume: Option<f64>,
    /// The surface area of its shape in square millimeters, or null if it has no shape.
    pub area: Option<f64>,
    /// Its properties by name, such as "Length" or "Placement".
    pub properties: BTreeMap<String, PropertyValue>,
}

/// A property's value, with its type.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "type", content = "value", rename_all = "snake_case")]
pub enum PropertyValue {
    /// A plain number.
    Number(f64),
    /// A length in millimeters.
    Length(f64),
    /// An angle in degrees.
    Angle(f64),
    /// A whole number.
    Integer(i64),
    /// Text.
    Text(String),
    /// True or false.
    Bool(bool),
    /// A point or direction in millimeters.
    Vector(Vector),
    /// Red, green and blue, each from 0 to 1.
    Color([f64; 3]),
    /// A position and turn.
    Placement(Placement),
    /// Any other kind of property, in FreeCAD's own text form. It can be read but not
    /// set.
    Other(String),
}

/// A parametric solid FreeCAD can make. Its origin is a corner for a box and the
/// center of the base for the others.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum ShapeSpec {
    /// A box from its origin corner along +X, +Y and +Z.
    Box {
        /// Millimeters along X.
        length: f64,
        /// Millimeters along Y.
        width: f64,
        /// Millimeters along Z.
        height: f64,
    },
    /// A cylinder standing on its origin, along +Z.
    Cylinder {
        /// Millimeters.
        radius: f64,
        /// Millimeters along Z.
        height: f64,
    },
    /// A sphere around its origin.
    Sphere {
        /// Millimeters.
        radius: f64,
    },
    /// A cone or truncated cone standing on its origin, along +Z.
    Cone {
        /// The radius at the bottom, in millimeters. Zero makes a point.
        radius1: f64,
        /// The radius at the top, in millimeters. Zero makes a point.
        radius2: f64,
        /// Millimeters along Z.
        height: f64,
    },
    /// A ring around the Z axis through its origin.
    Torus {
        /// From the center to the middle of the ring, in millimeters.
        radius1: f64,
        /// The radius of the ring's tube, in millimeters.
        radius2: f64,
    },
}

/// A plane a flat outline is drawn on.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum Plane {
    /// Points are (x, y); the outline is extruded up along +Z.
    Xy,
    /// Points are (x, z); the outline is extruded along +Y.
    Xz,
    /// Points are (y, z); the outline is extruded along +X.
    Yz,
}

/// How a boolean combines shapes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum BooleanOp {
    /// The base with the tools taken away.
    Cut,
    /// Everything together as one shape.
    Fuse,
    /// Only what all the shapes share.
    Common,
}

/// A file format to export to.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum ExportFormat {
    /// STEP (.step, .stp): exact solids for other CAD programs.
    Step,
    /// IGES (.iges, .igs): exact surfaces for older CAD programs.
    Iges,
    /// STL (.stl): a triangle mesh for 3D printing.
    Stl,
    /// OBJ (.obj): a triangle mesh for viewers and renderers.
    Obj,
    /// BREP (.brep): OpenCascade's own exact format.
    Brep,
}

/// A direction to look at the model from.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum ViewDirection {
    /// From the front, right and above at once.
    Isometric,
    /// Looking along +Y.
    Front,
    /// Looking along -Y.
    Back,
    /// Looking down along -Z.
    Top,
    /// Looking up along +Z.
    Bottom,
    /// Looking along +X.
    Left,
    /// Looking along -X.
    Right,
}

/// A measurement of one object, or between two.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Measurement {
    /// How big one object is.
    Size {
        /// The box around it, in millimeters.
        bounds: BoundBox,
        /// Its extent along X, Y and Z, in millimeters.
        size: Vector,
        /// Cubic millimeters, or null if it is not a solid.
        volume: Option<f64>,
        /// Square millimeters.
        area: Option<f64>,
    },
    /// The shortest distance between two objects.
    Distance {
        /// Millimeters; zero when they touch or overlap.
        distance: f64,
        /// The nearest point on the first object.
        from: Vector,
        /// The nearest point on the second object.
        to: Vector,
    },
}

/// A file written by an export.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct ExportInfo {
    /// The file written.
    pub path: String,
    /// Its format.
    pub format: ExportFormat,
    /// The names of the objects in it.
    pub objects: Vec<String>,
}

/// What drawing a furniture design did.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, JsonSchema)]
pub struct DrawReport {
    /// Pieces of furniture drawn.
    pub pieces: usize,
    /// Boards drawn.
    pub boards: usize,
    /// Handles and legs drawn.
    pub fittings: usize,
    /// Pieces left as they were because nothing about them changed.
    pub kept: usize,
}

/// Why something couldn't be done in FreeCAD.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct CadError {
    pub kind: CadErrorKind,
    /// What went wrong, for the agent to read.
    pub message: String,
}

/// The kinds of [`CadError`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum CadErrorKind {
    /// No open document has the name given.
    NoDocument,
    /// The document has no object with the name given.
    NoObject,
    /// An argument is out of range or malformed.
    InvalidArgument,
    /// The request is well formed but can't be done, such as undo with nothing to undo
    /// or a boolean of shapes that don't overlap.
    NotPossible,
    /// It needs FreeCAD's window, and FreeCAD is running without one.
    NoGui,
    /// It is turned off, such as running Python without `JOINWRIGHT_ALLOW_PYTHON=1`.
    Disabled,
    /// FreeCAD failed while doing it, or is too busy to do it.
    Failed,
    /// The user is in the middle of an edit in FreeCAD, such as a task dialog, so a
    /// change now would get mixed into theirs.
    UserEditing,
}

impl CadError {
    pub fn new(kind: CadErrorKind, message: impl Into<String>) -> CadError {
        CadError {
            kind,
            message: message.into(),
        }
    }

    /// The user is in the middle of an edit in `doc`.
    pub fn user_editing(doc: &str) -> CadError {
        CadError::new(
            CadErrorKind::UserEditing,
            format!(
                "the user is in the middle of an edit in FreeCAD (document {doc:?}), so nothing was changed; ask them to finish or cancel it, then try again"
            ),
        )
    }

    /// The step `undo` or `redo` would take in `doc` is the user's own, called `title`.
    pub fn not_ours(doc: &str, verb: &str, title: &str) -> CadError {
        CadError::not_possible(format!(
            "the next step to {verb} in document {doc:?} is the user's own edit ({title:?}), not one you made, so I left it; ask the user if it should be taken back"
        ))
    }

    /// No open document called `doc`.
    pub fn no_document(doc: &str) -> CadError {
        CadError::new(
            CadErrorKind::NoDocument,
            format!("there is no open document called {doc:?}"),
        )
    }

    /// No object called `name` in `doc`.
    pub fn no_object(doc: &str, name: &str) -> CadError {
        CadError::new(
            CadErrorKind::NoObject,
            format!("document {doc:?} has no object called {name:?}"),
        )
    }

    pub fn invalid(message: impl Into<String>) -> CadError {
        CadError::new(CadErrorKind::InvalidArgument, message)
    }

    pub fn not_possible(message: impl Into<String>) -> CadError {
        CadError::new(CadErrorKind::NotPossible, message)
    }

    pub fn failed(message: impl Into<String>) -> CadError {
        CadError::new(CadErrorKind::Failed, message)
    }
}

impl std::fmt::Display for CadError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.message)
    }
}

impl std::error::Error for CadError {}

/// How the title of every undo step Joinwright makes begins, so its own steps can be
/// told from the user's.
pub const OUR_CHANGES: &str = "Joinwright: ";

/// Whether an undo step called `title` is one Joinwright made.
pub fn ours(title: &str) -> bool {
    title.starts_with(OUR_CHANGES)
}

/// Everything the tools can ask of FreeCAD. Every method runs on FreeCAD's main
/// thread, one at a time, so none of them need to be thread safe. `doc` is always a
/// document's name, never its label.
///
/// The trait is object safe: jobs get a `&mut dyn Cad`, so one tool works against the
/// real FreeCAD and the fake alike. Methods that change a document must run inside a
/// transaction; [`CadExt::transaction`] opens one, and commits it or rolls it back.
pub trait Cad {
    /// Every open document.
    fn documents(&mut self) -> Result<Vec<DocumentInfo>, CadError>;
    /// Makes an empty document. FreeCAD makes `name` a unique identifier, so the name
    /// returned can differ; `name` becomes the label as given.
    fn new_document(&mut self, name: &str) -> Result<DocumentInfo, CadError>;
    /// Opens a FreeCAD file, or returns the document if that file is already open.
    fn open_document(&mut self, path: &str) -> Result<DocumentInfo, CadError>;
    /// Saves to `path`, or with `None` to the file the document came from.
    fn save_document(&mut self, doc: &str, path: Option<&str>) -> Result<DocumentInfo, CadError>;
    /// Closes a document, dropping changes that are not saved.
    fn close_document(&mut self, doc: &str) -> Result<(), CadError>;

    /// Every object in a document, in the document's order.
    fn objects(&mut self, doc: &str) -> Result<Vec<ObjectInfo>, CadError>;
    /// One object in full.
    fn object(&mut self, doc: &str, name: &str) -> Result<ObjectDetail, CadError>;

    /// Starts a transaction: the changes until [`Cad::commit_transaction`] are one undo
    /// step called `title`. Only one is open at a time per document. Refused with
    /// [`CadErrorKind::UserEditing`] while the user is in the middle of an edit.
    fn open_transaction(&mut self, doc: &str, title: &str) -> Result<(), CadError>;
    /// Ends the open transaction and keeps its changes as one undo step. A transaction
    /// that changed nothing leaves no undo step.
    fn commit_transaction(&mut self, doc: &str) -> Result<(), CadError>;
    /// Ends the open transaction and takes back every change made in it.
    fn abort_transaction(&mut self, doc: &str) -> Result<(), CadError>;

    /// Makes a parametric solid, labelled `label` (or FreeCAD's default) and placed at
    /// `placement` (or the origin).
    fn create_shape(
        &mut self,
        doc: &str,
        spec: &ShapeSpec,
        label: Option<&str>,
        placement: Option<&Placement>,
    ) -> Result<ObjectInfo, CadError>;
    /// Extrudes a closed outline of at least three points on `plane` by `height`
    /// millimeters into a solid. The last point joins back to the first.
    fn extrude_profile(
        &mut self,
        doc: &str,
        points: &[[f64; 2]],
        plane: Plane,
        height: f64,
        label: Option<&str>,
    ) -> Result<ObjectInfo, CadError>;
    /// Combines `base` with `tools` into a new parametric object, and hides the inputs.
    fn boolean(
        &mut self,
        doc: &str,
        op: BooleanOp,
        base: &str,
        tools: &[String],
        label: Option<&str>,
    ) -> Result<ObjectInfo, CadError>;
    /// Rounds (or with `chamfer`, bevels) edges of `object` into a new object, and hides
    /// the original. `edges` are FreeCAD's edge numbers, from 1; `None` means all.
    fn fillet(
        &mut self,
        doc: &str,
        object: &str,
        edges: Option<&[u32]>,
        radius: f64,
        chamfer: bool,
    ) -> Result<ObjectInfo, CadError>;
    /// Moves and turns an object.
    fn set_placement(
        &mut self,
        doc: &str,
        object: &str,
        placement: &Placement,
    ) -> Result<ObjectInfo, CadError>;
    /// Sets one property that already exists on the object.
    fn set_property(
        &mut self,
        doc: &str,
        object: &str,
        property: &str,
        value: &PropertyValue,
    ) -> Result<ObjectDetail, CadError>;
    /// Removes objects. Every name must exist, or nothing is removed.
    fn delete_objects(&mut self, doc: &str, names: &[String]) -> Result<(), CadError>;

    /// The size of `a`, or with `b` the shortest distance from `a` to `b`.
    fn measure(&mut self, doc: &str, a: &str, b: Option<&str>) -> Result<Measurement, CadError>;
    /// Writes `objects` (or every visible shape) to the file at `path`.
    fn export(
        &mut self,
        doc: &str,
        objects: Option<&[String]>,
        format: ExportFormat,
        path: &str,
    ) -> Result<ExportInfo, CadError>;
    /// A PNG picture of the document's 3D view from `direction`, fitted to the model.
    /// Needs FreeCAD's window.
    fn view_image(
        &mut self,
        doc: &str,
        direction: ViewDirection,
        width: u32,
        height: u32,
    ) -> Result<Vec<u8>, CadError>;

    /// Takes back the last undo step. Refused unless that step is one of Joinwright's
    /// (its title starts with [`OUR_CHANGES`]), so an agent never undoes the user's own
    /// edit, and refused while the user is in the middle of an edit.
    fn undo(&mut self, doc: &str) -> Result<(), CadError>;
    /// Does again the last undo step taken back, on the same terms as [`Cad::undo`].
    fn redo(&mut self, doc: &str) -> Result<(), CadError>;
    /// Rebuilds every object that needs it.
    fn recompute(&mut self, doc: &str) -> Result<(), CadError>;
    /// Runs Python inside FreeCAD and returns what it printed.
    fn run_python(&mut self, code: &str) -> Result<String, CadError>;

    /// The furniture design stored in the document, as the project JSON last given to
    /// [`Cad::set_furniture`], or `None` if it has none.
    fn furniture_design(&mut self, doc: &str) -> Result<Option<String>, CadError>;
    /// Stores the furniture design in the document and redraws its boards from
    /// `scene`, replacing the boards drawn before. Objects that are not Joinwright's
    /// are never touched.
    fn set_furniture(
        &mut self,
        doc: &str,
        project_json: &str,
        scene: &Scene,
    ) -> Result<DrawReport, CadError>;
}

/// Helpers on top of [`Cad`], for any implementation and for `dyn Cad`.
pub trait CadExt: Cad {
    /// Runs `change` inside one transaction on `doc`, so all it does is one undo step.
    /// The transaction is committed if `change` returns `Ok`, and rolled back if it
    /// returns `Err`, panics, or can't be committed; a panic then carries on unwinding.
    ///
    /// If the rollback fails too, the change may be half in the document with no undo
    /// step, so the error says both what went wrong and to check the document and use
    /// undo. After a panic, that goes into the panic's message, which the job queue
    /// reports.
    fn transaction<T>(
        &mut self,
        doc: &str,
        title: &str,
        change: impl FnOnce(&mut Self) -> Result<T, CadError>,
    ) -> Result<T, CadError> {
        self.open_transaction(doc, &format!("{OUR_CHANGES}{title}"))?;
        match catch_unwind(AssertUnwindSafe(|| change(&mut *self))) {
            Ok(Ok(value)) => match self.commit_transaction(doc) {
                Ok(()) => Ok(value),
                Err(commit) => Err(match self.abort_transaction(doc) {
                    Ok(()) => {
                        CadError::new(commit.kind, format!("{commit}; the change was rolled back"))
                    }
                    Err(abort) => not_rolled_back(&commit, &abort),
                }),
            },
            Ok(Err(error)) => match self.abort_transaction(doc) {
                Ok(()) => Err(error),
                Err(abort) => Err(not_rolled_back(&error, &abort)),
            },
            Err(panic) => match self.abort_transaction(doc) {
                Ok(()) => resume_unwind(panic),
                Err(abort) => {
                    let detail = panic
                        .downcast_ref::<&str>()
                        .map(|s| s.to_string())
                        .or_else(|| panic.downcast_ref::<String>().cloned())
                        .unwrap_or_else(|| "a panic".to_string());
                    resume_unwind(Box::new(not_rolled_back(&detail, &abort).message))
                }
            },
        }
    }
}

/// What went wrong, and that the rollback after it failed too.
fn not_rolled_back(what: &impl std::fmt::Display, abort: &CadError) -> CadError {
    CadError::failed(format!(
        "{what}, and then FreeCAD couldn't roll back the change; check the document and use undo ({abort})"
    ))
}

impl<C: Cad + ?Sized> CadExt for C {}
