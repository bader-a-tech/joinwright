//! An in-memory FreeCAD, so every tool's logic can be tested with `cargo test`.
//!
//! It keeps documents, objects and their bounds, and undo and redo as snapshots per
//! transaction, the way FreeCAD does, and it is stricter than FreeCAD in one way: a
//! change outside a transaction fails, so a tool that forgets one is caught. Its
//! geometry is boxes only. A boolean, a fillet or a furniture board has the bounds
//! FreeCAD would give, but no real shape, so their volumes are estimates or none.

use crate::{
    BooleanOp, BoundBox, Cad, CadError, CadErrorKind, DocumentInfo, DrawReport, ExportFormat,
    ExportInfo, Measurement, ObjectDetail, ObjectInfo, Placement, Plane, PropertyValue, ShapeSpec,
    Vector, ViewDirection, ours,
};
use joinwright_scene::{FittingShape, Scene};
use std::collections::BTreeMap;
use std::f64::consts::PI;

/// The property on the Joinwright group that holds the furniture design.
pub const DESIGN_PROPERTY: &str = "JoinwrightProject";

/// A 1 by 1 pixel PNG, the picture the fake's 3D view always shows.
pub const TINY_PNG: &[u8] = &[
    0x89, 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A, 0x00, 0x00, 0x00, 0x0D, 0x49, 0x48, 0x44, 0x52,
    0x00, 0x00, 0x00, 0x01, 0x00, 0x00, 0x00, 0x01, 0x08, 0x06, 0x00, 0x00, 0x00, 0x1F, 0x15, 0xC4,
    0x89, 0x00, 0x00, 0x00, 0x0A, 0x49, 0x44, 0x41, 0x54, 0x78, 0x9C, 0x63, 0x00, 0x01, 0x00, 0x00,
    0x05, 0x00, 0x01, 0x0D, 0x0A, 0x2D, 0xB4, 0x00, 0x00, 0x00, 0x00, 0x49, 0x45, 0x4E, 0x44, 0xAE,
    0x42, 0x60, 0x82,
];

/// FreeCAD in memory. Documents are kept by name; saved files are kept in memory by
/// path, so a document saved and closed can be opened again, and nothing touches the
/// disk.
#[derive(Debug, Clone)]
pub struct FakeCad {
    documents: Vec<Document>,
    files: BTreeMap<String, Saved>,
    gui: bool,
    /// Fail every commit, leaving the transaction open, as FreeCAD might.
    fail_commits: bool,
    /// Fail every rollback, closing the transaction with its changes still in the
    /// document and no undo step for them.
    fail_aborts: bool,
}

#[derive(Debug, Clone)]
struct Document {
    name: String,
    label: String,
    file: Option<String>,
    modified: bool,
    objects: Vec<Object>,
    undo: Vec<Step>,
    redo: Vec<Step>,
    /// The objects as they were when the open transaction began, and its title.
    transaction: Option<Step>,
    /// The user is in the middle of an edit, such as a task dialog.
    editing: bool,
}

/// An undo or redo step: what it is called and the objects it brings back.
#[derive(Debug, Clone)]
struct Step {
    title: String,
    objects: Vec<Object>,
}

#[derive(Debug, Clone)]
struct Saved {
    label: String,
    objects: Vec<Object>,
}

#[derive(Debug, Clone, PartialEq)]
struct Object {
    name: String,
    label: String,
    type_id: &'static str,
    parent: Option<String>,
    visible: bool,
    shape: Shape,
    placement: Placement,
    role: Role,
}

/// What an object's shape is made from.
#[derive(Debug, Clone, PartialEq)]
enum Shape {
    /// A group: no shape.
    None,
    Primitive(ShapeSpec),
    Profile {
        points: Vec<[f64; 2]>,
        plane: Plane,
        height: f64,
    },
    /// Anything the fake can't model exactly: a box in the object's own coordinates,
    /// and a volume if one is known. `edges` is how many edges FreeCAD would number.
    Derived {
        local: BoundBox,
        volume: Option<f64>,
        edges: Option<u32>,
    },
}

/// Who an object belongs to.
#[derive(Debug, Clone, PartialEq)]
enum Role {
    User,
    /// The Joinwright group, holding the design.
    FurnitureRoot {
        design: String,
    },
    FurnitureDrawn,
}

impl FakeCad {
    /// An empty FreeCAD with its window up.
    pub fn new() -> FakeCad {
        FakeCad {
            documents: Vec::new(),
            files: BTreeMap::new(),
            gui: true,
            fail_commits: false,
            fail_aborts: false,
        }
    }

    /// From now on, fail (or stop failing) every commit, to test what happens when
    /// FreeCAD can't keep a change.
    pub fn fail_commits(&mut self, fail: bool) {
        self.fail_commits = fail;
    }

    /// From now on, fail (or stop failing) every rollback, to test what happens when
    /// FreeCAD can't take a change back.
    pub fn fail_aborts(&mut self, fail: bool) {
        self.fail_aborts = fail;
    }

    /// The same, as headless FreeCAD (`FreeCADCmd`): no 3D view to take pictures of.
    pub fn without_gui(mut self) -> FakeCad {
        self.gui = false;
        self
    }

    /// The user starts (`true`) or ends an edit in `doc`, such as a task dialog, during
    /// which FreeCAD must not be changed.
    pub fn user_editing(&mut self, doc: &str, editing: bool) -> Result<(), CadError> {
        self.doc(doc)?.editing = editing;
        Ok(())
    }

