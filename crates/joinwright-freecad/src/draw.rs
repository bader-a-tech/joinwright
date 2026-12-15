//! Draws a scene into a FreeCAD document through FreeCAD's Python API. Each board is one
//! `Part::Feature`: a box with all its holes and grooves cut in a single boolean, which
//! is far faster than one cut per hole. Each piece is a group, marked with the piece's
//! fingerprint. A redraw keeps pieces whose fingerprint didn't change and replaces the
//! rest, all in one transaction, so it is one undo step.

use joinwright_scene::{Block, Cut, Group, Scene};
use pyo3::prelude::*;
use pyo3::types::PyList;
use std::collections::{HashMap, HashSet};

/// Marks a board Joinwright owns; the value is the board's key, `jw<piece>_<label>`.
const PART_PROPERTY: &str = "JoinwrightPart";
/// Marks a piece's group Joinwright owns; the value is the piece's key, `jw<piece>`.
const PIECE_PROPERTY: &str = "JoinwrightPiece";
/// The piece's fingerprint on its group, in hex, to tell if it needs redrawing.
const HASH_PROPERTY: &str = "JoinwrightHash";

/// What a draw did.
pub struct Drawn {
    /// Boards drawn this time.
    pub boards: usize,
    /// Pieces drawn this time.
    pub groups: usize,
    /// Pieces left as they were because they didn't change.
    pub kept: usize,
}

/// Brings the document in line with the scene in one undo step. If anything fails, the
/// transaction is rolled back and the first error is returned.
pub fn draw(py: Python<'_>, doc: &Bound<'_, PyAny>, scene: &Scene) -> PyResult<Drawn> {
    doc.call_method1("openTransaction", ("Joinwright",))?;
    let result = draw_inside(py, doc, scene).and_then(|drawn| {
        doc.call_method0("commitTransaction")?;
        Ok(drawn)
    });
    if result.is_err()
        && let Err(abort) = doc.call_method0("abortTransaction")
    {
        let _ = crate::warning(
            py,
            &format!("Joinwright: couldn't roll back a failed drawing: {abort}\n"),
        );
    }
    result
}

/// One Joinwright object found in the document.
struct Found {
    name: String,
    piece: Option<String>,
    part: Option<String>,
    hash: Option<String>,
}

fn draw_inside(py: Python<'_>, doc: &Bound<'_, PyAny>, scene: &Scene) -> PyResult<Drawn> {
    let app = py.import("FreeCAD")?;
    let part = py.import("Part")?;
    // FreeCAD keeps `GuiUp` as 0 or 1, not a bool.
    let gui_up = app.getattr("GuiUp")?.is_truthy()?;
    let wanted: HashMap<&str, String> = scene
        .groups
        .iter()
        .map(|group| (group.key.as_str(), hash_text(group)))
        .collect();

    let found = joinwright_objects(doc)?;
    let mut kept = HashSet::new();
    let mut stale_groups = Vec::new();
    for object in found.iter() {
        let Some(piece) = &object.piece else { continue };
        let same = wanted.get(piece.as_str()) == object.hash.as_ref();
        if same && kept.insert(piece.clone()) {
            continue;
        }
        stale_groups.push(object.name.clone());
    }
    // Boards go with their piece: `jw3_A` belongs to `jw3`.
    let stale_boards = found.iter().filter_map(|object| {
        let part = object.part.as_ref()?;
        let piece = part
            .split_once('_')
            .map_or(part.as_str(), |(piece, _)| piece);
        (!kept.contains(piece)).then(|| object.name.clone())
    });
    for name in stale_boards
        .collect::<Vec<_>>()
        .into_iter()
        .chain(stale_groups)
    {
        doc.call_method1("removeObject", (name,))?;
    }

    let mut drawn = Drawn {
        boards: 0,
        groups: 0,
        kept: kept.len(),
    };
    for group in scene.groups.iter().filter(|g| !kept.contains(&g.key)) {
        drawn.boards += draw_group(doc, &app, &part, gui_up, group, &wanted[group.key.as_str()])?;
        drawn.groups += 1;
    }
    doc.call_method0("recompute")?;
    Ok(drawn)
}

