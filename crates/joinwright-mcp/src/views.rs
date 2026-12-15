//! The JSON shapes tools return.

use joinwright_cad::{CadError, CadErrorKind, DrawReport};
use joinwright_core::geometry::{Aabb, Direction, Vec3};
use joinwright_core::material::MaterialId;
use joinwright_core::part::{Part, Role};
use joinwright_core::piece::{PieceId, Placement};
use joinwright_core::project::{Project, ProjectError};
use joinwright_core::template::{CarcassParams, Template};
use joinwright_engine::{Applied, Engine, Rejection};
use rmcp::model::{CallToolResult, ContentBlock};
use serde::Serialize;
use serde_json::{Value, json};

/// A successful result: structured content plus the same JSON as text for clients that
/// only read text (`CallToolResult::structured` fills both).
pub(crate) fn structured(value: &impl Serialize) -> CallToolResult {
    CallToolResult::structured(serde_json::to_value(value).expect("tool results always serialize"))
}

/// A successful result led by a short `summary` for the agent to read, followed by the
/// same JSON as the structured content for clients that only read text.
pub(crate) fn summarized(summary: String, value: &impl Serialize) -> CallToolResult {
    let mut result = structured(value);
    result.content.insert(0, ContentBlock::text(summary));
    result
}

/// An argument that has the right type but is out of bounds, refused before FreeCAD
/// sees it. `field` is its path in the arguments, such as `shape.length`.
pub(crate) fn bad_field(field: &str, why: impl std::fmt::Display) -> CallToolResult {
    coded("INVALID_ARGUMENTS", format!("`{field}` {why}"))
}

/// A kept change: the piece it added, every part it touched and its warnings, and with
/// `drawn` what was drawn in FreeCAD. A change that changed nothing has no `drawn`.
///
/// The engine's revision is left out. The engine is rebuilt from the document for
/// every call, so its count would always be 1 and mean nothing.
pub(crate) fn applied(applied: &Applied, drawn: Option<&DrawReport>) -> CallToolResult {
    let mut body = serde_json::to_value(applied).expect("applied changes serialize");
    let fields = body.as_object_mut().expect("applied changes are an object");
    fields.remove("revision");
    if let Some(drawn) = drawn {
        fields.insert(
            "drawn".to_string(),
            serde_json::to_value(drawn).expect("draw reports serialize"),
        );
    }
    CallToolResult::structured(body)
}

/// A refused change: `{ code, message, issues }`, with `issues` only for an invalid
/// design. The text content is the message, which already says everything.
pub(crate) fn refused(rejection: &Rejection) -> CallToolResult {
    let message = rejection.to_string();
    let mut body = json!({ "code": rejection.code(), "message": message });
    if let Rejection::Invalid(report) = rejection {
        body["issues"] = serde_json::to_value(&report.issues).expect("issues serialize");
    }
    error(body, message)
}

/// Arguments that don't fit the tool's input schema, refused before the engine sees them.
pub(crate) fn invalid_arguments(detail: &str) -> CallToolResult {
    coded(
        "INVALID_ARGUMENTS",
        format!("the arguments don't fit this tool's input schema: {detail}"),
    )
}

/// A project the engine never saw because it could not be read: bad JSON for a
/// project, an unsupported schema version or two pieces sharing an id.
pub(crate) fn invalid_project(error: &ProjectError) -> CallToolResult {
    coded("INVALID_PROJECT", error.to_string())
}

/// A cut list or hardware list that could not be made. A valid design never gives one.
pub(crate) fn output_failed(error: &impl std::fmt::Display) -> CallToolResult {
    coded("OUTPUT_FAILED", error.to_string())
}

/// What FreeCAD refused or failed to do, with a code for each kind of [`CadError`].
pub(crate) fn cad_error(error: &CadError) -> CallToolResult {
    let code = match error.kind {
        CadErrorKind::NoDocument => "NO_DOCUMENT",
        CadErrorKind::NoObject => "NO_OBJECT",
        CadErrorKind::InvalidArgument => "INVALID_ARGUMENTS",
        CadErrorKind::NotPossible => "NOT_POSSIBLE",
        CadErrorKind::NoGui => "NO_GUI",
        CadErrorKind::Disabled => "DISABLED",
        CadErrorKind::Failed => "FREECAD_FAILED",
        CadErrorKind::UserEditing => "USER_EDITING",
    };
    let mut message = error.message.clone();
    if error.kind == CadErrorKind::NoDocument {
        message.push_str("; list_documents shows the open documents and their names");
    }
    coded(code, message)
}

/// The furniture design stored in a document that can't be read or no longer passes
/// its checks, such as after a hand edit of its property.
pub(crate) fn invalid_stored_design(
    document: &str,
    why: &impl std::fmt::Display,
) -> CallToolResult {
    coded(
        "INVALID_STORED_DESIGN",
        format!(
            "the furniture design stored in document {document:?} can't be used ({why}); undo the change that broke it, or replace the design with import_project"
        ),
    )
}

/// Work on the engine that panicked or never finished. It is a bug in Joinwright, not
/// in the request.
pub(crate) fn internal_error(detail: &str) -> CallToolResult {
    coded(
        "INTERNAL_ERROR",
        format!(
            "Joinwright failed inside while doing this ({detail}); call get_design to see the design as it is now"
        ),
    )
}