    /// The user makes a change of their own in `doc`, an undo step called `title`: a
    /// box called `name`.
    pub fn user_change(&mut self, doc: &str, title: &str, name: &str) -> Result<(), CadError> {
        let document = self.doc(doc)?;
        let before = document.objects.clone();
        document.objects.push(Object {
            name: name.to_string(),
            label: name.to_string(),
            type_id: "Part::Box",
            parent: None,
            visible: true,
            shape: Shape::Primitive(ShapeSpec::Box {
                length: 10.0,
                width: 10.0,
                height: 10.0,
            }),
            placement: Placement::default(),
            role: Role::User,
        });
        document.undo.push(Step {
            title: title.to_string(),
            objects: before,
        });
        document.redo.clear();
        document.modified = true;
        Ok(())
    }

    fn doc(&mut self, name: &str) -> Result<&mut Document, CadError> {
        self.documents
            .iter_mut()
            .find(|d| d.name == name)
            .ok_or_else(|| CadError::no_document(name))
    }

    /// The document, ready to change: it must be inside a transaction.
    fn changing(&mut self, name: &str) -> Result<&mut Document, CadError> {
        let doc = self.doc(name)?;
        if doc.transaction.is_none() {
            return Err(CadError::failed(format!(
                "document {name:?} was changed outside a transaction; this is a bug in the tool"
            )));
        }
        Ok(doc)
    }

    fn add_document(&mut self, wanted: &str, label: &str, objects: Vec<Object>) -> DocumentInfo {
        let base = identifier(wanted, "Unnamed");
        let name = unique(&base, |n| self.documents.iter().any(|d| d.name == n));
        self.documents.push(Document {
            name,
            label: label.to_string(),
            file: None,
            modified: false,
            objects,
            undo: Vec::new(),
            redo: Vec::new(),
            transaction: None,
            editing: false,
        });
        info(self.documents.last().expect("just added"))
    }
}

impl Default for FakeCad {
    fn default() -> FakeCad {
        FakeCad::new()
    }
}

fn info(doc: &Document) -> DocumentInfo {
    DocumentInfo {
        name: doc.name.clone(),
        label: doc.label.clone(),
        file: doc.file.clone(),
        modified: doc.modified,
        objects: doc.objects.len(),
    }
}

/// Turns `text` into a FreeCAD name: letters, digits and `_`, not starting with a digit.
fn identifier(text: &str, empty: &str) -> String {
    let mut name: String = text
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() { c } else { '_' })
        .collect();
    if name.is_empty() {
        name = empty.to_string();
    } else if name.starts_with(|c: char| c.is_ascii_digit()) {
        name.insert(0, '_');
    }
    name
}

/// `base`, or `base001`, `base002` and on, whichever is free first, as FreeCAD does.
fn unique(base: &str, taken: impl Fn(&str) -> bool) -> String {
    if !taken(base) {
        return base.to_string();
    }
    (1..)
        .map(|n| format!("{base}{n:03}"))
        .find(|name| !taken(name))
        .expect("some number is free")
}

fn absolute(path: &str) -> Result<(), CadError> {
    if std::path::Path::new(path).is_absolute() {
        Ok(())
    } else {
        Err(CadError::invalid(format!(
            "{path:?} is not an absolute path; give the whole path, such as C:\\Users\\me\\part.FCStd"
        )))
    }
}

fn finite(what: &str, value: f64) -> Result<f64, CadError> {
    if value.is_finite() {
        Ok(value)
    } else {
        Err(CadError::invalid(format!("{what} must be a finite number")))
    }
}

fn positive(what: &str, value: f64) -> Result<f64, CadError> {
    if finite(what, value)? > 0.0 {
        Ok(value)
    } else {
        Err(CadError::invalid(format!(
            "{what} must be more than 0 mm, not {value}"
        )))
    }
}

fn check_spec(spec: &ShapeSpec) -> Result<(), CadError> {
    match *spec {
        ShapeSpec::Box {
            length,
            width,
            height,
        } => {
            positive("length", length)?;
            positive("width", width)?;
            positive("height", height)?;
        }
        ShapeSpec::Cylinder { radius, height } => {
            positive("radius", radius)?;
            positive("height", height)?;
        }
        ShapeSpec::Sphere { radius } => {
            positive("radius", radius)?;
        }
        ShapeSpec::Cone {
            radius1,
            radius2,
            height,
        } => {
            positive("height", height)?;
            if finite("radius1", radius1)? < 0.0 || finite("radius2", radius2)? < 0.0 {
                return Err(CadError::invalid("a cone's radii can't be negative"));
            }
            if radius1 == 0.0 && radius2 == 0.0 {
                return Err(CadError::invalid(
                    "a cone needs at least one radius more than 0",
                ));
            }
        }
        ShapeSpec::Torus { radius1, radius2 } => {
            positive("radius1", radius1)?;
            positive("radius2", radius2)?;
        }
    }
    Ok(())
}

fn check_placement(placement: &Placement) -> Result<(), CadError> {
    let p = placement.position;
    let a = placement.rotation.axis;
    for (what, value) in [
        ("position x", p.x),
        ("position y", p.y),
        ("position z", p.z),
        ("rotation axis x", a.x),
        ("rotation axis y", a.y),
        ("rotation axis z", a.z),
        ("rotation angle", placement.rotation.angle),
    ] {
        finite(what, value)?;
    }
    if a.x == 0.0 && a.y == 0.0 && a.z == 0.0 {
        return Err(CadError::invalid("a rotation axis can't be (0, 0, 0)"));
    }
    Ok(())
}

