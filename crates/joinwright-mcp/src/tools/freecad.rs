//! The general FreeCAD tools: documents, objects, shapes, booleans, edges, placement,
//! properties, measuring, export, a picture of the view, and undo. Each one checks its
//! arguments before FreeCAD sees them, then runs on FreeCAD's main thread, and each
//! change is one FreeCAD transaction, so one undo takes it back.

use crate::{Checked, JoinwrightServer, views};
use base64::Engine as _;
use joinwright_cad::{
    BooleanOp, BoundBox, Cad, CadError, CadErrorKind, CadExt, DocumentInfo, ExportFormat,
    ObjectInfo, Placement, Plane, PropertyValue, ShapeSpec, ViewDirection,
};
use rmcp::handler::server::wrapper::Parameters;
use rmcp::model::{CallToolResult, ContentBlock};
use rmcp::{tool, tool_router};
use serde::{Deserialize, Serialize};

/// The longest length, and the farthest coordinate from the origin, a tool takes: 100 m
/// in millimeters. Anything bigger is a slip of units, not a part.
const MAX_LENGTH: f64 = 100_000.0;
/// The longest name or label.
const MAX_NAME: usize = 200;
/// The fewest and most points in a profile.
const PROFILE_POINTS: std::ops::RangeInclusive<usize> = 3..=10_000;
/// The smallest and largest picture side, in pixels.
const IMAGE_SIDE: std::ops::RangeInclusive<u32> = 64..=4096;
/// The most objects, tools or edges one call takes.
const MAX_LIST: usize = 10_000;
/// The longest Python a call runs, in characters.
const MAX_CODE: usize = 100_000;

const DOCUMENT: &str = "The name of the open FreeCAD document to work in: the `name` list_documents or new_document returned, not its label.";
const OBJECT: &str = "The name of an object in the document, as list_objects shows it (such as Box001), not its label.";
const LABEL: &str = "A label for the new object, shown in FreeCAD's tree. Optional; FreeCAD picks one from the name if you leave it out. At most 200 characters.";

/// Arguments of tools that take nothing.
#[derive(Debug, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
struct NoArgs {}

/// Arguments of tools that take only a document.
#[derive(Debug, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
struct DocumentArgs {
    #[schemars(description = DOCUMENT)]
    document: String,
}

#[derive(Debug, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
struct NewDocumentArgs {
    /// The new document's label, such as "Kitchen unit". FreeCAD makes its name from
    /// it, keeping letters, digits and underscores; use the returned `name` after.
    name: String,
}

#[derive(Debug, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
struct OpenDocumentArgs {
    /// The absolute path of a FreeCAD file (.FCStd) on this computer.
    path: String,
}

#[derive(Debug, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
struct SaveDocumentArgs {
    #[schemars(description = DOCUMENT)]
    document: String,
    /// Where to save, as an absolute path ending in .FCStd. Leave it out to save to the
    /// file the document came from; a document never saved needs one.
    path: Option<String>,
}

#[derive(Debug, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
struct CloseDocumentArgs {
    #[schemars(description = DOCUMENT)]
    document: String,
    /// Close it even if it has changes that were never saved, losing them. Leave it
    /// out or false to be refused instead, so you can save_document first.
    discard_changes: Option<bool>,
}

#[derive(Debug, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
struct ObjectArgs {
    #[schemars(description = DOCUMENT)]
    document: String,
    #[schemars(description = OBJECT)]
    object: String,
}

#[derive(Debug, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
struct CreateShapeArgs {
    #[schemars(description = DOCUMENT)]
    document: String,
    /// The solid to make, by `kind`, with its sizes in millimeters.
    shape: ShapeSpec,
    #[schemars(description = LABEL)]
    label: Option<String>,
    /// Where to put it. Leave it out to put it at the origin, unturned. A box's corner
    /// and a cylinder's or cone's base center sit at `position`.
    placement: Option<Placement>,
}

#[derive(Debug, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
struct ExtrudeProfileArgs {
    #[schemars(description = DOCUMENT)]
    document: String,
    /// The outline as [first, second] coordinates in millimeters on `plane`, in order
    /// around the shape, 3 to 10000 points. It is closed for you; don't repeat the
    /// first point. It must not cross itself.
    points: Vec<[f64; 2]>,
    /// The plane the points are on, which also says which way the profile is
    /// extruded: xy points are (x, y) extruded along +Z, xz points are (x, z) along
    /// +Y, and yz points are (y, z) along +X.
    plane: Plane,
    /// How far to extrude, in millimeters, above 0.
    height: f64,
    #[schemars(description = LABEL)]
    label: Option<String>,
}

#[derive(Debug, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
struct BooleanArgs {
    #[schemars(description = DOCUMENT)]
    document: String,
    /// cut takes the tools away from the base, fuse joins them, common keeps only
    /// what they share.
    operation: BooleanOp,
    /// The name of the object to cut from or join to.
    base: String,
    /// The names of the other objects, at least one.
    tools: Vec<String>,
    #[schemars(description = LABEL)]
    label: Option<String>,
}

#[derive(Debug, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
struct FilletArgs {
    #[schemars(description = DOCUMENT)]
    document: String,
    #[schemars(description = OBJECT)]
    object: String,
    /// The radius in millimeters, above 0 and less than half the thinnest wall it
    /// rounds.
    radius: f64,
    /// The edges to round, numbered from 1 as FreeCAD numbers them (Edge1, Edge2 and
    /// so on). Leave it out to round every edge.
    edges: Option<Vec<u32>>,
}

#[derive(Debug, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
struct ChamferArgs {
    #[schemars(description = DOCUMENT)]
    document: String,
    #[schemars(description = OBJECT)]
    object: String,
    /// How far the bevel cuts into each face, in millimeters, above 0.
    size: f64,
    /// The edges to bevel, numbered from 1 as FreeCAD numbers them (Edge1, Edge2 and
    /// so on). Leave it out to bevel every edge.
    edges: Option<Vec<u32>>,
}

