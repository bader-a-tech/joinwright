//! The real FreeCAD, as a [`Cad`]: every method calls FreeCAD's Python API on FreeCAD's
//! main thread, where the job queue runs it.
//!
//! Lengths are millimeters and angles degrees, as in FreeCAD's Python API, except
//! `Rotation.Angle`, which FreeCAD gives in radians and I turn into degrees.

use crate::draw;
use joinwright_cad::{
    BooleanOp, BoundBox, Cad, CadError, CadErrorKind, DocumentInfo, DrawReport, ExportFormat,
    ExportInfo, Measurement, ObjectDetail, ObjectInfo, Placement, Plane, PropertyValue, Rotation,
    ShapeSpec, Vector, ViewDirection, ours,
};
use joinwright_scene::Scene;
use pyo3::prelude::*;
use pyo3::types::{PyDict, PyString};
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::path::Path;

/// The property on the Joinwright group that holds the furniture design.
const DESIGN_PROPERTY: &str = "JoinwrightProject";
/// The name and label of that group.
const ROOT: &str = "Joinwright";
/// Marks a hidden object I made only as part of another one.
const HELPER_PROPERTY: &str = "JoinwrightHelper";

/// FreeCAD itself, reached through its Python API.
pub struct FreeCad {
    /// Whether `run_python` may run code. The server only offers the tool when the user
    /// allowed it; this refuses it again, in case it is ever called anyway.
    allow_python: bool,
    /// Documents changed since they were opened, made or saved. FreeCAD's window keeps
    /// this for each document, but headless FreeCAD doesn't, so I keep it too.
    changed: HashSet<String>,
    /// Documents with a transaction I opened and haven't ended, each with the objects
    /// that were already invalid when it began. A change may not break any other.
    open: HashMap<String, BTreeSet<String>>,
}

impl FreeCad {
    pub fn new(allow_python: bool) -> FreeCad {
        FreeCad {
            allow_python,
            changed: HashSet::new(),
            open: HashMap::new(),
        }
    }

    /// The document `name`, which must be open. Reading it changes nothing in it.
    fn document<'py>(&self, py: Python<'py>, name: &str) -> Result<Bound<'py, PyAny>, CadError> {
        let documents = app(py)?.call_method0("listDocuments").or_fail()?;
        documents
            .get_item(name)
            .map_err(|_| CadError::no_document(name))
    }

    /// The document `name`, for a change: it must have a transaction open, so the
    /// change is one undo step.
    fn changing<'py>(&self, py: Python<'py>, name: &str) -> Result<Bound<'py, PyAny>, CadError> {
        let doc = self.document(py, name)?;
        if !self.open.contains_key(name) {
            return Err(CadError::failed(format!(
                "document {name:?} was changed outside a transaction; this is a bug in the tool"
            )));
        }
        Ok(doc)
    }

    fn info(&self, py: Python<'_>, doc: &Bound<'_, PyAny>) -> Result<DocumentInfo, CadError> {
        let name: String = doc.getattr("Name").or_fail()?.extract().or_fail()?;
        let file: String = doc.getattr("FileName").or_fail()?.extract().or_fail()?;
        let objects = doc.getattr("Objects").or_fail()?.len().or_fail()?;
        // The window's own flag, when there is a window; it also sees the user's edits.
        let modified = gui_document(py, &name)
            .and_then(|gui| gui.getattr("Modified").ok()?.extract::<bool>().ok())
            .unwrap_or_else(|| self.changed.contains(&name));
        Ok(DocumentInfo {
            label: doc.getattr("Label").or_fail()?.extract().or_fail()?,
            file: (!file.is_empty()).then_some(file),
            modified,
            objects,
            name,
        })
    }
}

/// FreeCAD's errors as [`CadError`]s.
trait OrFail<T> {
    /// A Python error, as FreeCAD failing.
    fn or_fail(self) -> Result<T, CadError>;
    /// A Python error, as `kind` with `context` before FreeCAD's own message.
    fn or_kind(self, kind: CadErrorKind, context: &str) -> Result<T, CadError>;
}

impl<T> OrFail<T> for PyResult<T> {
    fn or_fail(self) -> Result<T, CadError> {
        self.map_err(|error| CadError::failed(format!("FreeCAD failed: {error}")))
    }

    fn or_kind(self, kind: CadErrorKind, context: &str) -> Result<T, CadError> {
        self.map_err(|error| CadError::new(kind, format!("{context}: {error}")))
    }
}

fn app(py: Python<'_>) -> Result<Bound<'_, PyModule>, CadError> {
    py.import("FreeCAD").or_fail()
}

fn gui_up(py: Python<'_>) -> bool {
    app(py)
        .and_then(|app| app.getattr("GuiUp").or_fail())
        .and_then(|up| up.is_truthy().or_fail())
        .unwrap_or(false)
}

/// The window's side of a document, if FreeCAD has a window.
fn gui_document<'py>(py: Python<'py>, name: &str) -> Option<Bound<'py, PyAny>> {
    if !gui_up(py) {
        return None;
    }
    let gui = py.import("FreeCADGui").ok()?;
    let doc = gui.call_method1("getDocument", (name,)).ok()?;
    (!doc.is_none()).then_some(doc)
}

/// Whether the user is in the middle of an edit in `doc`: a change of theirs still open
/// as a transaction, or a task dialog open in FreeCAD's window. A change of mine then
/// would be mixed into theirs, and their Cancel would take mine back too.
fn user_editing(py: Python<'_>, doc: &Bound<'_, PyAny>) -> Result<bool, CadError> {
    if doc.hasattr("HasPendingTransaction").or_fail()?
        && doc
            .getattr("HasPendingTransaction")
            .or_fail()?
            .is_truthy()
            .or_fail()?
    {
        return Ok(true);
    }
    if !gui_up(py) {
        return Ok(false);
    }
    py.import("FreeCADGui")
        .and_then(|gui| gui.getattr("Control"))
        .and_then(|control| control.call_method0("activeDialog"))
        .and_then(|dialog| dialog.is_truthy())
        .or_fail()
}

/// The names of the objects in `doc` FreeCAD marks invalid, such as a fillet whose
/// edges no longer exist.
fn invalid_objects(doc: &Bound<'_, PyAny>) -> Result<BTreeSet<String>, CadError> {
    let mut invalid = BTreeSet::new();
    for object in doc.getattr("Objects").or_fail()?.try_iter().or_fail()? {
        let object = object.or_fail()?;
        let valid: bool = object
            .call_method0("isValid")
            .or_fail()?
            .extract()
            .or_fail()?;
        if !valid {
            invalid.insert(name_of(&object)?);
        }
    }
    Ok(invalid)
}