impl Object {
    fn new(name: String, label: Option<&str>, type_id: &'static str, shape: Shape) -> Object {
        Object {
            label: label.map_or_else(|| name.clone(), str::to_string),
            name,
            type_id,
            parent: None,
            visible: true,
            shape,
            placement: Placement::default(),
            role: Role::User,
        }
    }

    fn has_placement(&self) -> bool {
        self.shape != Shape::None
    }

    /// The box around the shape in its own coordinates.
    fn local_bounds(&self) -> Option<BoundBox> {
        let b = |min: [f64; 3], max: [f64; 3]| BoundBox {
            min: Vector::new(min[0], min[1], min[2]),
            max: Vector::new(max[0], max[1], max[2]),
        };
        Some(match &self.shape {
            Shape::None => return None,
            Shape::Primitive(spec) => match *spec {
                ShapeSpec::Box {
                    length,
                    width,
                    height,
                } => b([0.0; 3], [length, width, height]),
                ShapeSpec::Cylinder { radius: r, height } => b([-r, -r, 0.0], [r, r, height]),
                ShapeSpec::Sphere { radius: r } => b([-r; 3], [r; 3]),
                ShapeSpec::Cone {
                    radius1,
                    radius2,
                    height,
                } => {
                    let r = radius1.max(radius2);
                    b([-r, -r, 0.0], [r, r, height])
                }
                ShapeSpec::Torus { radius1, radius2 } => {
                    let r = radius1 + radius2;
                    b([-r, -r, -radius2], [r, r, radius2])
                }
            },
            Shape::Profile {
                points,
                plane,
                height,
            } => {
                let (mut lo, mut hi) = ([f64::MAX; 2], [f64::MIN; 2]);
                for p in points {
                    for i in 0..2 {
                        lo[i] = lo[i].min(p[i]);
                        hi[i] = hi[i].max(p[i]);
                    }
                }
                match plane {
                    Plane::Xy => b([lo[0], lo[1], 0.0], [hi[0], hi[1], *height]),
                    Plane::Xz => b([lo[0], 0.0, lo[1]], [hi[0], *height, hi[1]]),
                    Plane::Yz => b([0.0, lo[0], lo[1]], [*height, hi[0], hi[1]]),
                }
            }
            Shape::Derived { local, .. } => *local,
        })
    }

    /// The box around the shape where it is.
    fn bounds(&self) -> Option<BoundBox> {
        self.local_bounds()
            .map(|local| place(&local, &self.placement))
    }

    fn volume(&self) -> Option<f64> {
        match &self.shape {
            Shape::None => None,
            Shape::Primitive(spec) => Some(match *spec {
                ShapeSpec::Box {
                    length,
                    width,
                    height,
                } => length * width * height,
                ShapeSpec::Cylinder { radius, height } => PI * radius * radius * height,
                ShapeSpec::Sphere { radius } => 4.0 / 3.0 * PI * radius.powi(3),
                ShapeSpec::Cone {
                    radius1: a,
                    radius2: b,
                    height,
                } => PI * height * (a * a + a * b + b * b) / 3.0,
                ShapeSpec::Torus { radius1, radius2 } => {
                    2.0 * PI * PI * radius1 * radius2 * radius2
                }
            }),
            Shape::Profile { points, height, .. } => Some(polygon_area(points) * height),
            Shape::Derived { volume, .. } => *volume,
        }
    }

    fn area(&self) -> Option<f64> {
        match &self.shape {
            Shape::None | Shape::Derived { .. } => None,
            Shape::Primitive(spec) => Some(match *spec {
                ShapeSpec::Box {
                    length: l,
                    width: w,
                    height: h,
                } => 2.0 * (l * w + l * h + w * h),
                ShapeSpec::Cylinder { radius: r, height } => 2.0 * PI * r * (r + height),
                ShapeSpec::Sphere { radius } => 4.0 * PI * radius * radius,
                ShapeSpec::Cone {
                    radius1: a,
                    radius2: b,
                    height,
                } => {
                    PI * (a + b) * ((a - b).powi(2) + height * height).sqrt() + PI * (a * a + b * b)
                }
                ShapeSpec::Torus { radius1, radius2 } => 4.0 * PI * PI * radius1 * radius2,
            }),
            Shape::Profile { points, height, .. } => {
                let perimeter: f64 = (0..points.len())
                    .map(|i| {
                        let (a, b) = (points[i], points[(i + 1) % points.len()]);
                        ((b[0] - a[0]).powi(2) + (b[1] - a[1]).powi(2)).sqrt()
                    })
                    .sum();
                Some(2.0 * polygon_area(points) + perimeter * height)
            }
        }
    }

    /// How many edges FreeCAD numbers on this shape, when known.
    fn edges(&self) -> Option<u32> {
        match &self.shape {
            Shape::Primitive(ShapeSpec::Box { .. }) => Some(12),
            Shape::Primitive(ShapeSpec::Cylinder { .. } | ShapeSpec::Cone { .. }) => Some(3),
            Shape::Primitive(ShapeSpec::Sphere { .. }) => Some(3),
            Shape::Primitive(ShapeSpec::Torus { .. }) => Some(1),
            Shape::Profile { points, .. } => u32::try_from(points.len() * 3).ok(),
            Shape::Derived { edges, .. } => *edges,
            Shape::None => None,
        }
    }