#[derive(Debug, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
struct SetPlacementArgs {
    #[schemars(description = DOCUMENT)]
    document: String,
    #[schemars(description = OBJECT)]
    object: String,
    /// The new placement, which replaces the old one: `position` in millimeters and
    /// `rotation` as an axis and an angle in degrees.
    placement: Placement,
}

#[derive(Debug, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
struct SetPropertyArgs {
    #[schemars(description = DOCUMENT)]
    document: String,
    #[schemars(description = OBJECT)]
    object: String,
    /// The property's name as get_object lists it, such as Length, Radius, Label or
    /// Visibility.
    property: String,
    /// The new value, with the same `type` get_object shows for the property.
    value: PropertyValue,
}

#[derive(Debug, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
struct DeleteObjectsArgs {
    #[schemars(description = DOCUMENT)]
    document: String,
    /// The names of the objects to delete. If any is missing, none is deleted.
    objects: Vec<String>,
}

#[derive(Debug, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
struct MeasureArgs {
    #[schemars(description = DOCUMENT)]
    document: String,
    #[schemars(description = OBJECT)]
    object: String,
    /// Another object's name. Give it to measure the shortest distance between the
    /// two; leave it out to measure `object` alone.
    to: Option<String>,
}

#[derive(Debug, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
struct ExportArgs {
    #[schemars(description = DOCUMENT)]
    document: String,
    /// The file format.
    format: ExportFormat,
    /// Where to write, as an absolute path ending in the format's extension (.step or
    /// .stp, .iges or .igs, .stl, .obj, .brep or .brp). A file already there is replaced.
    path: String,
    /// The names of the objects to export. Leave it out to export every visible shape.
    objects: Option<Vec<String>>,
}

#[derive(Debug, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
struct ViewImageArgs {
    #[schemars(description = DOCUMENT)]
    document: String,
    /// Which way to look. Leave it out for isometric.
    direction: Option<ViewDirection>,
    /// The picture's width in pixels, 64 to 4096. Leave it out for 800.
    width: Option<u32>,
    /// The picture's height in pixels, 64 to 4096. Leave it out for 600.
    height: Option<u32>,
}

#[derive(Debug, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
struct RunPythonArgs {
    /// The Python to run in FreeCAD, at most 100000 characters. What it prints is
    /// returned.
    code: String,
}

/// Arguments that also have to be within bounds, beyond their types.
trait Bounded {
    /// Refuses the first argument out of bounds, naming it.
    fn check(&self) -> Result<(), CallToolResult>;
}

/// Arguments read and checked, or the tool error to return.
fn accept<T: Bounded>(args: Result<T, String>) -> Result<T, CallToolResult> {
    let args = args.map_err(|error| views::invalid_arguments(&error))?;
    args.check()?;
    Ok(args)
}

fn name(field: &str, value: &str) -> Result<(), CallToolResult> {
    if value.trim().is_empty() {
        return Err(views::bad_field(field, "is blank"));
    }
    if value.chars().count() > MAX_NAME {
        return Err(views::bad_field(
            field,
            format_args!("is longer than {MAX_NAME} characters"),
        ));
    }
    Ok(())
}

fn names(field: &str, values: &[String]) -> Result<(), CallToolResult> {
    if values.is_empty() {
        return Err(views::bad_field(field, "is empty; give at least one name"));
    }
    if values.len() > MAX_LIST {
        return Err(views::bad_field(
            field,
            format_args!("has more than {MAX_LIST} names"),
        ));
    }
    for (index, value) in values.iter().enumerate() {
        name(&format!("{field}[{index}]"), value)?;
    }
    Ok(())
}

fn label(value: &Option<String>) -> Result<(), CallToolResult> {
    value
        .as_deref()
        .map_or(Ok(()), |value| name("label", value))
}

/// A length that must be above 0, such as a size or a radius.
fn length(field: &str, value: f64) -> Result<(), CallToolResult> {
    if !(value.is_finite() && value > 0.0) {
        return Err(views::bad_field(
            field,
            format_args!("must be a length above 0 mm, not {value}"),
        ));
    }
    if value > MAX_LENGTH {
        return Err(views::bad_field(
            field,
            format_args!(
                "must be at most {MAX_LENGTH} mm (100 m), not {value}; lengths are millimeters"
            ),
        ));
    }
    Ok(())
}

/// A coordinate or other length that may be 0 or below.
fn coordinate(field: &str, value: f64) -> Result<(), CallToolResult> {
    if !value.is_finite() || value.abs() > MAX_LENGTH {
        return Err(views::bad_field(
            field,
            format_args!(
                "must be from -{MAX_LENGTH} to {MAX_LENGTH} mm (100 m), not {value}; lengths are millimeters"
            ),
        ));
    }
    Ok(())
}

fn vector(field: &str, value: &joinwright_cad::Vector) -> Result<(), CallToolResult> {
    coordinate(&format!("{field}.x"), value.x)?;
    coordinate(&format!("{field}.y"), value.y)?;
    coordinate(&format!("{field}.z"), value.z)
}

fn placement(field: &str, value: &Placement) -> Result<(), CallToolResult> {
    vector(&format!("{field}.position"), &value.position)?;
    let axis = &value.rotation.axis;
    let axis_field = format!("{field}.rotation.axis");
    for (part, number) in [("x", axis.x), ("y", axis.y), ("z", axis.z)] {
        if !number.is_finite() {
            return Err(views::bad_field(
                &format!("{axis_field}.{part}"),
                "must be a finite number",
            ));
        }
    }
    if axis.x == 0.0 && axis.y == 0.0 && axis.z == 0.0 {
        return Err(views::bad_field(
            &axis_field,
            "is zero; give a direction to turn about, such as {\"x\": 0, \"y\": 0, \"z\": 1}",
        ));
    }
    let angle = value.rotation.angle;
    if !angle.is_finite() || angle.abs() > 360.0 {
        return Err(views::bad_field(
            &format!("{field}.rotation.angle"),
            format_args!("must be from -360 to 360 degrees, not {angle}"),
        ));
    }
    Ok(())
}

