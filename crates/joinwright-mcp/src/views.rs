//! The JSON shapes tools return.

use joinwright_core::geometry::{Direction, Vec3};
use joinwright_core::material::MaterialId;
use joinwright_core::part::{Part, Role};
use joinwright_core::piece::PieceId;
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

/// A kept change. With a project file, `saved` says whether it reached the file and,
/// if not, `save_error` says why; the change is kept in memory either way.
pub(crate) fn applied(applied: &Applied, saved: Option<Result<(), String>>) -> CallToolResult {
    let mut body = serde_json::to_value(applied).expect("applied changes serialize");
    match saved {
        Some(Ok(())) => body["saved"] = json!(true),
        Some(Err(reason)) => {
            body["saved"] = json!(false);
            body["save_error"] = json!(reason);
        }
        None => {}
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

/// The whole current design.
#[derive(Serialize)]
pub(crate) struct Design<'a> {
    revision: u64,
    catalog_version: &'a str,
    pieces: Vec<PieceView<'a>>,
}

#[derive(Serialize)]
struct PieceView<'a> {
    id: PieceId,
    name: &'a str,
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
    /// The corner nearest the piece's origin.
    position: Vec3,
    /// The faces whose edges are banded.
    edge_banding: Vec<Direction>,
}

pub(crate) fn design(engine: &Engine) -> Design<'_> {
    let project = engine.project();
    let pieces = project
        .pieces
        .iter()
        .map(|spec| {
            let parts = engine
                .pieces()
                .iter()
                .find(|piece| piece.id == spec.id)
                .map(|piece| piece.parts.iter().map(part).collect())
                .unwrap_or_default();
            PieceView {
                id: spec.id,
                name: &spec.name,
                template: match &spec.template {
                    Template::Carcass(carcass) => TemplateView::Carcass { carcass },
                },
                parts,
            }
        })
        .collect();
    Design {
        revision: engine.revision(),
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