    /// The primitive's dimensions as FreeCAD names them.
    fn dimensions(&self) -> Vec<(&'static str, f64)> {
        match &self.shape {
            Shape::Primitive(spec) => match *spec {
                ShapeSpec::Box {
                    length,
                    width,
                    height,
                } => vec![("Length", length), ("Width", width), ("Height", height)],
                ShapeSpec::Cylinder { radius, height } => {
                    vec![("Radius", radius), ("Height", height)]
                }
                ShapeSpec::Sphere { radius } => vec![("Radius", radius)],
                ShapeSpec::Cone {
                    radius1,
                    radius2,
                    height,
                } => vec![
                    ("Radius1", radius1),
                    ("Radius2", radius2),
                    ("Height", height),
                ],
                ShapeSpec::Torus { radius1, radius2 } => {
                    vec![("Radius1", radius1), ("Radius2", radius2)]
                }
            },
            Shape::Profile { height, .. } => vec![("LengthFwd", *height)],
            _ => Vec::new(),
        }
    }

    fn set_dimension(&mut self, property: &str, value: f64) -> Result<bool, CadError> {
        let spec = match &mut self.shape {
            Shape::Primitive(spec) => spec,
            Shape::Profile { height, .. } if property == "LengthFwd" => {
                *height = positive(property, value)?;
                return Ok(true);
            }
            _ => return Ok(false),
        };
        let mut changed = *spec;
        let slot = match (&mut changed, property) {
            (ShapeSpec::Box { length, .. }, "Length") => length,
            (ShapeSpec::Box { width, .. }, "Width") => width,
            (
                ShapeSpec::Box { height, .. }
                | ShapeSpec::Cylinder { height, .. }
                | ShapeSpec::Cone { height, .. },
                "Height",
            ) => height,
            (ShapeSpec::Cylinder { radius, .. } | ShapeSpec::Sphere { radius }, "Radius") => radius,
            (ShapeSpec::Cone { radius1, .. } | ShapeSpec::Torus { radius1, .. }, "Radius1") => {
                radius1
            }
            (ShapeSpec::Cone { radius2, .. } | ShapeSpec::Torus { radius2, .. }, "Radius2") => {
                radius2
            }
            _ => return Ok(false),
        };
        *slot = value;
        check_spec(&changed)?;
        *spec = changed;
        Ok(true)
    }

    fn info(&self) -> ObjectInfo {
        ObjectInfo {
            name: self.name.clone(),
            label: self.label.clone(),
            type_id: self.type_id.to_string(),
            parent: self.parent.clone(),
            visible: self.visible,
            bounds: self.bounds(),
        }
    }

    fn detail(&self) -> ObjectDetail {
        let mut properties = BTreeMap::new();
        properties.insert("Label".to_string(), PropertyValue::Text(self.label.clone()));
        properties.insert("Visibility".to_string(), PropertyValue::Bool(self.visible));
        if self.has_placement() {
            properties.insert(
                "Placement".to_string(),
                PropertyValue::Placement(self.placement),
            );
        }
        for (name, value) in self.dimensions() {
            properties.insert(name.to_string(), PropertyValue::Length(value));
        }
        if let Role::FurnitureRoot { design } = &self.role {
            properties.insert(
                DESIGN_PROPERTY.to_string(),
                PropertyValue::Text(design.clone()),
            );
        }
        ObjectDetail {
            info: self.info(),
            placement: self.has_placement().then_some(self.placement),
            volume: self.volume(),
            area: self.area(),
            properties,
        }
    }
}

/// The shoelace area of a closed outline.
fn polygon_area(points: &[[f64; 2]]) -> f64 {
    let twice: f64 = (0..points.len())
        .map(|i| {
            let (a, b) = (points[i], points[(i + 1) % points.len()]);
            a[0] * b[1] - b[0] * a[1]
        })
        .sum();
    twice.abs() / 2.0
}

/// Turns `v` by the placement's rotation (Rodrigues' formula) and moves it.
fn transform(v: Vector, placement: &Placement) -> Vector {
    let r = placement.rotation;
    let length = (r.axis.x * r.axis.x + r.axis.y * r.axis.y + r.axis.z * r.axis.z).sqrt();
    let turned = if r.angle == 0.0 || length == 0.0 {
        v
    } else {
        let k = Vector::new(r.axis.x / length, r.axis.y / length, r.axis.z / length);
        let (sin, cos) = r.angle.to_radians().sin_cos();
        let dot = k.x * v.x + k.y * v.y + k.z * v.z;
        let cross = Vector::new(
            k.y * v.z - k.z * v.y,
            k.z * v.x - k.x * v.z,
            k.x * v.y - k.y * v.x,
        );
        Vector::new(
            v.x * cos + cross.x * sin + k.x * dot * (1.0 - cos),
            v.y * cos + cross.y * sin + k.y * dot * (1.0 - cos),
            v.z * cos + cross.z * sin + k.z * dot * (1.0 - cos),
        )
    };
    let p = placement.position;
    Vector::new(turned.x + p.x, turned.y + p.y, turned.z + p.z)
}

/// The box around `local`'s eight corners once placed.
fn place(local: &BoundBox, placement: &Placement) -> BoundBox {
    let mut min = Vector::new(f64::MAX, f64::MAX, f64::MAX);
    let mut max = Vector::new(f64::MIN, f64::MIN, f64::MIN);
    for corner in 0..8 {
        let pick = |bit: usize, lo: f64, hi: f64| if corner & bit == 0 { lo } else { hi };
        let v = transform(
            Vector::new(
                pick(1, local.min.x, local.max.x),
                pick(2, local.min.y, local.max.y),
                pick(4, local.min.z, local.max.z),
            ),
            placement,
        );
        min = Vector::new(min.x.min(v.x), min.y.min(v.y), min.z.min(v.z));
        max = Vector::new(max.x.max(v.x), max.y.max(v.y), max.z.max(v.z));
    }
    // Turning by a right angle leaves rounding dust such as 6e-15; FreeCAD rounds
    // its bounds the same way.
    let tidy = |v: f64| {
        let r = (v * 1e9).round() / 1e9;
        if r == 0.0 { 0.0 } else { r }
    };
    BoundBox {
        min: Vector::new(tidy(min.x), tidy(min.y), tidy(min.z)),
        max: Vector::new(tidy(max.x), tidy(max.y), tidy(max.z)),
    }
}