fn path(field: &str, value: &str) -> Result<(), CallToolResult> {
    if value.trim().is_empty() {
        return Err(views::bad_field(field, "is blank"));
    }
    if !std::path::Path::new(value).is_absolute() {
        return Err(views::bad_field(
            field,
            format_args!("must be an absolute path on this computer, not {value:?}"),
        ));
    }
    // Network shares (\\server\share) and device paths (\\?\, \\.\) reach beyond
    // this computer's own folders, or past the checks Windows makes on paths.
    if value.starts_with(r"\\") || value.starts_with("//") {
        return Err(views::bad_field(
            field,
            format_args!(
                "must be a path on this computer's own drives, not a network share or device path like {value:?}"
            ),
        ));
    }
    Ok(())
}

fn edges(value: &Option<Vec<u32>>) -> Result<(), CallToolResult> {
    let Some(edges) = value else {
        return Ok(());
    };
    if edges.is_empty() {
        return Err(views::bad_field(
            "edges",
            "is empty; leave it out to take every edge",
        ));
    }
    if edges.len() > MAX_LIST {
        return Err(views::bad_field(
            "edges",
            format_args!("has more than {MAX_LIST} edges"),
        ));
    }
    match edges.iter().position(|&edge| edge == 0) {
        Some(index) => Err(views::bad_field(
            &format!("edges[{index}]"),
            "is 0; edges are numbered from 1",
        )),
        None => Ok(()),
    }
}

impl Bounded for NoArgs {
    fn check(&self) -> Result<(), CallToolResult> {
        Ok(())
    }
}

impl Bounded for DocumentArgs {
    fn check(&self) -> Result<(), CallToolResult> {
        name("document", &self.document)
    }
}

impl Bounded for NewDocumentArgs {
    fn check(&self) -> Result<(), CallToolResult> {
        name("name", &self.name)
    }
}

impl Bounded for OpenDocumentArgs {
    fn check(&self) -> Result<(), CallToolResult> {
        path("path", &self.path)
    }
}

impl Bounded for SaveDocumentArgs {
    fn check(&self) -> Result<(), CallToolResult> {
        name("document", &self.document)?;
        self.path
            .as_deref()
            .map_or(Ok(()), |value| path("path", value))
    }
}

impl Bounded for CloseDocumentArgs {
    fn check(&self) -> Result<(), CallToolResult> {
        name("document", &self.document)
    }
}

impl Bounded for ObjectArgs {
    fn check(&self) -> Result<(), CallToolResult> {
        name("document", &self.document)?;
        name("object", &self.object)
    }
}

impl Bounded for CreateShapeArgs {
    fn check(&self) -> Result<(), CallToolResult> {
        name("document", &self.document)?;
        match self.shape {
            ShapeSpec::Box {
                length: l,
                width,
                height,
            } => {
                length("shape.length", l)?;
                length("shape.width", width)?;
                length("shape.height", height)?;
            }
            ShapeSpec::Cylinder { radius, height } => {
                length("shape.radius", radius)?;
                length("shape.height", height)?;
            }
            ShapeSpec::Sphere { radius } => length("shape.radius", radius)?,
            ShapeSpec::Cone {
                radius1,
                radius2,
                height,
            } => {
                // One end of a cone may come to a point.
                if radius1 != 0.0 {
                    length("shape.radius1", radius1)?;
                }
                if radius2 != 0.0 {
                    length("shape.radius2", radius2)?;
                }
                if radius1 == 0.0 && radius2 == 0.0 {
                    return Err(views::bad_field(
                        "shape.radius1",
                        "and `shape.radius2` are both 0; at most one end of a cone can be a point",
                    ));
                }
                length("shape.height", height)?;
            }
            ShapeSpec::Torus { radius1, radius2 } => {
                length("shape.radius1", radius1)?;
                length("shape.radius2", radius2)?;
            }
        }
        label(&self.label)?;
        self.placement
            .as_ref()
            .map_or(Ok(()), |value| placement("placement", value))
    }
}

impl Bounded for ExtrudeProfileArgs {
    fn check(&self) -> Result<(), CallToolResult> {
        name("document", &self.document)?;
        if !PROFILE_POINTS.contains(&self.points.len()) {
            return Err(views::bad_field(
                "points",
                format_args!(
                    "has {} points; a profile needs {} to {}",
                    self.points.len(),
                    PROFILE_POINTS.start(),
                    PROFILE_POINTS.end()
                ),
            ));
        }
        for (index, [first, second]) in self.points.iter().enumerate() {
            coordinate(&format!("points[{index}]"), *first)?;
            coordinate(&format!("points[{index}]"), *second)?;
        }
        length("height", self.height)?;
        label(&self.label)
    }
}

impl Bounded for BooleanArgs {
    fn check(&self) -> Result<(), CallToolResult> {
        name("document", &self.document)?;
        name("base", &self.base)?;
        names("tools", &self.tools)?;
        label(&self.label)
    }
}

impl Bounded for FilletArgs {
    fn check(&self) -> Result<(), CallToolResult> {
        name("document", &self.document)?;
        name("object", &self.object)?;
        length("radius", self.radius)?;
        edges(&self.edges)
    }
}

impl Bounded for ChamferArgs {
    fn check(&self) -> Result<(), CallToolResult> {
        name("document", &self.document)?;
        name("object", &self.object)?;
        length("size", self.size)?;
        edges(&self.edges)
    }
}