fn hash_text(group: &Group) -> String {
    format!("{:016x}", group.fingerprint())
}

/// Every object in the document that carries one of Joinwright's marks.
fn joinwright_objects(doc: &Bound<'_, PyAny>) -> PyResult<Vec<Found>> {
    let text = |object: &Bound<'_, PyAny>, property: &str| -> PyResult<Option<String>> {
        if object.hasattr(property)? {
            Ok(Some(object.getattr(property)?.extract()?))
        } else {
            Ok(None)
        }
    };
    let mut found = Vec::new();
    for object in doc.getattr("Objects")?.try_iter()? {
        let object = object?;
        let piece = text(&object, PIECE_PROPERTY)?;
        let part = text(&object, PART_PROPERTY)?;
        if piece.is_none() && part.is_none() {
            continue;
        }
        found.push(Found {
            name: object.getattr("Name")?.extract()?,
            piece,
            part,
            hash: text(&object, HASH_PROPERTY)?,
        });
    }
    Ok(found)
}

/// Draws one piece as a group of boards and returns how many boards it drew.
fn draw_group(
    doc: &Bound<'_, PyAny>,
    app: &Bound<'_, PyModule>,
    part: &Bound<'_, PyModule>,
    gui_up: bool,
    group: &Group,
    hash: &str,
) -> PyResult<usize> {
    let py = doc.py();
    let folder = doc.call_method1("addObject", ("App::DocumentObjectGroup", &group.key))?;
    folder.setattr("Label", &group.name)?;
    mark(&folder, PIECE_PROPERTY, &group.key)?;
    mark(&folder, HASH_PROPERTY, hash)?;
    for solid in &group.solids {
        let mut shape = make_box(app, part, &solid.block)?;
        if !solid.cuts.is_empty() {
            let tools = PyList::empty(py);
            for cut in &solid.cuts {
                tools.append(make_cut(app, part, cut)?)?;
            }
            let compound = part.call_method1("makeCompound", (tools,))?;
            shape = shape.call_method1("cut", (compound,))?;
        }
        let object = doc.call_method1("addObject", ("Part::Feature", &solid.key))?;
        object.setattr("Label", &solid.label)?;
        object.setattr("Shape", shape)?;
        mark(&object, PART_PROPERTY, &solid.key)?;
        folder.call_method1("addObject", (&object,))?;
        if gui_up {
            object
                .getattr("ViewObject")?
                .setattr("ShapeColor", solid.color)?;
        }
    }
    Ok(group.solids.len())
}

fn mark(object: &Bound<'_, PyAny>, property: &str, value: &str) -> PyResult<()> {
    object.call_method1(
        "addProperty",
        (
            "App::PropertyString",
            property,
            "Joinwright",
            "Made by Joinwright; redrawn from the design",
        ),
    )?;
    object.setattr(property, value)
}

fn vector<'py>(app: &Bound<'py, PyModule>, p: [f64; 3]) -> PyResult<Bound<'py, PyAny>> {
    app.getattr("Vector")?.call1((p[0], p[1], p[2]))
}

fn make_box<'py>(
    app: &Bound<'py, PyModule>,
    part: &Bound<'py, PyModule>,
    block: &Block,
) -> PyResult<Bound<'py, PyAny>> {
    part.call_method1(
        "makeBox",
        (
            block.size[0],
            block.size[1],
            block.size[2],
            vector(app, block.origin)?,
        ),
    )
}

pub(crate) fn make_cut<'py>(
    app: &Bound<'py, PyModule>,
    part: &Bound<'py, PyModule>,
    cut: &Cut,
) -> PyResult<Bound<'py, PyAny>> {
    match cut {
        Cut::Cylinder {
            base,
            axis,
            radius,
            height,
        } => part.call_method1(
            "makeCylinder",
            (*radius, *height, vector(app, *base)?, vector(app, *axis)?),
        ),
        Cut::Block(block) => make_box(app, part, block),
    }
}