fn union(a: &BoundBox, b: &BoundBox) -> BoundBox {
    BoundBox {
        min: Vector::new(
            a.min.x.min(b.min.x),
            a.min.y.min(b.min.y),
            a.min.z.min(b.min.z),
        ),
        max: Vector::new(
            a.max.x.max(b.max.x),
            a.max.y.max(b.max.y),
            a.max.z.max(b.max.z),
        ),
    }
}

fn intersection(a: &BoundBox, b: &BoundBox) -> Option<BoundBox> {
    let min = Vector::new(
        a.min.x.max(b.min.x),
        a.min.y.max(b.min.y),
        a.min.z.max(b.min.z),
    );
    let max = Vector::new(
        a.max.x.min(b.max.x),
        a.max.y.min(b.max.y),
        a.max.z.min(b.max.z),
    );
    (min.x < max.x && min.y < max.y && min.z < max.z).then_some(BoundBox { min, max })
}

impl Document {
    fn object(&self, name: &str) -> Result<&Object, CadError> {
        self.objects
            .iter()
            .find(|o| o.name == name)
            .ok_or_else(|| CadError::no_object(&self.name, name))
    }

    fn object_mut(&mut self, name: &str) -> Result<&mut Object, CadError> {
        let doc = self.name.clone();
        self.objects
            .iter_mut()
            .find(|o| o.name == name)
            .ok_or_else(|| CadError::no_object(&doc, name))
    }

    /// An object that has a shape, for booleans, fillets, measuring and exports.
    fn shaped(&self, name: &str) -> Result<&Object, CadError> {
        let object = self.object(name)?;
        if object.shape == Shape::None {
            return Err(CadError::not_possible(format!(
                "{name:?} is a group and has no shape"
            )));
        }
        Ok(object)
    }

    fn free_name(&self, base: &str) -> String {
        unique(base, |n| self.objects.iter().any(|o| o.name == n))
    }

    fn add(&mut self, object: Object) -> ObjectInfo {
        let info = object.info();
        self.objects.push(object);
        info
    }

    fn root(&self) -> Option<&Object> {
        self.objects
            .iter()
            .find(|o| matches!(o.role, Role::FurnitureRoot { .. }))
    }
}

impl Cad for FakeCad {
    fn documents(&mut self) -> Result<Vec<DocumentInfo>, CadError> {
        Ok(self.documents.iter().map(info).collect())
    }

    fn new_document(&mut self, name: &str) -> Result<DocumentInfo, CadError> {
        Ok(self.add_document(name, name, Vec::new()))
    }

    fn open_document(&mut self, path: &str) -> Result<DocumentInfo, CadError> {
        absolute(path)?;
        if let Some(open) = self
            .documents
            .iter()
            .find(|d| d.file.as_deref() == Some(path))
        {
            return Ok(info(open));
        }
        let saved =
            self.files.get(path).cloned().ok_or_else(|| {
                CadError::invalid(format!("there is no FreeCAD file at {path:?}"))
            })?;
        let stem = std::path::Path::new(path)
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or("Unnamed")
            .to_string();
        self.add_document(&stem, &saved.label, saved.objects);
        let doc = self.documents.last_mut().expect("just added");
        doc.file = Some(path.to_string());
        Ok(info(doc))
    }

    fn save_document(&mut self, doc: &str, path: Option<&str>) -> Result<DocumentInfo, CadError> {
        let document = self.doc(doc)?;
        let path = match path.or(document.file.as_deref()) {
            Some(path) => path.to_string(),
            None => {
                return Err(CadError::invalid(format!(
                    "document {doc:?} has never been saved, so it needs a path to save to"
                )));
            }
        };
        absolute(&path)?;
        document.file = Some(path.clone());
        document.modified = false;
        let saved = Saved {
            label: document.label.clone(),
            objects: document.objects.clone(),
        };
        let result = info(document);
        self.files.insert(path, saved);
        Ok(result)
    }

    fn close_document(&mut self, doc: &str) -> Result<(), CadError> {
        self.doc(doc)?;
        self.documents.retain(|d| d.name != doc);
        Ok(())
    }

    fn objects(&mut self, doc: &str) -> Result<Vec<ObjectInfo>, CadError> {
        Ok(self.doc(doc)?.objects.iter().map(Object::info).collect())
    }

    fn object(&mut self, doc: &str, name: &str) -> Result<ObjectDetail, CadError> {
        Ok(self.doc(doc)?.object(name)?.detail())
    }

    fn open_transaction(&mut self, doc: &str, title: &str) -> Result<(), CadError> {
        let document = self.doc(doc)?;
        if document.transaction.is_some() {
            return Err(CadError::failed(format!(
                "document {doc:?} already has a transaction open"
            )));
        }
        if document.editing {
            return Err(CadError::user_editing(doc));
        }
        document.transaction = Some(Step {
            title: title.to_string(),
            objects: document.objects.clone(),
        });
        Ok(())
    }