impl Bounded for SetPlacementArgs {
    fn check(&self) -> Result<(), CallToolResult> {
        name("document", &self.document)?;
        name("object", &self.object)?;
        placement("placement", &self.placement)
    }
}

impl Bounded for SetPropertyArgs {
    fn check(&self) -> Result<(), CallToolResult> {
        name("document", &self.document)?;
        name("object", &self.object)?;
        name("property", &self.property)?;
        if self.property == "JoinwrightProject" {
            return Err(views::bad_field(
                "property",
                "is the furniture design, which only the furniture tools change, so it stays a design they can read; use add_carcass, update_carcass, rename_piece, remove_piece or import_project",
            ));
        }
        match &self.value {
            PropertyValue::Number(number) | PropertyValue::Angle(number) if !number.is_finite() => {
                Err(views::bad_field("value", "must be a finite number"))
            }
            PropertyValue::Length(value) if !(value.is_finite() && *value >= 0.0) => {
                Err(views::bad_field(
                    "value",
                    format_args!(
                        "must be a length of 0 mm or more, not {value}; for a distance that can be negative use type `number`"
                    ),
                ))
            }
            PropertyValue::Length(value) if *value > MAX_LENGTH => Err(views::bad_field(
                "value",
                format_args!("must be at most {MAX_LENGTH} mm (100 m), not {value}"),
            )),
            PropertyValue::Text(text) if text.chars().count() > MAX_CODE => Err(views::bad_field(
                "value",
                format_args!("is longer than {MAX_CODE} characters"),
            )),
            PropertyValue::Vector(value) => vector("value", value),
            PropertyValue::Color(rgb) if rgb.iter().any(|c| !(0.0..=1.0).contains(c)) => {
                Err(views::bad_field(
                    "value",
                    "color components are red, green and blue, each from 0 to 1",
                ))
            }
            PropertyValue::Placement(value) => placement("value", value),
            PropertyValue::Other(_) => Err(views::bad_field(
                "value",
                "has type `other`, which FreeCAD shows but can't be set; use one of the other types",
            )),
            _ => Ok(()),
        }
    }
}

impl Bounded for DeleteObjectsArgs {
    fn check(&self) -> Result<(), CallToolResult> {
        name("document", &self.document)?;
        names("objects", &self.objects)
    }
}

impl Bounded for MeasureArgs {
    fn check(&self) -> Result<(), CallToolResult> {
        name("document", &self.document)?;
        name("object", &self.object)?;
        self.to.as_deref().map_or(Ok(()), |value| name("to", value))
    }
}

impl Bounded for ExportArgs {
    fn check(&self) -> Result<(), CallToolResult> {
        name("document", &self.document)?;
        path("path", &self.path)?;
        let extensions: &[&str] = match self.format {
            ExportFormat::Step => &["step", "stp"],
            ExportFormat::Iges => &["iges", "igs"],
            ExportFormat::Stl => &["stl"],
            ExportFormat::Obj => &["obj"],
            ExportFormat::Brep => &["brep", "brp"],
        };
        let extension = std::path::Path::new(&self.path)
            .extension()
            .and_then(|extension| extension.to_str())
            .unwrap_or_default()
            .to_ascii_lowercase();
        if !extensions.contains(&extension.as_str()) {
            let wanted: Vec<String> = extensions.iter().map(|e| format!(".{e}")).collect();
            return Err(views::bad_field(
                "path",
                format_args!(
                    "must end in {} for this format, so the file's name says what it holds",
                    wanted.join(" or ")
                ),
            ));
        }
        self.objects
            .as_deref()
            .map_or(Ok(()), |value| names("objects", value))
    }
}

impl Bounded for ViewImageArgs {
    fn check(&self) -> Result<(), CallToolResult> {
        name("document", &self.document)?;
        for (field, side) in [("width", self.width), ("height", self.height)] {
            if let Some(side) = side
                && !IMAGE_SIDE.contains(&side)
            {
                return Err(views::bad_field(
                    field,
                    format_args!(
                        "must be from {} to {} pixels, not {side}",
                        IMAGE_SIDE.start(),
                        IMAGE_SIDE.end()
                    ),
                ));
            }
        }
        Ok(())
    }
}

impl Bounded for RunPythonArgs {
    fn check(&self) -> Result<(), CallToolResult> {
        if self.code.trim().is_empty() {
            return Err(views::bad_field("code", "is blank"));
        }
        if self.code.chars().count() > MAX_CODE {
            return Err(views::bad_field(
                "code",
                format_args!("is longer than {MAX_CODE} characters"),
            ));
        }
        Ok(())
    }
}

/// The open documents.
#[derive(Serialize)]
struct Documents {
    documents: Vec<DocumentInfo>,
}

/// A document's objects.
#[derive(Serialize)]
struct Objects<'a> {
    document: &'a str,
    objects: Vec<ObjectInfo>,
}

#[derive(Serialize)]
struct Closed {
    closed: String,
}

#[derive(Serialize)]
struct Deleted {
    deleted: Vec<String>,
}

#[derive(Serialize)]
struct PythonOutput {
    output: String,
}

/// "100 x 60 x 40 mm", or nothing for an object without a shape.
fn size(bounds: &Option<BoundBox>) -> String {
    match bounds {
        Some(bounds) => {
            let size = bounds.size();
            format!(", {} x {} x {} mm", size.x, size.y, size.z)
        }
        None => String::new(),
    }
}

/// One line about an object a tool made or changed.
fn object_summary(verb: &str, object: &ObjectInfo) -> String {
    format!(
        "{verb} {} ({:?}, {}{}).",
        object.name,
        object.label,
        object.type_id,
        size(&object.bounds)
    )
}