/// Refuses if objects in `doc` are invalid now that weren't in `before`: a change that
/// broke something else, such as a box made too small for the fillet on it.
fn nothing_newly_broken(doc: &Bound<'_, PyAny>, before: &BTreeSet<String>) -> Result<(), CadError> {
    doc.call_method0("recompute").or_fail()?;
    let broken: Vec<String> = invalid_objects(doc)?
        .difference(before)
        .map(|name| {
            let object = doc.call_method1("getObject", (name,)).ok();
            let label = object
                .as_ref()
                .and_then(|o| o.getattr("Label").ok()?.extract::<String>().ok())
                .unwrap_or_default();
            let why = object
                .and_then(|o| {
                    o.call_method0("getStatusString")
                        .ok()?
                        .extract::<String>()
                        .ok()
                })
                .unwrap_or_default();
            format!("{name} ({label}: {why})")
        })
        .collect();
    if broken.is_empty() {
        return Ok(());
    }
    Err(CadError::not_possible(format!(
        "this would leave {} failing to compute in FreeCAD",
        broken.join(", ")
    )))
}

/// Turns undo on for `doc` if it is off. FreeCAD can't roll a transaction back without
/// its undo, so a document the user opened with undo off gets it on the first time I
/// change it.
fn undo_on(doc: &Bound<'_, PyAny>) -> Result<(), CadError> {
    let mode: i64 = doc.getattr("UndoMode").or_fail()?.extract().or_fail()?;
    if mode != 1 {
        doc.setattr("UndoMode", 1).or_fail()?;
    }
    Ok(())
}

fn object<'py>(
    doc: &Bound<'py, PyAny>,
    doc_name: &str,
    name: &str,
) -> Result<Bound<'py, PyAny>, CadError> {
    let object = doc.call_method1("getObject", (name,)).or_fail()?;
    if object.is_none() {
        return Err(CadError::no_object(doc_name, name));
    }
    Ok(object)
}

fn name_of(object: &Bound<'_, PyAny>) -> Result<String, CadError> {
    object.getattr("Name").or_fail()?.extract().or_fail()
}

/// An object's shape, or `None` if it has none or it is empty.
fn shape_of<'py>(object: &Bound<'py, PyAny>) -> Result<Option<Bound<'py, PyAny>>, CadError> {
    if !object.hasattr("Shape").or_fail()? {
        return Ok(None);
    }
    let shape = object.getattr("Shape").or_fail()?;
    let null: bool = shape
        .call_method0("isNull")
        .or_fail()?
        .extract()
        .or_fail()?;
    Ok((!null).then_some(shape))
}

/// An object's shape, which a tool needs, or why it can't be used.
fn solid_shape<'py>(object: &Bound<'py, PyAny>) -> Result<Bound<'py, PyAny>, CadError> {
    shape_of(object)?.ok_or_else(|| {
        let name = name_of(object).unwrap_or_default();
        CadError::not_possible(format!(
            "{name} has no shape (it may be a group, or it failed to compute); give an object with a shape"
        ))
    })
}

fn vector_of(value: &Bound<'_, PyAny>) -> Result<Vector, CadError> {
    Ok(Vector {
        x: value.getattr("x").or_fail()?.extract().or_fail()?,
        y: value.getattr("y").or_fail()?.extract().or_fail()?,
        z: value.getattr("z").or_fail()?.extract().or_fail()?,
    })
}

fn bounds_of(shape: &Bound<'_, PyAny>) -> Result<Option<BoundBox>, CadError> {
    let bounds = shape.getattr("BoundBox").or_fail()?;
    let valid: bool = bounds
        .call_method0("isValid")
        .or_fail()?
        .extract()
        .or_fail()?;
    if !valid {
        return Ok(None);
    }
    let get = |name: &str| -> Result<f64, CadError> {
        bounds.getattr(name).or_fail()?.extract().or_fail()
    };
    Ok(Some(BoundBox {
        min: Vector::new(get("XMin")?, get("YMin")?, get("ZMin")?),
        max: Vector::new(get("XMax")?, get("YMax")?, get("ZMax")?),
    }))
}

fn volume_of(shape: &Bound<'_, PyAny>) -> Result<Option<f64>, CadError> {
    let solids = shape.getattr("Solids").or_fail()?.len().or_fail()?;
    if solids == 0 {
        return Ok(None);
    }
    Ok(Some(
        shape.getattr("Volume").or_fail()?.extract().or_fail()?,
    ))
}

fn object_info(object: &Bound<'_, PyAny>) -> Result<ObjectInfo, CadError> {
    let parent = object.call_method0("getParentGroup").or_fail()?;
    let visible = match object.getattr("Visibility") {
        Ok(visible) => visible.is_truthy().or_fail()?,
        Err(_) => true,
    };
    let bounds = match shape_of(object)? {
        Some(shape) => bounds_of(&shape)?,
        None => None,
    };
    Ok(ObjectInfo {
        name: name_of(object)?,
        label: object.getattr("Label").or_fail()?.extract().or_fail()?,
        type_id: object.getattr("TypeId").or_fail()?.extract().or_fail()?,
        parent: if parent.is_none() {
            None
        } else {
            Some(name_of(&parent)?)
        },
        visible,
        bounds,
    })
}

fn placement_of(value: &Bound<'_, PyAny>) -> Result<Placement, CadError> {
    let rotation = value.getattr("Rotation").or_fail()?;
    let radians: f64 = rotation.getattr("Angle").or_fail()?.extract().or_fail()?;
    Ok(Placement {
        position: vector_of(&value.getattr("Base").or_fail()?)?,
        rotation: Rotation {
            axis: vector_of(&rotation.getattr("Axis").or_fail()?)?,
            angle: radians.to_degrees(),
        },
    })
}

fn make_vector<'py>(py: Python<'py>, value: &Vector) -> Result<Bound<'py, PyAny>, CadError> {
    app(py)?
        .getattr("Vector")
        .or_fail()?
        .call1((value.x, value.y, value.z))
        .or_fail()
}

fn make_placement<'py>(py: Python<'py>, value: &Placement) -> Result<Bound<'py, PyAny>, CadError> {
    let app = app(py)?;
    let rotation = app
        .getattr("Rotation")
        .or_fail()?
        .call1((make_vector(py, &value.rotation.axis)?, value.rotation.angle))
        .or_fail()?;
    app.getattr("Placement")
        .or_fail()?
        .call1((make_vector(py, &value.position)?, rotation))
        .or_fail()
}

/// What kind of value a FreeCAD property holds, by its type id.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Kind {
    Length,
    Angle,
    Number,
    Integer,
    Text,
    Bool,
    Vector,
    Color,
    Placement,
    Other,
}

impl Kind {
    fn of(type_id: &str) -> Kind {
        match type_id {
            "App::PropertyLength" => Kind::Length,
            "App::PropertyAngle" => Kind::Angle,
            "App::PropertyFloat"
            | "App::PropertyFloatConstraint"
            | "App::PropertyPrecision"
            | "App::PropertyDistance"
            | "App::PropertyQuantity"
            | "App::PropertyQuantityConstraint" => Kind::Number,
            "App::PropertyInteger" | "App::PropertyIntegerConstraint" | "App::PropertyPercent" => {
                Kind::Integer
            }
            "App::PropertyString" | "App::PropertyEnumeration" | "App::PropertyFont" => Kind::Text,
            "App::PropertyBool" => Kind::Bool,
            "App::PropertyVector"
            | "App::PropertyVectorDistance"
            | "App::PropertyPosition"
            | "App::PropertyDirection" => Kind::Vector,
            "App::PropertyColor" => Kind::Color,
            "App::PropertyPlacement" => Kind::Placement,
            _ => Kind::Other,
        }
    }