/// The bridge found nothing answering at `url`.
pub(crate) fn not_running(url: &str) -> CallToolResult {
    coded(
        "FREECAD_NOT_RUNNING",
        format!(
            "FreeCAD isn't running with Joinwright: nothing answers at {url}. Nothing was done. Please ask the user to start FreeCAD with the Joinwright add-on installed (it says where agents can connect in its Report view), then call this again."
        ),
    )
}

/// The bridge lost FreeCAD at `url` during a call, so it can't say whether the call
/// was done.
pub(crate) fn lost(url: &str, detail: &str) -> CallToolResult {
    coded(
        "FREECAD_NOT_RUNNING",
        format!(
            "The connection to FreeCAD at {url} was lost during this call ({detail}), so it may or may not have been done. FreeCAD may have stopped or restarted. If it is running, read the document (list_documents, list_objects or get_design) before trying again; if it isn't, ask the user to start FreeCAD with the Joinwright add-on installed."
        ),
    )
}

fn coded(code: &str, message: String) -> CallToolResult {
    error(json!({ "code": code, "message": message }), message)
}

/// Rows for programs, and the same rows as CSV for a person or a spreadsheet.
#[derive(Serialize)]
pub(crate) struct Output<'a, R> {
    pub(crate) rows: &'a [R],
    pub(crate) csv: String,
}

/// The project file, as one JSON object `import_project` takes back.
#[derive(Serialize)]
pub(crate) struct Export<'a> {
    pub(crate) project: &'a Project,
}

fn error(body: Value, message: String) -> CallToolResult {
    let mut result = CallToolResult::structured_error(body);
    result.content = vec![ContentBlock::text(message)];
    result
}

/// The whole design in one document.
#[derive(Serialize)]
pub(crate) struct Design<'a> {
    document: &'a str,
    catalog_version: &'a str,
    pieces: Vec<PieceView<'a>>,
}

#[derive(Serialize)]
struct PieceView<'a> {
    id: PieceId,
    name: &'a str,
    /// Where the piece stands in the room, or `null` when it stands in the row of
    /// unplaced pieces.
    placement: Option<&'a Placement>,
    /// The box the piece's boards fill in the room, where FreeCAD draws them.
    world_bounds: Option<Aabb>,
    #[serde(flatten)]
    template: TemplateView<'a>,
    parts: Vec<PartView<'a>>,
}

/// The template's name beside its parameters, which sit under a key of the same name.
#[derive(Serialize)]
#[serde(tag = "template", rename_all = "snake_case")]
enum TemplateView<'a> {
    Carcass { carcass: &'a CarcassParams },
}

#[derive(Serialize)]
struct PartView<'a> {
    label: &'a str,
    role: Role,
    material: &'a MaterialId,
    size: Vec3,
    /// The corner nearest the piece's origin, in the piece's own frame, before its
    /// placement.
    position: Vec3,
    /// The faces whose edges are banded.
    edge_banding: Vec<Direction>,
}

pub(crate) fn design<'a>(document: &'a str, engine: &'a Engine) -> Design<'a> {
    let project = engine.project();
    let built = engine.pieces();
    let places = joinwright_scene::layout(built);
    let pieces = project
        .pieces
        .iter()
        .map(|spec| {
            let found = built
                .iter()
                .zip(&places)
                .find(|(piece, _)| piece.id == spec.id);
            let parts = found
                .map(|(piece, _)| piece.parts.iter().map(part).collect())
                .unwrap_or_default();
            let world_bounds =
                found.and_then(|(piece, place)| piece.bounds().map(|bounds| place.aabb(&bounds)));
            PieceView {
                id: spec.id,
                name: &spec.name,
                placement: spec.placement.as_ref(),
                world_bounds,
                template: match &spec.template {
                    Template::Carcass(carcass) => TemplateView::Carcass { carcass },
                },
                parts,
            }
        })
        .collect();
    Design {
        document,
        catalog_version: &project.catalog_version,
        pieces,
    }
}

fn part(part: &Part) -> PartView<'_> {
    PartView {
        label: &part.label,
        role: part.role,
        material: &part.material,
        size: part.bounds.size(),
        position: part.bounds.min,
        edge_banding: part.edge_banding.keys().copied().collect(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_freecad_error_kind_has_its_code() {
        let kinds = [
            (CadErrorKind::NoDocument, "NO_DOCUMENT"),
            (CadErrorKind::NoObject, "NO_OBJECT"),
            (CadErrorKind::InvalidArgument, "INVALID_ARGUMENTS"),
            (CadErrorKind::NotPossible, "NOT_POSSIBLE"),
            (CadErrorKind::NoGui, "NO_GUI"),
            (CadErrorKind::Disabled, "DISABLED"),
            (CadErrorKind::Failed, "FREECAD_FAILED"),
            (CadErrorKind::UserEditing, "USER_EDITING"),
        ];
        for (kind, code) in kinds {
            let result = cad_error(&CadError::new(kind, "what happened"));
            assert_eq!(result.is_error, Some(true));
            let body = result.structured_content.unwrap();
            assert_eq!(body["code"], code);
            assert!(
                body["message"]
                    .as_str()
                    .unwrap()
                    .starts_with("what happened")
            );
        }
    }
}