fn document_summary(verb: &str, document: &DocumentInfo) -> String {
    let file = match &document.file {
        Some(file) => format!(", file {file}"),
        None => ", never saved".to_string(),
    };
    format!(
        "{verb} document {} ({:?}), {} objects{file}{}.",
        document.name,
        document.label,
        document.objects,
        if document.modified {
            ", with unsaved changes"
        } else {
            ""
        }
    )
}

/// The open document called `name`, for tools that return it after doing something.
fn document_info(cad: &mut dyn Cad, name: &str) -> Result<DocumentInfo, CadError> {
    cad.documents()?
        .into_iter()
        .find(|document| document.name == name)
        .ok_or_else(|| CadError::no_document(name))
}

impl JoinwrightServer {
    /// Runs `job` on FreeCAD's main thread and turns what it gives into a tool result
    /// with `done`. FreeCAD's errors become tool errors with their codes.
    async fn on_freecad<T: Send + 'static>(
        &self,
        job: impl FnOnce(&mut dyn Cad) -> Result<T, CadError> + Send + 'static,
        done: impl FnOnce(T) -> CallToolResult,
    ) -> CallToolResult {
        match self.cad.run(job).await {
            Ok(Ok(value)) => done(value),
            Ok(Err(error)) | Err(error) => views::cad_error(&error),
        }
    }

    /// Runs `change` on `document` as one FreeCAD transaction called `title`: all of it
    /// is kept, or on an error none of it.
    async fn in_transaction<T: Send + 'static>(
        &self,
        document: String,
        title: String,
        change: impl FnOnce(&mut dyn Cad, &str) -> Result<T, CadError> + Send + 'static,
        done: impl FnOnce(T) -> CallToolResult,
    ) -> CallToolResult {
        self.on_freecad(
            move |cad| cad.transaction(&document, &title, |cad| change(cad, &document)),
            done,
        )
        .await
    }

    /// The made or changed object, with a line saying so.
    fn object_result(verb: &'static str) -> impl FnOnce(ObjectInfo) -> CallToolResult {
        move |object| views::summarized(object_summary(verb, &object), &object)
    }
}

/// Reads and checks a tool's arguments, or returns the tool error from the tool.
macro_rules! accept {
    ($args:expr) => {
        match accept($args) {
            Ok(args) => args,
            Err(refused) => return refused,
        }
    };
}