    fn commit_transaction(&mut self, doc: &str) -> Result<(), CadError> {
        let fail = self.fail_commits;
        let document = self.doc(doc)?;
        if fail && document.transaction.is_some() {
            return Err(CadError::failed(format!(
                "FreeCAD couldn't commit the transaction in document {doc:?}"
            )));
        }
        let before = document.transaction.take().ok_or_else(|| {
            CadError::failed(format!("document {doc:?} has no transaction to commit"))
        })?;
        if before.objects != document.objects {
            document.undo.push(before);
            document.redo.clear();
            document.modified = true;
        }
        Ok(())
    }

    fn abort_transaction(&mut self, doc: &str) -> Result<(), CadError> {
        let fail = self.fail_aborts;
        let document = self.doc(doc)?;
        let before = document.transaction.take().ok_or_else(|| {
            CadError::failed(format!("document {doc:?} has no transaction to abort"))
        })?;
        if fail {
            document.modified = true;
            return Err(CadError::failed(format!(
                "FreeCAD couldn't abort the transaction in document {doc:?}"
            )));
        }
        document.objects = before.objects;
        Ok(())
    }

    fn create_shape(
        &mut self,
        doc: &str,
        spec: &ShapeSpec,
        label: Option<&str>,
        placement: Option<&Placement>,
    ) -> Result<ObjectInfo, CadError> {
        check_spec(spec)?;
        if let Some(placement) = placement {
            check_placement(placement)?;
        }
        let document = self.changing(doc)?;
        let (base, type_id) = match spec {
            ShapeSpec::Box { .. } => ("Box", "Part::Box"),
            ShapeSpec::Cylinder { .. } => ("Cylinder", "Part::Cylinder"),
            ShapeSpec::Sphere { .. } => ("Sphere", "Part::Sphere"),
            ShapeSpec::Cone { .. } => ("Cone", "Part::Cone"),
            ShapeSpec::Torus { .. } => ("Torus", "Part::Torus"),
        };
        let mut object = Object::new(
            document.free_name(base),
            label,
            type_id,
            Shape::Primitive(*spec),
        );
        object.placement = placement.copied().unwrap_or_default();
        Ok(document.add(object))
    }

    fn extrude_profile(
        &mut self,
        doc: &str,
        points: &[[f64; 2]],
        plane: Plane,
        height: f64,
        label: Option<&str>,
    ) -> Result<ObjectInfo, CadError> {
        if points.len() < 3 {
            return Err(CadError::invalid(format!(
                "an outline needs at least 3 points, not {}",
                points.len()
            )));
        }
        for point in points {
            finite("a point", point[0])?;
            finite("a point", point[1])?;
        }
        if polygon_area(points) == 0.0 {
            return Err(CadError::invalid(
                "the outline encloses no area; its points all lie on one line",
            ));
        }
        positive("height", height)?;
        let document = self.changing(doc)?;
        let object = Object::new(
            document.free_name("Extrude"),
            label,
            "Part::Extrusion",
            Shape::Profile {
                points: points.to_vec(),
                plane,
                height,
            },
        );
        Ok(document.add(object))
    }

    fn boolean(
        &mut self,
        doc: &str,
        op: BooleanOp,
        base: &str,
        tools: &[String],
        label: Option<&str>,
    ) -> Result<ObjectInfo, CadError> {
        if tools.is_empty() {
            return Err(CadError::invalid("a boolean needs at least one tool"));
        }
        if tools.iter().any(|t| t == base) {
            return Err(CadError::invalid(format!(
                "{base:?} can't be both the base and a tool"
            )));
        }
        let document = self.changing(doc)?;
        let mut bounds = document
            .shaped(base)?
            .bounds()
            .expect("shaped objects have bounds");
        for tool in tools {
            let tool = document.shaped(tool)?.bounds().expect("shaped");
            bounds = match op {
                BooleanOp::Cut => bounds,
                BooleanOp::Fuse => union(&bounds, &tool),
                BooleanOp::Common => intersection(&bounds, &tool).ok_or_else(|| {
                    CadError::not_possible(
                        "the shapes don't overlap, so what they have in common is empty",
                    )
                })?,
            };
        }
        let (name, type_id) = match op {
            BooleanOp::Cut => ("Cut", "Part::Cut"),
            BooleanOp::Fuse => ("Fusion", "Part::MultiFuse"),
            BooleanOp::Common => ("Common", "Part::MultiCommon"),
        };
        for input in std::iter::once(base).chain(tools.iter().map(String::as_str)) {
            document.object_mut(input)?.visible = false;
        }
        let object = Object::new(
            document.free_name(name),
            label,
            type_id,
            Shape::Derived {
                local: bounds,
                volume: None,
                edges: None,
            },
        );
        Ok(document.add(object))
    }

    fn fillet(
        &mut self,
        doc: &str,
        object: &str,
        edges: Option<&[u32]>,
        radius: f64,
        chamfer: bool,
    ) -> Result<ObjectInfo, CadError> {
        positive("radius", radius)?;
        let document = self.changing(doc)?;
        let base = document.shaped(object)?.clone();
        if let Some(edges) = edges {
            if edges.is_empty() {
                return Err(CadError::invalid(
                    "give at least one edge number, or leave edges out for all edges",
                ));
            }
            let count = base.edges();
            if let Some(bad) = edges
                .iter()
                .find(|&&e| e == 0 || count.is_some_and(|count| e > count))
            {
                return Err(CadError::invalid(match count {
                    Some(count) => {
                        format!("{object:?} has edges 1 to {count}; there is no edge {bad}")
                    }
                    None => format!("edges are numbered from 1; there is no edge {bad}"),
                }));
            }
        }
        let bounds = base.bounds().expect("shaped");
        let size = bounds.size();
        let thinnest = size.x.min(size.y).min(size.z);
        if radius * 2.0 >= thinnest {
            return Err(CadError::not_possible(format!(
                "a {radius} mm {} is too big for {object:?}, whose thinnest side is {thinnest} mm",
                if chamfer { "chamfer" } else { "fillet" }
            )));
        }
        document.object_mut(object)?.visible = false;
        let (name, type_id) = if chamfer {
            ("Chamfer", "Part::Chamfer")
        } else {
            ("Fillet", "Part::Fillet")
        };
        let made = Object::new(
            document.free_name(name),
            None,
            type_id,
            Shape::Derived {
                local: bounds,
                volume: None,
                edges: base.edges(),
            },
        );
        Ok(document.add(made))
    }

