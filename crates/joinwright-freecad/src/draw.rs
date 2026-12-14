//! Draws a scene into a FreeCAD document through FreeCAD's Python API. Each board is one
//! `Part::Feature`: a box with all its holes and grooves cut in a single boolean, which
//! is far faster than one cut per hole. Each piece is a group. A redraw replaces every
//! object Joinwright made before, in one transaction, so it is one undo step.

use joinwright_scene::{Block, Cut, Scene};
use pyo3::prelude::*;
use pyo3::types::PyList;

/// Marks objects Joinwright owns, so a redraw removes only those.
const PART_PROPERTY: &str = "JoinwrightPart";
const PIECE_PROPERTY: &str = "JoinwrightPiece";

pub struct Drawn {
    pub boards: usize,
    pub groups: usize,
}

pub fn draw(py: Python<'_>, doc: &Bound<'_, PyAny>, scene: &Scene) -> PyResult<Drawn> {
    doc.call_method1("openTransaction", ("Joinwright",))?;
    match draw_inside(py, doc, scene) {
        Ok(drawn) => {
            doc.call_method0("commitTransaction")?;
            Ok(drawn)
        }
        Err(error) => {
            doc.call_method0("abortTransaction")?;
            Err(error)
        }
    }
}

fn draw_inside(py: Python<'_>, doc: &Bound<'_, PyAny>, scene: &Scene) -> PyResult<Drawn> {
    let app = py.import("FreeCAD")?;
    let part = py.import("Part")?;
    // FreeCAD keeps `GuiUp` as 0 or 1, not a bool.
    let gui_up = app.getattr("GuiUp")?.is_truthy()?;
    clear(doc)?;
    let mut drawn = Drawn {
        boards: 0,
        groups: 0,
    };
    for group in &scene.groups {
        let folder = doc.call_method1("addObject", ("App::DocumentObjectGroup", &group.key))?;
        folder.setattr("Label", &group.name)?;
        mark(&folder, PIECE_PROPERTY, &group.key)?;
        drawn.groups += 1;
        for solid in &group.solids {
            let mut shape = make_box(&app, &part, &solid.block)?;
            if !solid.cuts.is_empty() {
                let tools = PyList::empty(py);
                for cut in &solid.cuts {
                    tools.append(make_cut(&app, &part, cut)?)?;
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
            drawn.boards += 1;
        }
    }
    doc.call_method0("recompute")?;
    Ok(drawn)
}

/// Removes every object an earlier draw made: boards first, then their groups.
fn clear(doc: &Bound<'_, PyAny>) -> PyResult<()> {
    for property in [PART_PROPERTY, PIECE_PROPERTY] {
        let mut names = Vec::new();
        for object in doc.getattr("Objects")?.try_iter()? {
            let object = object?;
            if object.hasattr(property)? {
                names.push(object.getattr("Name")?.extract::<String>()?);
            }
        }
        for name in names {
            doc.call_method1("removeObject", (name,))?;
        }
    }
    Ok(())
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

fn make_cut<'py>(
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