#[tool_router(router = freecad_tools, vis = "pub(crate)")]
impl JoinwrightServer {
    #[tool(
        description = "The FreeCAD documents that are open. Call this first: every other tool takes a document's `name` from here. Returns `documents`, each with its `name`, `label`, `file` (null if never saved), `modified` (unsaved changes) and its number of `objects`. If there are none, make one with new_document or open one with open_document.",
        annotations(read_only_hint = true, idempotent_hint = true, open_world_hint = false)
    )]
    async fn list_documents(
        &self,
        Parameters(Checked(args)): Parameters<Checked<NoArgs>>,
    ) -> CallToolResult {
        let _ = accept!(args);
        self.on_freecad(
            |cad| cad.documents(),
            |documents| {
                let names: Vec<&str> = documents.iter().map(|d| d.name.as_str()).collect();
                let summary = if names.is_empty() {
                    "No documents are open; make one with new_document.".to_string()
                } else {
                    format!("{} open: {}.", names.len(), names.join(", "))
                };
                views::summarized(summary, &Documents { documents })
            },
        )
        .await
    }

    #[tool(
        description = "Make a new, empty FreeCAD document. Returns the document with its `name`, which every other tool takes; FreeCAD makes the name from the label you give (\"Kitchen unit\" becomes Kitchen_unit, and a taken name gets a number). It is not saved until save_document.",
        annotations(
            read_only_hint = false,
            destructive_hint = false,
            idempotent_hint = false,
            open_world_hint = false
        )
    )]
    async fn new_document(
        &self,
        Parameters(Checked(args)): Parameters<Checked<NewDocumentArgs>>,
    ) -> CallToolResult {
        let args = accept!(args);
        self.on_freecad(
            move |cad| cad.new_document(&args.name),
            |document| views::summarized(document_summary("Made", &document), &document),
        )
        .await
    }

    #[tool(
        description = "Open a FreeCAD file (.FCStd) from an absolute path on this computer. Returns the document with its `name`, which the other tools take. Opening a file that is already open returns that document. A furniture design saved in the file comes with it, for get_design.",
        annotations(
            read_only_hint = false,
            destructive_hint = false,
            idempotent_hint = true,
            open_world_hint = false
        )
    )]
    async fn open_document(
        &self,
        Parameters(Checked(args)): Parameters<Checked<OpenDocumentArgs>>,
    ) -> CallToolResult {
        let args = accept!(args);
        self.on_freecad(
            move |cad| cad.open_document(&args.path),
            |document| views::summarized(document_summary("Opened", &document), &document),
        )
        .await
    }

    #[tool(
        description = "Save a document, with its furniture design, to an .FCStd file. With no `path` it saves to the file it came from; a document never saved needs an absolute `path`, and a file already there is replaced. Returns the document with its `file`, and `modified` false.",
        annotations(
            read_only_hint = false,
            destructive_hint = true,
            idempotent_hint = true,
            open_world_hint = false
        )
    )]
    async fn save_document(
        &self,
        Parameters(Checked(args)): Parameters<Checked<SaveDocumentArgs>>,
    ) -> CallToolResult {
        let args = accept!(args);
        self.on_freecad(
            move |cad| cad.save_document(&args.document, args.path.as_deref()),
            |document| views::summarized(document_summary("Saved", &document), &document),
        )
        .await
    }

    #[tool(
        description = "Close a document. A document with unsaved changes is refused with NOT_POSSIBLE unless `discard_changes` is true, so call save_document first to keep them. Closing can't be undone. Returns the `closed` document's name.",
        annotations(
            read_only_hint = false,
            destructive_hint = true,
            idempotent_hint = false,
            open_world_hint = false
        )
    )]
    async fn close_document(
        &self,
        Parameters(Checked(args)): Parameters<Checked<CloseDocumentArgs>>,
    ) -> CallToolResult {
        let args = accept!(args);
        let discard = args.discard_changes.unwrap_or(false);
        self.on_freecad(
            move |cad| {
                let document = document_info(cad, &args.document)?;
                if document.modified && !discard {
                    return Err(CadError::new(
                        CadErrorKind::NotPossible,
                        format!(
                            "document {} has unsaved changes; save it with save_document, or pass discard_changes true to lose them",
                            document.name
                        ),
                    ));
                }
                cad.close_document(&document.name)?;
                Ok(document.name)
            },
            |closed| views::summarized(format!("Closed {closed}."), &Closed { closed }),
        )
        .await
    }

    #[tool(
        description = "Every object in a document. Returns `objects`, each with its `name` (what the other tools take), `label`, `type_id` (such as Part::Box), `parent` group, whether it is `visible`, and its `bounds` in millimeters (min and max corners; null for objects without a shape, such as groups). Call this to find the objects to change, and after changes to see the result.",
        annotations(read_only_hint = true, idempotent_hint = true, open_world_hint = false)
    )]
    async fn list_objects(
        &self,
        Parameters(Checked(args)): Parameters<Checked<DocumentArgs>>,
    ) -> CallToolResult {
        let args = accept!(args);
        let document = args.document.clone();
        self.on_freecad(
            move |cad| cad.objects(&args.document),
            move |objects| {
                let summary = format!("{} objects in {document}.", objects.len());
                views::summarized(
                    summary,
                    &Objects {
                        document: &document,
                        objects,
                    },
                )
            },
        )
        .await
    }

    #[tool(
        description = "One object in detail. Returns what list_objects shows for it, plus its `placement` (position in millimeters, rotation axis and angle in degrees), `volume` in cubic millimeters, `area` in square millimeters, and its `properties`, each as {type, value} with the same types set_property takes. Lengths are millimeters. Call list_objects first for the name.",
        annotations(read_only_hint = true, idempotent_hint = true, open_world_hint = false)
    )]
    async fn get_object(
        &self,
        Parameters(Checked(args)): Parameters<Checked<ObjectArgs>>,
    ) -> CallToolResult {
        let args = accept!(args);
        self.on_freecad(
            move |cad| cad.object(&args.document, &args.object),
            |detail| {
                let summary = object_summary("Object", &detail.info);
                views::summarized(summary, &detail)
            },
        )
        .await
    }

    #[tool(
        description = "Make a solid: a box, cylinder, sphere, cone or torus, with its sizes in millimeters, an optional label, and an optional placement (position in millimeters, rotation in degrees). Returns the new object with its `name`, which boolean, fillet, chamfer, set_placement and the other tools take, and its bounds. One undo step. If a call times out, call list_objects before trying again, because the shape may have been made.",
        annotations(
            read_only_hint = false,
            destructive_hint = false,
            idempotent_hint = false,
            open_world_hint = false
        )
    )]
    async fn create_shape(
        &self,
        Parameters(Checked(args)): Parameters<Checked<CreateShapeArgs>>,
    ) -> CallToolResult {
        let args = accept!(args);
        let title = "Make shape".to_string();
        self.in_transaction(
            args.document,
            title,
            move |cad, document| {
                cad.create_shape(
                    document,
                    &args.shape,
                    args.label.as_deref(),
                    args.placement.as_ref(),
                )
            },
            Self::object_result("Made"),
        )
        .await
    }

    #[tool(
        description = "Make a solid by drawing a flat outline and pushing it straight out, like a bracket, a profile or a shaped panel. The points are millimeters on the chosen plane, and `height` is how far to extrude in millimeters. Returns the new object with its `name` and bounds. Cut holes in it after with create_shape and boolean. One undo step. If a call times out, call list_objects before trying again.",
        annotations(
            read_only_hint = false,
            destructive_hint = false,
            idempotent_hint = false,
            open_world_hint = false
        )
    )]
    async fn extrude_profile(
        &self,
        Parameters(Checked(args)): Parameters<Checked<ExtrudeProfileArgs>>,
    ) -> CallToolResult {
        let args = accept!(args);
        self.in_transaction(
            args.document,
            "Extrude profile".to_string(),
            move |cad, document| {
                cad.extrude_profile(
                    document,
                    &args.points,
                    args.plane,
                    args.height,
                    args.label.as_deref(),
                )
            },
            Self::object_result("Made"),
        )
        .await
    }

    #[tool(
        description = "Cut, fuse or intersect solids, keeping the result parametric: changing an input later changes the result. Make the base and the tools first with create_shape or extrude_profile, placed where they overlap. The inputs are hidden, not deleted. Returns the new object with its `name` and bounds. One undo step. If a call times out, call list_objects before trying again.",
        annotations(
            read_only_hint = false,
            destructive_hint = false,
            idempotent_hint = false,
            open_world_hint = false
        )
    )]
    async fn boolean(
        &self,
        Parameters(Checked(args)): Parameters<Checked<BooleanArgs>>,
    ) -> CallToolResult {
        let args = accept!(args);
        let title = match args.operation {
            BooleanOp::Cut => "Cut",
            BooleanOp::Fuse => "Fuse",
            BooleanOp::Common => "Common",
        };
        self.in_transaction(
            args.document,
            title.to_string(),
            move |cad, document| {
                cad.boolean(
                    document,
                    args.operation,
                    &args.base,
                    &args.tools,
                    args.label.as_deref(),
                )
            },
            Self::object_result("Made"),
        )
        .await
    }

    #[tool(
        description = "Round the edges of a solid with a radius in millimeters: every edge, or the edges you number from 1 (Edge1, Edge2 and so on). The result is a new object and the original is hidden. A radius too big for the solid is refused with NOT_POSSIBLE; try a smaller one. Returns the new object with its `name` and bounds. One undo step. If the call times out, call list_objects before trying again, because the change may have been made.",
        annotations(
            read_only_hint = false,
            destructive_hint = false,
            idempotent_hint = false,
            open_world_hint = false
        )
    )]
    async fn fillet(
        &self,
        Parameters(Checked(args)): Parameters<Checked<FilletArgs>>,
    ) -> CallToolResult {
        let args = accept!(args);
        self.in_transaction(
            args.document,
            "Fillet".to_string(),
            move |cad, document| {
                cad.fillet(
                    document,
                    &args.object,
                    args.edges.as_deref(),
                    args.radius,
                    false,
                )
            },
            Self::object_result("Made"),
        )
        .await
    }

    #[tool(
        description = "Bevel the edges of a solid by a size in millimeters: every edge, or the edges you number from 1 (Edge1, Edge2 and so on). The result is a new object and the original is hidden. A size too big for the solid is refused with NOT_POSSIBLE. Returns the new object with its `name` and bounds. One undo step. If the call times out, call list_objects before trying again, because the change may have been made.",
        annotations(
            read_only_hint = false,
            destructive_hint = false,
            idempotent_hint = false,
            open_world_hint = false
        )
    )]
    async fn chamfer(
        &self,
        Parameters(Checked(args)): Parameters<Checked<ChamferArgs>>,
    ) -> CallToolResult {
        let args = accept!(args);
        self.in_transaction(
            args.document,
            "Chamfer".to_string(),
            move |cad, document| {
                cad.fillet(
                    document,
                    &args.object,
                    args.edges.as_deref(),
                    args.size,
                    true,
                )
            },
            Self::object_result("Made"),
        )
        .await
    }

    #[tool(
        description = "Move and turn an object by giving its whole new placement: `position` in millimeters and `rotation` as an axis and an angle in degrees, turning about the object's own origin. Call get_object first to see the current placement. Returns the object with its new bounds. One undo step. If the call times out, call list_objects before trying again, because the change may have been made.",
        annotations(
            read_only_hint = false,
            destructive_hint = false,
            idempotent_hint = true,
            open_world_hint = false
        )
    )]
    async fn set_placement(
        &self,
        Parameters(Checked(args)): Parameters<Checked<SetPlacementArgs>>,
    ) -> CallToolResult {
        let args = accept!(args);
        let title = format!("Move {}", args.object);
        self.in_transaction(
            args.document,
            title,
            move |cad, document| cad.set_placement(document, &args.object, &args.placement),
            Self::object_result("Moved"),
        )
        .await
    }

    #[tool(
        description = "Change one property of an object, such as a box's Length, a cylinder's Radius, its Label or its Visibility. Call get_object first: it lists the properties with their types, and the value must have the same type. Lengths are millimeters and angles degrees. Returns the object in detail, as get_object does. One undo step. Don't use this on Joinwright's furniture boards; change the furniture with update_carcass. If the call times out, call list_objects before trying again, because the change may have been made.",
        annotations(
            read_only_hint = false,
            destructive_hint = false,
            idempotent_hint = true,
            open_world_hint = false
        )
    )]
    async fn set_property(
        &self,
        Parameters(Checked(args)): Parameters<Checked<SetPropertyArgs>>,
    ) -> CallToolResult {
        let args = accept!(args);
        let title = format!("Set {}.{}", args.object, args.property);
        self.in_transaction(
            args.document,
            title,
            move |cad, document| {
                cad.set_property(document, &args.object, &args.property, &args.value)
            },
            |detail| {
                let summary = object_summary("Changed", &detail.info);
                views::summarized(summary, &detail)
            },
        )
        .await
    }

    #[tool(
        description = "Delete objects from a document by name. All of them go or, if any is missing, none. Returns the names `deleted`. One undo step, so undo brings them back. Remove furniture with remove_piece instead. If the call times out, call list_objects before trying again, because the change may have been made.",
        annotations(
            read_only_hint = false,
            destructive_hint = true,
            idempotent_hint = false,
            open_world_hint = false
        )
    )]
    async fn delete_objects(
        &self,
        Parameters(Checked(args)): Parameters<Checked<DeleteObjectsArgs>>,
    ) -> CallToolResult {
        let args = accept!(args);
        let deleted = args.objects.clone();
        self.in_transaction(
            args.document,
            "Delete objects".to_string(),
            move |cad, document| cad.delete_objects(document, &args.objects),
            move |()| {
                let summary = format!("Deleted {}.", deleted.join(", "));
                views::summarized(summary, &Deleted { deleted })
            },
        )
        .await
    }

    #[tool(
        description = "Measure an object, or the distance between two. Returns, for one object, kind `size`: its `bounds`, `size` along x, y and z in millimeters, `volume` in cubic millimeters and `area` in square millimeters; with `to`, kind `distance`: the shortest `distance` in millimeters and the nearest points `from` and `to`. Changes nothing.",
        annotations(read_only_hint = true, idempotent_hint = true, open_world_hint = false)
    )]
    async fn measure(
        &self,
        Parameters(Checked(args)): Parameters<Checked<MeasureArgs>>,
    ) -> CallToolResult {
        let args = accept!(args);
        self.on_freecad(
            move |cad| cad.measure(&args.document, &args.object, args.to.as_deref()),
            |measurement| {
                let summary = match &measurement {
                    joinwright_cad::Measurement::Size { size, .. } => {
                        format!("Size {} x {} x {} mm.", size.x, size.y, size.z)
                    }
                    joinwright_cad::Measurement::Distance { distance, .. } => {
                        format!("{distance} mm apart.")
                    }
                };
                views::summarized(summary, &measurement)
            },
        )
        .await
    }

    #[tool(
        description = "Write objects to a file for other programs: STEP or IGES for CAD, STL or OBJ for 3D printing and rendering, BREP for OpenCascade. Give an absolute path whose extension fits the format; a file already there is replaced. Leave out `objects` to export every visible shape. Returns the `path`, `format` and the `objects` written. The document does not change.",
        annotations(
            read_only_hint = false,
            destructive_hint = true,
            idempotent_hint = true,
            open_world_hint = false
        )
    )]
    async fn export(
        &self,
        Parameters(Checked(args)): Parameters<Checked<ExportArgs>>,
    ) -> CallToolResult {
        let args = accept!(args);
        self.on_freecad(
            move |cad| {
                cad.export(
                    &args.document,
                    args.objects.as_deref(),
                    args.format,
                    &args.path,
                )
            },
            |written| {
                let summary = format!(
                    "Wrote {} objects to {}.",
                    written.objects.len(),
                    written.path
                );
                views::summarized(summary, &written)
            },
        )
        .await
    }

    #[tool(
        description = "A picture of a document as FreeCAD's 3D view shows it, fitted to the visible objects, looking from a direction (isometric unless you say). Returns a PNG image, 800 by 600 pixels unless you give a width and height from 64 to 4096. Only works while FreeCAD has its window open; without it the error is NO_GUI, so read list_objects and measure instead. Changes nothing.",
        annotations(read_only_hint = true, idempotent_hint = true, open_world_hint = false)
    )]
    async fn view_image(
        &self,
        Parameters(Checked(args)): Parameters<Checked<ViewImageArgs>>,
    ) -> CallToolResult {
        let args = accept!(args);
        let direction = args.direction.unwrap_or(ViewDirection::Isometric);
        let (width, height) = (args.width.unwrap_or(800), args.height.unwrap_or(600));
        self.on_freecad(
            move |cad| cad.view_image(&args.document, direction, width, height),
            move |png| {
                let data = base64::engine::general_purpose::STANDARD.encode(png);
                CallToolResult::success(vec![
                    ContentBlock::text(format!(
                        "The {direction:?} view, {width} by {height} pixels."
                    )),
                    ContentBlock::image(data, "image/png"),
                ])
            },
        )
        .await
    }

    #[tool(
        description = "Take back the last change in a document: one call of a changing tool, a furniture change included, or one step the user made in FreeCAD. NOT_POSSIBLE if there is nothing to undo. Returns the document as list_documents shows it. redo puts it back. If the call times out, call list_documents before trying again, because the step may have been taken.",
        annotations(
            read_only_hint = false,
            destructive_hint = true,
            idempotent_hint = false,
            open_world_hint = false
        )
    )]
    async fn undo(
        &self,
        Parameters(Checked(args)): Parameters<Checked<DocumentArgs>>,
    ) -> CallToolResult {
        let args = accept!(args);
        self.on_freecad(
            move |cad| {
                cad.undo(&args.document)?;
                document_info(cad, &args.document)
            },
            |document| {
                views::summarized(document_summary("Undid one step in", &document), &document)
            },
        )
        .await
    }

    #[tool(
        description = "Put back the last change undo took back in a document. NOT_POSSIBLE if there is nothing to redo; any new change after an undo clears what redo could put back. Returns the document as list_documents shows it. If the call times out, call list_documents before trying again, because the step may have been taken.",
        annotations(
            read_only_hint = false,
            destructive_hint = false,
            idempotent_hint = false,
            open_world_hint = false
        )
    )]
    async fn redo(
        &self,
        Parameters(Checked(args)): Parameters<Checked<DocumentArgs>>,
    ) -> CallToolResult {
        let args = accept!(args);
        self.on_freecad(
            move |cad| {
                cad.redo(&args.document)?;
                document_info(cad, &args.document)
            },
            |document| {
                views::summarized(document_summary("Redid one step in", &document), &document)
            },
        )
        .await
    }

    #[tool(
        description = "Recompute a document, rebuilding every object whose inputs changed. The tools already recompute after each change, so call this only when list_objects or get_object looks out of date, such as after the user edited something in FreeCAD. Returns the document as list_documents shows it.",
        annotations(
            read_only_hint = false,
            destructive_hint = false,
            idempotent_hint = true,
            open_world_hint = false
        )
    )]
    async fn recompute(
        &self,
        Parameters(Checked(args)): Parameters<Checked<DocumentArgs>>,
    ) -> CallToolResult {
        let args = accept!(args);
        self.on_freecad(
            move |cad| {
                cad.recompute(&args.document)?;
                document_info(cad, &args.document)
            },
            |document| views::summarized(document_summary("Recomputed", &document), &document),
        )
        .await
    }

    #[tool(
        description = "Run Python inside FreeCAD, with FreeCAD's whole Python API and the user's permissions on this computer. Only offered because the user turned it on. Prefer the other tools: they check their arguments, and each of their changes is one undo step, while Python's changes are not checked or grouped. Returns the `output` the code printed. Lengths in FreeCAD's API are millimeters and angles in its Rotation are degrees.",
        annotations(
            read_only_hint = false,
            destructive_hint = true,
            idempotent_hint = false,
            open_world_hint = true
        )
    )]
    async fn run_python(
        &self,
        Parameters(Checked(args)): Parameters<Checked<RunPythonArgs>>,
    ) -> CallToolResult {
        let args = accept!(args);
        self.on_freecad(
            move |cad| cad.run_python(&args.code),
            |output| {
                let summary = if output.is_empty() {
                    "Ran; it printed nothing.".to_string()
                } else {
                    format!("Ran; it printed {} characters.", output.chars().count())
                };
                views::summarized(summary, &PythonOutput { output })
            },
        )
        .await
    }
}