    fn of_value(value: &PropertyValue) -> Kind {
        match value {
            PropertyValue::Length(_) => Kind::Length,
            PropertyValue::Angle(_) => Kind::Angle,
            PropertyValue::Number(_) => Kind::Number,
            PropertyValue::Integer(_) => Kind::Integer,
            PropertyValue::Text(_) => Kind::Text,
            PropertyValue::Bool(_) => Kind::Bool,
            PropertyValue::Vector(_) => Kind::Vector,
            PropertyValue::Color(_) => Kind::Color,
            PropertyValue::Placement(_) => Kind::Placement,
            PropertyValue::Other(_) => Kind::Other,
        }
    }

    /// The `type` an agent gives for this kind.
    fn word(self) -> &'static str {
        match self {
            Kind::Length => "length",
            Kind::Angle => "angle",
            Kind::Number => "number",
            Kind::Integer => "integer",
            Kind::Text => "text",
            Kind::Bool => "bool",
            Kind::Vector => "vector",
            Kind::Color => "color",
            Kind::Placement => "placement",
            Kind::Other => "other",
        }
    }
}

/// A number, or a FreeCAD quantity's value in its base unit (millimeters, degrees).
fn number(value: &Bound<'_, PyAny>) -> PyResult<f64> {
    if value.hasattr("Value")? {
        value.getattr("Value")?.extract()
    } else {
        value.extract()
    }
}

/// The longest text an `other` value shows.
const OTHER_TEXT: usize = 200;

fn read_property(value: &Bound<'_, PyAny>, kind: Kind) -> PyResult<PropertyValue> {
    Ok(match kind {
        Kind::Length => PropertyValue::Length(number(value)?),
        Kind::Angle => PropertyValue::Angle(number(value)?),
        Kind::Number => PropertyValue::Number(number(value)?),
        Kind::Integer => PropertyValue::Integer(value.extract()?),
        Kind::Text => PropertyValue::Text(value.str()?.to_string()),
        Kind::Bool => PropertyValue::Bool(value.is_truthy()?),
        Kind::Vector => PropertyValue::Vector(Vector {
            x: value.getattr("x")?.extract()?,
            y: value.getattr("y")?.extract()?,
            z: value.getattr("z")?.extract()?,
        }),
        Kind::Color => {
            let rgba: Vec<f64> = value.extract()?;
            PropertyValue::Color([
                rgba.first().copied().unwrap_or(0.0),
                rgba.get(1).copied().unwrap_or(0.0),
                rgba.get(2).copied().unwrap_or(0.0),
            ])
        }
        Kind::Placement => PropertyValue::Placement(
            placement_of(value)
                .map_err(|error| pyo3::exceptions::PyValueError::new_err(error.message))?,
        ),
        Kind::Other => {
            let text = value.str()?.to_string();
            PropertyValue::Other(text.chars().take(OTHER_TEXT).collect())
        }
    })
}

fn object_detail(object: &Bound<'_, PyAny>) -> Result<ObjectDetail, CadError> {
    let info = object_info(object)?;
    let (volume, area) = match shape_of(object)? {
        Some(shape) => (
            volume_of(&shape)?,
            Some(shape.getattr("Area").or_fail()?.extract().or_fail()?),
        ),
        None => (None, None),
    };
    let placement = if object.hasattr("Placement").or_fail()? {
        Some(placement_of(&object.getattr("Placement").or_fail()?)?)
    } else {
        None
    };
    let mut properties = BTreeMap::new();
    let names: Vec<String> = object
        .getattr("PropertiesList")
        .or_fail()?
        .extract()
        .or_fail()?;
    for name in names {
        // FreeCAD's own bookkeeping, and the shape itself, which is too big to show.
        if name.starts_with('_') || name == "Shape" || name == "ExpressionEngine" {
            continue;
        }
        let type_id: String = object
            .call_method1("getTypeIdOfProperty", (&name,))
            .or_fail()?
            .extract()
            .or_fail()?;
        let value = object
            .getattr(name.as_str())
            .and_then(|value| read_property(&value, Kind::of(&type_id)))
            .unwrap_or_else(|_| PropertyValue::Other("can't be read".to_string()));
        properties.insert(name, value);
    }
    Ok(ObjectDetail {
        info,
        placement,
        volume,
        area,
        properties,
    })
}

/// Recomputes `doc` and refuses if `object` didn't come out, with `what` saying what
/// was being made, so the transaction rolls it back.
fn recompute_and_check(
    doc: &Bound<'_, PyAny>,
    object: &Bound<'_, PyAny>,
    what: &str,
) -> Result<(), CadError> {
    doc.call_method0("recompute").or_fail()?;
    let valid: bool = object
        .call_method0("isValid")
        .or_fail()?
        .extract()
        .or_fail()?;
    let empty = shape_of(object)?.is_none() && object.hasattr("Shape").or_fail()?;
    if valid && !empty {
        return Ok(());
    }
    let why = object
        .call_method0("getStatusString")
        .and_then(|status| status.extract::<String>())
        .unwrap_or_else(|_| "it is invalid".to_string());
    Err(CadError::not_possible(format!(
        "FreeCAD couldn't make {what} ({why}); nothing was changed"
    )))
}

fn set_label(object: &Bound<'_, PyAny>, label: Option<&str>) -> Result<(), CadError> {
    if let Some(label) = label {
        object.setattr("Label", label).or_fail()?;
    }
    Ok(())
}

fn hide(object: &Bound<'_, PyAny>) -> Result<(), CadError> {
    object.setattr("Visibility", false).or_fail()
}

/// The names of the objects `object` is made from, if it is a kind that hides what it is
/// made from: a boolean, a fillet or chamfer, or an extrusion.
fn inputs_of(object: &Bound<'_, PyAny>) -> Result<Vec<String>, CadError> {
    let type_id: String = object.getattr("TypeId").or_fail()?.extract().or_fail()?;
    let properties: &[&str] = match type_id.as_str() {
        "Part::Cut" => &["Base", "Tool"],
        "Part::MultiFuse" | "Part::MultiCommon" => &["Shapes"],
        "Part::Fillet" | "Part::Chamfer" | "Part::Extrusion" => &["Base"],
        _ => &[],
    };
    let mut names = Vec::new();
    for property in properties {
        let value = object.getattr(*property).or_fail()?;
        if value.is_none() {
            continue;
        }
        if value.is_instance_of::<pyo3::types::PyList>()
            || value.is_instance_of::<pyo3::types::PyTuple>()
        {
            for input in value.try_iter().or_fail()? {
                names.push(name_of(&input.or_fail()?)?);
            }
        } else {
            names.push(name_of(&value)?);
        }
    }
    Ok(names)
}