    fn set_placement(
        &mut self,
        doc: &str,
        object: &str,
        placement: &Placement,
    ) -> Result<ObjectInfo, CadError> {
        check_placement(placement)?;
        let document = self.changing(doc)?;
        let target = document.object_mut(object)?;
        if !target.has_placement() {
            return Err(CadError::not_possible(format!(
                "{object:?} is a group and has no placement"
            )));
        }
        target.placement = *placement;
        Ok(target.info())
    }

    fn set_property(
        &mut self,
        doc: &str,
        object: &str,
        property: &str,
        value: &PropertyValue,
    ) -> Result<ObjectDetail, CadError> {
        let document = self.changing(doc)?;
        let target = document.object_mut(object)?;
        let wrong = || {
            CadError::invalid(format!(
                "{property} of {object:?} can't be set to {value:?}"
            ))
        };
        match (property, value) {
            ("Label", PropertyValue::Text(text)) => target.label = text.clone(),
            ("Visibility", PropertyValue::Bool(shown)) => target.visible = *shown,
            ("Placement", PropertyValue::Placement(placement)) if target.has_placement() => {
                check_placement(placement)?;
                target.placement = *placement;
            }
            (DESIGN_PROPERTY, PropertyValue::Text(text))
                if matches!(target.role, Role::FurnitureRoot { .. }) =>
            {
                target.role = Role::FurnitureRoot {
                    design: text.clone(),
                };
            }
            (_, PropertyValue::Length(v) | PropertyValue::Number(v)) => {
                if !target.set_dimension(property, *v)? {
                    return Err(if target.detail().properties.contains_key(property) {
                        wrong()
                    } else {
                        no_property(object, property)
                    });
                }
            }
            _ => {
                return Err(if target.detail().properties.contains_key(property) {
                    wrong()
                } else {
                    no_property(object, property)
                });
            }
        }
        Ok(target.detail())
    }

    fn delete_objects(&mut self, doc: &str, names: &[String]) -> Result<(), CadError> {
        let document = self.changing(doc)?;
        for name in names {
            document.object(name)?;
        }
        document.objects.retain(|o| !names.contains(&o.name));
        for object in &mut document.objects {
            if object.parent.as_ref().is_some_and(|p| names.contains(p)) {
                object.parent = None;
            }
        }
        Ok(())
    }

    fn measure(&mut self, doc: &str, a: &str, b: Option<&str>) -> Result<Measurement, CadError> {
        let document = self.doc(doc)?;
        let first = document.shaped(a)?;
        let bounds = first.bounds().expect("shaped");
        let Some(b) = b else {
            return Ok(Measurement::Size {
                bounds,
                size: bounds.size(),
                volume: first.volume(),
                area: first.area(),
            });
        };
        let other = document.shaped(b)?.bounds().expect("shaped");
        // The nearest points of two boxes, axis by axis: where they overlap, the middle
        // of the overlap; where they don't, the facing sides.
        let nearest = |lo1: f64, hi1: f64, lo2: f64, hi2: f64| {
            if hi1 < lo2 {
                (hi1, lo2)
            } else if hi2 < lo1 {
                (lo1, hi2)
            } else {
                let middle = (lo1.max(lo2) + hi1.min(hi2)) / 2.0;
                (middle, middle)
            }
        };
        let x = nearest(bounds.min.x, bounds.max.x, other.min.x, other.max.x);
        let y = nearest(bounds.min.y, bounds.max.y, other.min.y, other.max.y);
        let z = nearest(bounds.min.z, bounds.max.z, other.min.z, other.max.z);
        let distance = ((x.1 - x.0).powi(2) + (y.1 - y.0).powi(2) + (z.1 - z.0).powi(2)).sqrt();
        Ok(Measurement::Distance {
            distance,
            from: Vector::new(x.0, y.0, z.0),
            to: Vector::new(x.1, y.1, z.1),
        })
    }

    fn export(
        &mut self,
        doc: &str,
        objects: Option<&[String]>,
        format: ExportFormat,
        path: &str,
    ) -> Result<ExportInfo, CadError> {
        absolute(path)?;
        let document = self.doc(doc)?;
        let names = match objects {
            Some(names) => {
                for name in names {
                    document.shaped(name)?;
                }
                names.to_vec()
            }
            None => document
                .objects
                .iter()
                .filter(|o| o.visible && o.shape != Shape::None)
                .map(|o| o.name.clone())
                .collect(),
        };
        if names.is_empty() {
            return Err(CadError::not_possible(format!(
                "document {doc:?} has no visible shapes to export"
            )));
        }
        Ok(ExportInfo {
            path: path.to_string(),
            format,
            objects: names,
        })
    }

    fn view_image(
        &mut self,
        doc: &str,
        _direction: ViewDirection,
        width: u32,
        height: u32,
    ) -> Result<Vec<u8>, CadError> {
        self.doc(doc)?;
        if !self.gui {
            return Err(CadError::new(
                CadErrorKind::NoGui,
                "FreeCAD is running without its window, so there is no 3D view to take a picture of",
            ));
        }
        if width == 0 || height == 0 {
            return Err(CadError::invalid("a picture needs a width and height"));
        }
        Ok(TINY_PNG.to_vec())
    }

