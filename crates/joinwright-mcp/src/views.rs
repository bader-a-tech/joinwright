//! The JSON shapes tools return.

use rmcp::model::CallToolResult;
use serde::Serialize;

/// A successful result: structured content plus the same JSON as text for clients that
/// only read text (`CallToolResult::structured` fills both).
pub(crate) fn structured(value: &impl Serialize) -> CallToolResult {
    CallToolResult::structured(serde_json::to_value(value).expect("tool results always serialize"))
}