/// After objects were deleted, deals with what they were made from (`inputs`): a hidden
/// helper I made goes too, with what it was made from in turn; anything else nothing
/// uses any more is shown again, as before it went into the deleted object.
fn tidy_up(doc: &Bound<'_, PyAny>, mut inputs: Vec<String>) -> Result<(), CadError> {
    while let Some(name) = inputs.pop() {
        let input = doc.call_method1("getObject", (&name,)).or_fail()?;
        if input.is_none() {
            continue;
        }
        // Groups hold objects without using their shapes, so they don't count.
        let mut used = false;
        for user in input.getattr("InList").or_fail()?.try_iter().or_fail()? {
            if !user.or_fail()?.hasattr("Group").or_fail()? {
                used = true;
            }
        }
        if used {
            continue;
        }
        if input.hasattr(HELPER_PROPERTY).or_fail()? {
            inputs.extend(inputs_of(&input)?);
            doc.call_method1("removeObject", (&name,)).or_fail()?;
        } else {
            input.setattr("Visibility", true).or_fail()?;
        }
    }
    Ok(())
}

/// Marks `object` as a hidden helper I made for another object, such as the face an
/// extrusion is made from, so it goes when that object is deleted.
fn mark_helper(object: &Bound<'_, PyAny>) -> Result<(), CadError> {
    object
        .call_method1(
            "addProperty",
            (
                "App::PropertyBool",
                HELPER_PROPERTY,
                "Joinwright",
                "Made by Joinwright as part of another object, and deleted with it",
            ),
        )
        .or_fail()?;
    object.setattr(HELPER_PROPERTY, true).or_fail()
}

fn check_absolute(path: &str) -> Result<(), CadError> {
    if !Path::new(path).is_absolute() {
        return Err(CadError::invalid(format!(
            "{path:?} is not an absolute path"
        )));
    }
    // Network shares (\\server\share) and device paths (\\?\, \\.\) reach beyond this
    // computer's own folders, or past the checks Windows makes on paths.
    if path.starts_with(r"\\") || path.starts_with("//") {
        return Err(CadError::invalid(format!(
            "{path:?} is a network share or device path; give a path on this computer's own drives"
        )));
    }
    Ok(())
}

/// A file beside `path`, with its extension so exporters still know the format, for
/// writing in full before it replaces `path`.
fn beside(path: &Path) -> std::path::PathBuf {
    let name = path
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_default();
    let stamp = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|time| time.as_nanos())
        .unwrap_or(0);
    path.with_file_name(format!(".joinwright-{}-{stamp}-{name}", std::process::id()))
}

fn check_folder(path: &str) -> Result<(), CadError> {
    check_absolute(path)?;
    match Path::new(path).parent() {
        Some(folder) if folder.is_dir() => Ok(()),
        _ => Err(CadError::invalid(format!(
            "the folder for {path:?} doesn't exist; give a path in a folder that does"
        ))),
    }
}

/// Two paths name the same file. Windows paths don't care about case or slashes.
fn same_file(a: &str, b: &str) -> bool {
    if cfg!(windows) {
        let normal = |path: &str| path.replace('/', "\\").to_lowercase();
        normal(a) == normal(b)
    } else {
        a == b
    }
}

/// The Joinwright group in `doc`: the object holding the design.
fn root<'py>(doc: &Bound<'py, PyAny>) -> Result<Option<Bound<'py, PyAny>>, CadError> {
    for object in doc.getattr("Objects").or_fail()?.try_iter().or_fail()? {
        let object = object.or_fail()?;
        if object.hasattr(DESIGN_PROPERTY).or_fail()? {
            return Ok(Some(object));
        }
    }
    Ok(None)
}

impl Cad for FreeCad {
    fn documents(&mut self) -> Result<Vec<DocumentInfo>, CadError> {
        Python::attach(|py| {
            let documents = app(py)?.call_method0("listDocuments").or_fail()?;
            let mut infos = Vec::new();
            for doc in documents
                .call_method0("values")
                .or_fail()?
                .try_iter()
                .or_fail()?
            {
                infos.push(self.info(py, &doc.or_fail()?)?);
            }
            Ok(infos)
        })
    }

    fn new_document(&mut self, name: &str) -> Result<DocumentInfo, CadError> {
        Python::attach(|py| {
            let doc = app(py)?.call_method1("newDocument", (name,)).or_fail()?;
            doc.setattr("Label", name).or_fail()?;
            undo_on(&doc)?;
            let info = self.info(py, &doc)?;
            self.changed.remove(&info.name);
            Ok(info)
        })
    }

    fn open_document(&mut self, path: &str) -> Result<DocumentInfo, CadError> {
        check_absolute(path)?;
        if !Path::new(path).is_file() {
            return Err(CadError::invalid(format!("there is no file at {path:?}")));
        }
        Python::attach(|py| {
            let documents = app(py)?.call_method0("listDocuments").or_fail()?;
            for doc in documents
                .call_method0("values")
                .or_fail()?
                .try_iter()
                .or_fail()?
            {
                let doc = doc.or_fail()?;
                let file: String = doc.getattr("FileName").or_fail()?.extract().or_fail()?;
                if !file.is_empty() && same_file(&file, path) {
                    undo_on(&doc)?;
                    return self.info(py, &doc);
                }
            }
            let doc = app(py)?.call_method1("openDocument", (path,)).or_kind(
                CadErrorKind::InvalidArgument,
                &format!("FreeCAD couldn't open {path:?}"),
            )?;
            undo_on(&doc)?;
            let info = self.info(py, &doc)?;
            self.changed.remove(&info.name);
            Ok(info)
        })
    }

    fn save_document(&mut self, doc: &str, path: Option<&str>) -> Result<DocumentInfo, CadError> {
        Python::attach(|py| {
            let document = self.document(py, doc)?;
            match path {
                Some(path) => {
                    check_folder(path)?;
                    if !path.to_lowercase().ends_with(".fcstd") {
                        return Err(CadError::invalid(format!(
                            "{path:?} must end in .FCStd, FreeCAD's file type"
                        )));
                    }
                    document.call_method1("saveAs", (path,)).or_fail()?;
                }
                None => {
                    let file: String = document
                        .getattr("FileName")
                        .or_fail()?
                        .extract()
                        .or_fail()?;
                    if file.is_empty() {
                        return Err(CadError::invalid(format!(
                            "document {doc:?} was never saved, so it needs a path: give an absolute path ending in .FCStd"
                        )));
                    }
                    document.call_method0("save").or_fail()?;
                }
            }
            self.changed.remove(doc);
            // Saving through the App document leaves the window's "modified" mark on,
            // which would then stop close_document; it is saved, so clear it.
            if let Some(gui) = gui_document(py, doc) {
                gui.setattr("Modified", false).or_fail()?;
            }
            self.info(py, &document)
        })
    }

    fn close_document(&mut self, doc: &str) -> Result<(), CadError> {
        Python::attach(|py| {
            self.document(py, doc)?;
            app(py)?.call_method1("closeDocument", (doc,)).or_fail()?;
            self.changed.remove(doc);
            self.open.remove(doc);
            Ok(())
        })
    }