    fn undo(&mut self, doc: &str) -> Result<(), CadError> {
        step(self.doc(doc)?, true)
    }

    fn redo(&mut self, doc: &str) -> Result<(), CadError> {
        step(self.doc(doc)?, false)
    }

    fn recompute(&mut self, doc: &str) -> Result<(), CadError> {
        self.doc(doc).map(|_| ())
    }

    fn run_python(&mut self, _code: &str) -> Result<String, CadError> {
        Err(CadError::new(
            CadErrorKind::Disabled,
            "running Python is turned off",
        ))
    }

    fn furniture_design(&mut self, doc: &str) -> Result<Option<String>, CadError> {
        Ok(self.doc(doc)?.root().map(|root| match &root.role {
            Role::FurnitureRoot { design } => design.clone(),
            _ => unreachable!("root() finds the root"),
        }))
    }

    fn set_furniture(
        &mut self,
        doc: &str,
        project_json: &str,
        scene: &Scene,
    ) -> Result<DrawReport, CadError> {
        let document = self.changing(doc)?;
        document.objects.retain(|o| o.role == Role::User);
        let root = document.free_name("Joinwright");
        let mut group = Object::new(
            root.clone(),
            Some("Joinwright"),
            "App::DocumentObjectGroup",
            Shape::None,
        );
        group.role = Role::FurnitureRoot {
            design: project_json.to_string(),
        };
        document.add(group);
        let mut report = DrawReport::default();
        for piece in &scene.groups {
            let name = document.free_name(&piece.key);
            let mut group = Object::new(
                name.clone(),
                Some(&piece.name),
                "App::DocumentObjectGroup",
                Shape::None,
            );
            group.parent = Some(root.clone());
            group.role = Role::FurnitureDrawn;
            document.add(group);
            for solid in &piece.solids {
                let [x, y, z] = solid.block.origin;
                let [dx, dy, dz] = solid.block.size;
                let mut board = Object::new(
                    document.free_name(&solid.key),
                    Some(&solid.label),
                    "Part::Feature",
                    Shape::Derived {
                        local: BoundBox {
                            min: Vector::new(x, y, z),
                            max: Vector::new(x + dx, y + dy, z + dz),
                        },
                        volume: Some(solid.expected_volume()),
                        edges: None,
                    },
                );
                board.parent = Some(name.clone());
                board.role = Role::FurnitureDrawn;
                document.add(board);
                report.boards += 1;
            }
            for fitting in &piece.fittings {
                let mut min = [f64::INFINITY; 3];
                let mut max = [f64::NEG_INFINITY; 3];
                for shape in &fitting.shapes {
                    let (low, high) = match *shape {
                        FittingShape::Block(block) => {
                            let [x, y, z] = block.origin;
                            let [dx, dy, dz] = block.size;
                            ([x, y, z], [x + dx, y + dy, z + dz])
                        }
                        FittingShape::Cylinder {
                            base,
                            axis,
                            radius,
                            height,
                        } => {
                            let end: [f64; 3] = std::array::from_fn(|i| base[i] + axis[i] * height);
                            let across: [f64; 3] =
                                std::array::from_fn(|i| if axis[i] == 0.0 { radius } else { 0.0 });
                            (
                                std::array::from_fn(|i| base[i].min(end[i]) - across[i]),
                                std::array::from_fn(|i| base[i].max(end[i]) + across[i]),
                            )
                        }
                    };
                    for i in 0..3 {
                        min[i] = min[i].min(low[i]);
                        max[i] = max[i].max(high[i]);
                    }
                }
                let mut drawn = Object::new(
                    document.free_name(&fitting.key),
                    Some(&fitting.label),
                    "Part::Feature",
                    Shape::Derived {
                        local: BoundBox {
                            min: Vector::new(min[0], min[1], min[2]),
                            max: Vector::new(max[0], max[1], max[2]),
                        },
                        volume: Some(fitting.volume()),
                        edges: None,
                    },
                );
                drawn.parent = Some(name.clone());
                drawn.role = Role::FurnitureDrawn;
                document.add(drawn);
                report.fittings += 1;
            }
            report.pieces += 1;
        }
        Ok(report)
    }
}

fn no_property(object: &str, property: &str) -> CadError {
    CadError::invalid(format!("{object:?} has no property called {property:?}"))
}

/// One undo (`back`) or redo step.
fn step(doc: &mut Document, back: bool) -> Result<(), CadError> {
    let verb = if back { "undo" } else { "redo" };
    if doc.editing {
        return Err(CadError::user_editing(&doc.name));
    }
    if doc.transaction.is_some() {
        return Err(CadError::not_possible(format!(
            "document {:?} is in the middle of a change",
            doc.name
        )));
    }
    let name = doc.name.clone();
    let (from, to) = if back {
        (&mut doc.undo, &mut doc.redo)
    } else {
        (&mut doc.redo, &mut doc.undo)
    };
    let top = from.last().ok_or_else(|| {
        CadError::not_possible(format!("there is nothing to {verb} in document {name:?}"))
    })?;
    if !ours(&top.title) {
        return Err(CadError::not_ours(&name, verb, &top.title));
    }
    let step = from.pop().expect("there is a top step");
    to.push(Step {
        title: step.title,
        objects: std::mem::replace(&mut doc.objects, step.objects),
    });
    doc.modified = true;
    Ok(())
}