    fn objects(&mut self, doc: &str) -> Result<Vec<ObjectInfo>, CadError> {
        Python::attach(|py| {
            let document = self.document(py, doc)?;
            let mut infos = Vec::new();
            for object in document
                .getattr("Objects")
                .or_fail()?
                .try_iter()
                .or_fail()?
            {
                infos.push(object_info(&object.or_fail()?)?);
            }
            Ok(infos)
        })
    }

    fn object(&mut self, doc: &str, name: &str) -> Result<ObjectDetail, CadError> {
        Python::attach(|py| {
            let document = self.document(py, doc)?;
            object_detail(&object(&document, doc, name)?)
        })
    }

    fn open_transaction(&mut self, doc: &str, title: &str) -> Result<(), CadError> {
        Python::attach(|py| {
            let document = self.document(py, doc)?;
            if self.open.contains_key(doc) {
                return Err(CadError::failed(format!(
                    "document {doc:?} already has a transaction open"
                )));
            }
            if user_editing(py, &document)? {
                return Err(CadError::user_editing(doc));
            }
            undo_on(&document)?;
            let invalid = invalid_objects(&document)?;
            document
                .call_method1("openTransaction", (title,))
                .or_fail()?;
            self.open.insert(doc.to_string(), invalid);
            Ok(())
        })
    }

    /// Keeps the change, unless it broke an object that computed before it; then the
    /// transaction stays open for the caller to roll back.
    fn commit_transaction(&mut self, doc: &str) -> Result<(), CadError> {
        Python::attach(|py| {
            let document = self.document(py, doc)?;
            let before = self.open.get(doc).ok_or_else(|| {
                CadError::failed(format!("document {doc:?} has no transaction to commit"))
            })?;
            nothing_newly_broken(&document, before)?;
            document.call_method0("commitTransaction").or_fail()?;
            self.open.remove(doc);
            self.changed.insert(doc.to_string());
            Ok(())
        })
    }

    fn abort_transaction(&mut self, doc: &str) -> Result<(), CadError> {
        Python::attach(|py| {
            let document = self.document(py, doc)?;
            if self.open.remove(doc).is_none() {
                return Err(CadError::failed(format!(
                    "document {doc:?} has no transaction to abort"
                )));
            }
            document.call_method0("abortTransaction").or_fail()?;
            // The change is gone either way; a failed recompute only leaves the view
            // out of date until the next one, which is no reason to say it wasn't.
            if let Err(error) = document.call_method0("recompute") {
                let _ = crate::warning(
                    py,
                    &format!(
                        "Joinwright: a change in {doc} was rolled back, but recomputing the document after it failed ({error})\n"
                    ),
                );
            }
            Ok(())
        })
    }

    fn create_shape(
        &mut self,
        doc: &str,
        spec: &ShapeSpec,
        label: Option<&str>,
        placement: Option<&Placement>,
    ) -> Result<ObjectInfo, CadError> {
        Python::attach(|py| {
            let document = self.changing(py, doc)?;
            let (type_id, name, sizes): (&str, &str, Vec<(&str, f64)>) = match *spec {
                ShapeSpec::Box {
                    length,
                    width,
                    height,
                } => (
                    "Part::Box",
                    "Box",
                    vec![("Length", length), ("Width", width), ("Height", height)],
                ),
                ShapeSpec::Cylinder { radius, height } => (
                    "Part::Cylinder",
                    "Cylinder",
                    vec![("Radius", radius), ("Height", height)],
                ),
                ShapeSpec::Sphere { radius } => {
                    ("Part::Sphere", "Sphere", vec![("Radius", radius)])
                }
                ShapeSpec::Cone {
                    radius1,
                    radius2,
                    height,
                } => (
                    "Part::Cone",
                    "Cone",
                    vec![
                        ("Radius1", radius1),
                        ("Radius2", radius2),
                        ("Height", height),
                    ],
                ),
                ShapeSpec::Torus { radius1, radius2 } => (
                    "Part::Torus",
                    "Torus",
                    vec![("Radius1", radius1), ("Radius2", radius2)],
                ),
            };
            let object = document
                .call_method1("addObject", (type_id, name))
                .or_fail()?;
            for (property, value) in sizes {
                object.setattr(property, value).or_kind(
                    CadErrorKind::InvalidArgument,
                    &format!("{property} {value} mm"),
                )?;
            }
            set_label(&object, label)?;
            if let Some(placement) = placement {
                object
                    .setattr("Placement", make_placement(py, placement)?)
                    .or_fail()?;
            }
            recompute_and_check(&document, &object, &format!("the {}", name.to_lowercase()))?;
            object_info(&object)
        })
    }

    fn extrude_profile(
        &mut self,
        doc: &str,
        points: &[[f64; 2]],
        plane: Plane,
        height: f64,
        label: Option<&str>,
    ) -> Result<ObjectInfo, CadError> {
        Python::attach(|py| {
            let document = self.changing(py, doc)?;
            let part = py.import("Part").or_fail()?;
            let (to_3d, direction): (fn(&[f64; 2]) -> Vector, Vector) = match plane {
                Plane::Xy => (|p| Vector::new(p[0], p[1], 0.0), Vector::new(0.0, 0.0, 1.0)),
                Plane::Xz => (|p| Vector::new(p[0], 0.0, p[1]), Vector::new(0.0, 1.0, 0.0)),
                Plane::Yz => (|p| Vector::new(0.0, p[0], p[1]), Vector::new(1.0, 0.0, 0.0)),
            };
            let mut corners = Vec::with_capacity(points.len() + 1);
            for point in points.iter().chain(points.first()) {
                corners.push(make_vector(py, &to_3d(point))?);
            }
            let not_flat = "the points don't make a closed outline that doesn't cross itself";
            let wire = part
                .call_method1("makePolygon", (corners,))
                .or_kind(CadErrorKind::InvalidArgument, not_flat)?;
            let face = part
                .getattr("Face")
                .or_fail()?
                .call1((wire,))
                .or_kind(CadErrorKind::InvalidArgument, not_flat)?;
            let valid: bool = face
                .call_method0("isValid")
                .or_fail()?
                .extract()
                .or_fail()?;
            let area: f64 = face.getattr("Area").or_fail()?.extract().or_fail()?;
            if !valid || area < 1e-9 {
                return Err(CadError::invalid(format!(
                    "{not_flat}: the outline has no area or crosses itself"
                )));
            }
            let profile = document
                .call_method1("addObject", ("Part::Feature", "Profile"))
                .or_fail()?;
            profile.setattr("Shape", face).or_fail()?;
            hide(&profile)?;
            mark_helper(&profile)?;
            let extrusion = document
                .call_method1("addObject", ("Part::Extrusion", "Extrude"))
                .or_fail()?;
            extrusion.setattr("Base", &profile).or_fail()?;
            extrusion.setattr("DirMode", "Custom").or_fail()?;
            extrusion
                .setattr("Dir", make_vector(py, &direction)?)
                .or_fail()?;
            extrusion.setattr("LengthFwd", height).or_fail()?;
            extrusion.setattr("Solid", true).or_fail()?;
            set_label(&extrusion, label)?;
            recompute_and_check(&document, &extrusion, "the extrusion")?;
            object_info(&extrusion)
        })
    }

    fn boolean(
        &mut self,
        doc: &str,
        op: BooleanOp,
        base: &str,
        tools: &[String],
        label: Option<&str>,
    ) -> Result<ObjectInfo, CadError> {
        Python::attach(|py| {
            let document = self.changing(py, doc)?;
            let base_object = object(&document, doc, base)?;
            solid_shape(&base_object)?;
            let mut tool_objects = Vec::new();
            for tool in tools {
                if tool == base {
                    return Err(CadError::invalid(format!(
                        "{base} is the base, so it can't be a tool too"
                    )));
                }
                let tool_object = object(&document, doc, tool)?;
                solid_shape(&tool_object)?;
                tool_objects.push(tool_object);
            }
            let result = match op {
                BooleanOp::Cut => {
                    let tool = if let [only] = tool_objects.as_slice() {
                        only.clone()
                    } else {
                        let joined = document
                            .call_method1("addObject", ("Part::MultiFuse", "Tools"))
                            .or_fail()?;
                        joined.setattr("Shapes", tool_objects.clone()).or_fail()?;
                        hide(&joined)?;
                        mark_helper(&joined)?;
                        joined
                    };
                    let cut = document
                        .call_method1("addObject", ("Part::Cut", "Cut"))
                        .or_fail()?;
                    cut.setattr("Base", &base_object).or_fail()?;
                    cut.setattr("Tool", tool).or_fail()?;
                    cut
                }
                BooleanOp::Fuse | BooleanOp::Common => {
                    let (type_id, name) = if op == BooleanOp::Fuse {
                        ("Part::MultiFuse", "Fusion")
                    } else {
                        ("Part::MultiCommon", "Common")
                    };
                    let result = document
                        .call_method1("addObject", (type_id, name))
                        .or_fail()?;
                    let mut shapes = vec![base_object.clone()];
                    shapes.extend(tool_objects.iter().cloned());
                    result.setattr("Shapes", shapes).or_fail()?;
                    result
                }
            };
            for input in std::iter::once(&base_object).chain(&tool_objects) {
                hide(input)?;
            }
            set_label(&result, label)?;
            let what = match op {
                BooleanOp::Cut => "the cut",
                BooleanOp::Fuse => "the fusion",
                BooleanOp::Common => "the common part",
            };
            recompute_and_check(&document, &result, what)?;
            if op == BooleanOp::Common && volume_of(&solid_shape(&result)?)?.unwrap_or(0.0) < 1e-9 {
                return Err(CadError::not_possible(
                    "the shapes don't overlap, so they have nothing in common; nothing was changed",
                ));
            }
            object_info(&result)
        })
    }

    fn fillet(
        &mut self,
        doc: &str,
        object_name: &str,
        edges: Option<&[u32]>,
        radius: f64,
        chamfer: bool,
    ) -> Result<ObjectInfo, CadError> {
        Python::attach(|py| {
            let document = self.changing(py, doc)?;
            let base = object(&document, doc, object_name)?;
            let shape = solid_shape(&base)?;
            let count = shape.getattr("Edges").or_fail()?.len().or_fail()?;
            let numbers: Vec<u32> = match edges {
                Some(edges) => {
                    if let Some(&bad) = edges
                        .iter()
                        .find(|&&edge| edge == 0 || edge as usize > count)
                    {
                        return Err(CadError::invalid(format!(
                            "{object_name} has {count} edges, numbered 1 to {count}, so there is no edge {bad}"
                        )));
                    }
                    edges.to_vec()
                }
                None => (1..=count as u32).collect(),
            };
            let (type_id, name, verb) = if chamfer {
                ("Part::Chamfer", "Chamfer", "bevel")
            } else {
                ("Part::Fillet", "Fillet", "round")
            };
            let result = document
                .call_method1("addObject", (type_id, name))
                .or_fail()?;
            result.setattr("Base", &base).or_fail()?;
            let list: Vec<(u32, f64, f64)> =
                numbers.iter().map(|&edge| (edge, radius, radius)).collect();
            result.setattr("Edges", list).or_fail()?;
            hide(&base)?;
            recompute_and_check(
                &document,
                &result,
                &format!(
                    "these edges of {object_name} {verb}ed at {radius} mm; try a smaller size"
                ),
            )?;
            object_info(&result)
        })
    }

    fn set_placement(
        &mut self,
        doc: &str,
        object_name: &str,
        placement: &Placement,
    ) -> Result<ObjectInfo, CadError> {
        Python::attach(|py| {
            let document = self.changing(py, doc)?;
            let target = object(&document, doc, object_name)?;
            if !target.hasattr("Placement").or_fail()? {
                return Err(CadError::not_possible(format!(
                    "{object_name} has no placement, so it can't be moved"
                )));
            }
            target
                .setattr("Placement", make_placement(py, placement)?)
                .or_fail()?;
            recompute_and_check(
                &document,
                &target,
                &format!("{object_name} in its new place"),
            )?;
            object_info(&target)
        })
    }

    fn set_property(
        &mut self,
        doc: &str,
        object_name: &str,
        property: &str,
        value: &PropertyValue,
    ) -> Result<ObjectDetail, CadError> {
        Python::attach(|py| {
            let document = self.changing(py, doc)?;
            if property == DESIGN_PROPERTY {
                return Err(CadError::invalid(format!(
                    "{DESIGN_PROPERTY} is the furniture design, which only the furniture tools change"
                )));
            }
            let target = object(&document, doc, object_name)?;
            let names: Vec<String> = target
                .getattr("PropertiesList")
                .or_fail()?
                .extract()
                .or_fail()?;
            if !names.iter().any(|name| name == property) {
                return Err(CadError::invalid(format!(
                    "{object_name} has no property {property}; get_object lists the ones it has"
                )));
            }
            let type_id: String = target
                .call_method1("getTypeIdOfProperty", (property,))
                .or_fail()?
                .extract()
                .or_fail()?;
            let kind = Kind::of(&type_id);
            let given = Kind::of_value(value);
            if kind == Kind::Other {
                return Err(CadError::invalid(format!(
                    "{property} is a {type_id}, which these tools can't set"
                )));
            }
            if kind != given {
                return Err(CadError::invalid(format!(
                    "{property} is a {} property, so give a value of type `{}`, not `{}`",
                    kind.word(),
                    kind.word(),
                    given.word()
                )));
            }
            let set = match value {
                PropertyValue::Number(v) | PropertyValue::Length(v) | PropertyValue::Angle(v) => {
                    target.setattr(property, *v)
                }
                PropertyValue::Integer(v) => target.setattr(property, *v),
                PropertyValue::Text(v) => target.setattr(property, v.as_str()),
                PropertyValue::Bool(v) => target.setattr(property, *v),
                PropertyValue::Vector(v) => target.setattr(property, make_vector(py, v)?),
                PropertyValue::Color(rgb) => target.setattr(property, (rgb[0], rgb[1], rgb[2])),
                PropertyValue::Placement(v) => target.setattr(property, make_placement(py, v)?),
                PropertyValue::Other(_) => {
                    return Err(CadError::invalid(format!(
                        "{property} can't be set to a value of type `other`"
                    )));
                }
            };
            set.or_kind(
                CadErrorKind::InvalidArgument,
                &format!("FreeCAD refused that value for {property}"),
            )?;
            recompute_and_check(
                &document,
                &target,
                &format!("{object_name} with that {property}"),
            )?;
            object_detail(&target)
        })
    }

    fn delete_objects(&mut self, doc: &str, names: &[String]) -> Result<(), CadError> {
        Python::attach(|py| {
            let document = self.changing(py, doc)?;
            let mut inputs = Vec::new();
            for name in names {
                inputs.extend(inputs_of(&object(&document, doc, name)?)?);
            }
            for name in names {
                // An earlier name may have been the same object twice.
                if !document
                    .call_method1("getObject", (name,))
                    .or_fail()?
                    .is_none()
                {
                    document.call_method1("removeObject", (name,)).or_fail()?;
                }
            }
            tidy_up(&document, inputs)?;
            document.call_method0("recompute").or_fail()?;
            Ok(())
        })
    }

    fn measure(&mut self, doc: &str, a: &str, b: Option<&str>) -> Result<Measurement, CadError> {
        Python::attach(|py| {
            let document = self.document(py, doc)?;
            let first = solid_shape(&object(&document, doc, a)?)?;
            match b {
                None => {
                    let bounds = bounds_of(&first)?
                        .ok_or_else(|| CadError::not_possible(format!("{a} has an empty shape")))?;
                    Ok(Measurement::Size {
                        size: bounds.size(),
                        bounds,
                        volume: volume_of(&first)?,
                        area: Some(first.getattr("Area").or_fail()?.extract().or_fail()?),
                    })
                }
                Some(b) => {
                    let second = solid_shape(&object(&document, doc, b)?)?;
                    let found = first.call_method1("distToShape", (second,)).or_fail()?;
                    let distance: f64 = found.get_item(0).or_fail()?.extract().or_fail()?;
                    let pair = found.get_item(1).or_fail()?.get_item(0).or_fail()?;
                    Ok(Measurement::Distance {
                        distance,
                        from: vector_of(&pair.get_item(0).or_fail()?)?,
                        to: vector_of(&pair.get_item(1).or_fail()?)?,
                    })
                }
            }
        })
    }

    fn export(
        &mut self,
        doc: &str,
        objects: Option<&[String]>,
        format: ExportFormat,
        path: &str,
    ) -> Result<ExportInfo, CadError> {
        check_folder(path)?;
        Python::attach(|py| {
            let document = self.document(py, doc)?;
            let mut chosen = Vec::new();
            match objects {
                Some(names) => {
                    for name in names {
                        let found = object(&document, doc, name)?;
                        solid_shape(&found)?;
                        chosen.push(found);
                    }
                }
                None => {
                    for found in document
                        .getattr("Objects")
                        .or_fail()?
                        .try_iter()
                        .or_fail()?
                    {
                        let found = found.or_fail()?;
                        let visible = found
                            .getattr("Visibility")
                            .and_then(|v| v.is_truthy())
                            .unwrap_or(false);
                        if visible && shape_of(&found)?.is_some() {
                            chosen.push(found);
                        }
                    }
                }
            }
            if chosen.is_empty() {
                return Err(CadError::not_possible(format!(
                    "document {doc:?} has no visible shape to export"
                )));
            }
            let names = chosen.iter().map(name_of).collect::<Result<Vec<_>, _>>()?;
            // Written in full beside the file first, then put in its place, so a
            // failed export leaves an old file as it was.
            let temporary = beside(Path::new(path));
            let written_to = temporary.to_string_lossy().into_owned();
            let written = match format {
                ExportFormat::Step | ExportFormat::Iges => py
                    .import("Import")
                    .and_then(|import| import.call_method1("export", (chosen, &written_to))),
                ExportFormat::Stl | ExportFormat::Obj => py
                    .import("Mesh")
                    .and_then(|mesh| mesh.call_method1("export", (chosen, &written_to))),
                ExportFormat::Brep => {
                    let shapes = chosen
                        .iter()
                        .map(solid_shape)
                        .collect::<Result<Vec<_>, _>>()?;
                    py.import("Part")
                        .and_then(|part| part.call_method1("makeCompound", (shapes,)))
                        .and_then(|compound| compound.call_method1("exportBrep", (&written_to,)))
                }
            };
            let placed = written.or_fail().and_then(|_| {
                if !temporary.is_file() {
                    return Err(CadError::failed(
                        "FreeCAD said it exported, but wrote no file; nothing was changed",
                    ));
                }
                std::fs::rename(&temporary, path).map_err(|error| {
                    CadError::failed(format!(
                        "couldn't put the export at {path:?} ({error}); nothing was changed"
                    ))
                })
            });
            if placed.is_err() {
                let _ = std::fs::remove_file(&temporary);
            }
            placed?;
            Ok(ExportInfo {
                path: path.to_string(),
                format,
                objects: names,
            })
        })
    }

    fn view_image(
        &mut self,
        doc: &str,
        direction: ViewDirection,
        width: u32,
        height: u32,
    ) -> Result<Vec<u8>, CadError> {
        Python::attach(|py| {
            self.document(py, doc)?;
            if !gui_up(py) {
                return Err(CadError::new(
                    CadErrorKind::NoGui,
                    "FreeCAD is running without its window, so there is no view to take a picture of; use list_objects and measure to see the model instead",
                ));
            }
            let gui = gui_document(py, doc).ok_or_else(|| {
                CadError::not_possible(format!("document {doc:?} has no view in FreeCAD's window"))
            })?;
            let view = gui.call_method0("activeView").or_fail()?;
            if view.is_none() {
                return Err(CadError::not_possible(format!(
                    "document {doc:?} has no 3D view open; ask the user to open one"
                )));
            }
            let turn = match direction {
                ViewDirection::Isometric => "viewIsometric",
                ViewDirection::Front => "viewFront",
                ViewDirection::Back => "viewRear",
                ViewDirection::Top => "viewTop",
                ViewDirection::Bottom => "viewBottom",
                ViewDirection::Left => "viewLeft",
                ViewDirection::Right => "viewRight",
            };
            // The user's own camera, put back afterwards, so the picture doesn't turn
            // the view they are working in.
            let camera = view.call_method0("getCamera").or_fail()?;
            let picture = take_picture(&view, turn, width, height);
            let restored = view.call_method1("setCamera", (camera,)).or_fail();
            let png = picture?;
            restored?;
            Ok(png)
        })
    }

    fn undo(&mut self, doc: &str) -> Result<(), CadError> {
        self.step(doc, "undo", "UndoNames")
    }

    fn redo(&mut self, doc: &str) -> Result<(), CadError> {
        self.step(doc, "redo", "RedoNames")
    }

    fn recompute(&mut self, doc: &str) -> Result<(), CadError> {
        Python::attach(|py| {
            self.document(py, doc)?
                .call_method0("recompute")
                .or_fail()?;
            Ok(())
        })
    }

    fn run_python(&mut self, code: &str) -> Result<String, CadError> {
        if !self.allow_python {
            return Err(CadError::new(
                CadErrorKind::Disabled,
                "running Python is turned off; the user can turn it on by starting FreeCAD with JOINWRIGHT_ALLOW_PYTHON=1",
            ));
        }
        Python::attach(|py| {
            let io = py.import("io").or_fail()?;
            let output = io.call_method0("StringIO").or_fail()?;
            // What the code prints, to standard output and standard error alike.
            let contextlib = py.import("contextlib").or_fail()?;
            let redirects = [
                contextlib
                    .call_method1("redirect_stdout", (&output,))
                    .or_fail()?,
                contextlib
                    .call_method1("redirect_stderr", (&output,))
                    .or_fail()?,
            ];
            let globals = PyDict::new(py);
            globals.set_item("__name__", "__joinwright__").or_fail()?;
            for redirect in &redirects {
                redirect.call_method0("__enter__").or_fail()?;
            }
            let ran = py.import("builtins").and_then(|builtins| {
                builtins.call_method1("exec", (PyString::new(py, code), &globals))
            });
            for redirect in redirects.iter().rev() {
                redirect
                    .call_method1("__exit__", (py.None(), py.None(), py.None()))
                    .or_fail()?;
            }
            let printed: String = output
                .call_method0("getvalue")
                .or_fail()?
                .extract()
                .or_fail()?;
            let printed = cut(printed, PRINTED_LIMIT);
            match ran {
                Ok(_) => Ok(printed),
                Err(error) => {
                    let trace = error
                        .traceback(py)
                        .and_then(|trace| trace.format().ok())
                        .unwrap_or_default();
                    Err(CadError::not_possible(format!(
                        "the Python raised {error}\n{trace}printed before that:\n{printed}"
                    )))
                }
            }
        })
    }

    fn furniture_design(&mut self, doc: &str) -> Result<Option<String>, CadError> {
        Python::attach(|py| {
            let document = self.document(py, doc)?;
            match root(&document)? {
                Some(root) => Ok(Some(
                    root.getattr(DESIGN_PROPERTY)
                        .or_fail()?
                        .extract()
                        .or_fail()?,
                )),
                None => Ok(None),
            }
        })
    }

    fn set_furniture(
        &mut self,
        doc: &str,
        project_json: &str,
        scene: &Scene,
    ) -> Result<DrawReport, CadError> {
        Python::attach(|py| {
            let document = self.changing(py, doc)?;
            let root = match root(&document)? {
                Some(root) => root,
                None => {
                    let root = document
                        .call_method1("addObject", ("App::DocumentObjectGroup", ROOT))
                        .or_fail()?;
                    root.setattr("Label", ROOT).or_fail()?;
                    root.call_method1(
                        "addProperty",
                        (
                            "App::PropertyString",
                            DESIGN_PROPERTY,
                            "Joinwright",
                            "The furniture design; change it with Joinwright's furniture tools",
                        ),
                    )
                    .or_fail()?;
                    root.call_method1("setEditorMode", (DESIGN_PROPERTY, 1))
                        .or_fail()?;
                    root
                }
            };
            root.setattr(DESIGN_PROPERTY, project_json).or_fail()?;
            let drawn = draw::draw(py, &document, &root, scene).map_err(|error| {
                CadError::failed(format!(
                    "FreeCAD failed while drawing the furniture: {error}"
                ))
            })?;
            Ok(DrawReport {
                pieces: drawn.groups,
                boards: drawn.boards,
                fittings: drawn.fittings,
                kept: drawn.kept,
            })
        })
    }
}

impl FreeCad {
    /// Undo or redo one step: `method` is the document's method, and `names` the
    /// property listing the steps it can take, newest first.
    fn step(&mut self, doc: &str, method: &str, names: &str) -> Result<(), CadError> {
        Python::attach(|py| {
            let document = self.document(py, doc)?;
            if self.open.contains_key(doc) {
                return Err(CadError::not_possible(format!(
                    "document {doc:?} is in the middle of a change"
                )));
            }
            if user_editing(py, &document)? {
                return Err(CadError::user_editing(doc));
            }
            // FreeCAD lists the steps newest first.
            let steps: Vec<String> = document.getattr(names).or_fail()?.extract().or_fail()?;
            let Some(next) = steps.first() else {
                return Err(CadError::not_possible(format!(
                    "there is nothing to {method} in document {doc:?}"
                )));
            };
            if !ours(next) {
                return Err(CadError::not_ours(doc, method, next));
            }
            document.call_method0(method).or_fail()?;
            document.call_method0("recompute").or_fail()?;
            self.changed.insert(doc.to_string());
            Ok(())
        })
    }
}

/// Turns `view` with its method `turn`, fits the model in it, and returns a picture of
/// it, `width` by `height` pixels, as PNG bytes. The file goes in a folder of its own
/// that is made new for it, so nothing else can be waiting at its path.
fn take_picture(
    view: &Bound<'_, PyAny>,
    turn: &str,
    width: u32,
    height: u32,
) -> Result<Vec<u8>, CadError> {
    view.call_method0(turn).or_fail()?;
    view.call_method0("fitAll").or_fail()?;
    let stamp = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|time| time.as_nanos())
        .unwrap_or(0);
    let folder =
        std::env::temp_dir().join(format!("joinwright-view-{}-{stamp}", std::process::id()));
    std::fs::create_dir(&folder).map_err(|error| {
        CadError::failed(format!("couldn't make a folder for the picture: {error}"))
    })?;
    let file = folder.join("view.png");
    let saved = view
        .call_method1(
            "saveImage",
            (file.to_string_lossy().as_ref(), width, height, "White"),
        )
        .or_fail()
        .and_then(|_| {
            std::fs::read(&file)
                .map_err(|error| CadError::failed(format!("couldn't read the picture: {error}")))
        });
    let _ = std::fs::remove_dir_all(&folder);
    saved
}

/// The most of what `run_python` printed that is passed back, in bytes. Enough for any
/// answer an agent reads; a runaway loop printing gigabytes stays in FreeCAD.
const PRINTED_LIMIT: usize = 64 * 1024;

/// `text` cut to at most `limit` bytes, on a character boundary, saying it was cut.
fn cut(mut text: String, limit: usize) -> String {
    if text.len() <= limit {
        return text;
    }
    let mut end = limit;
    while !text.is_char_boundary(end) {
        end -= 1;
    }
    let total = text.len();
    text.truncate(end);
    text.push_str(&format!(
        "\n[cut here: it printed {total} bytes, and only the first {limit} are shown]"
    ));
    text
}
