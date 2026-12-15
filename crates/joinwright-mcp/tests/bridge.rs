//! The stdio bridge, pointed at a server on a fake FreeCAD served over local HTTP, the
//! way FreeCAD serves it.

mod common;

use common::DOC;
use joinwright_cad::CadHandle;
use joinwright_core::catalog::Catalog;
use joinwright_mcp::bridge::Bridge;
use joinwright_mcp::{JoinwrightServer, Settings};
use rmcp::model::{CallToolRequestParams, CallToolResult, Tool};
use rmcp::service::RunningService;
use rmcp::transport::StreamableHttpClientTransport;
use rmcp::{RoleClient, ServiceExt};
use serde_json::{Value, json};
use std::io::{BufRead, BufReader, Write};
use std::process::{Command, Stdio};
use std::time::Duration;
use tokio::net::TcpListener;
use tokio_util::sync::CancellationToken;

/// A server on a fake FreeCAD, served over HTTP the way FreeCAD serves it.
struct FreeCad {
    shutdown: CancellationToken,
    task: tokio::task::JoinHandle<Result<(), String>>,
}

impl FreeCad {
    async fn on(port: u16, cad: CadHandle) -> FreeCad {
        let listener = TcpListener::bind(("127.0.0.1", port)).await.unwrap();
        let shutdown = CancellationToken::new();
        let server = JoinwrightServer::new(Catalog::builtin(), cad);
        let task = tokio::spawn(joinwright_mcp::http::serve(
            server,
            listener,
            shutdown.clone(),
        ));
        FreeCad { shutdown, task }
    }

    /// FreeCAD quits.
    async fn stop(self) {
        self.shutdown.cancel();
        self.task.await.unwrap().unwrap();
    }
}

fn free_port() -> u16 {
    std::net::TcpListener::bind("127.0.0.1:0")
        .unwrap()
        .local_addr()
        .unwrap()
        .port()
}

fn url(port: u16) -> String {
    format!("http://127.0.0.1:{port}/mcp")
}

/// An agent's client, connected to a bridge to `url` over an in-memory stdio stand-in.
async fn through_bridge(url: &str) -> RunningService<RoleClient, ()> {
    let bridge = Bridge::new(url, Settings::default());
    let (bridge_io, client_io) = tokio::io::duplex(1 << 20);
    tokio::spawn(async move {
        let running = bridge.serve(bridge_io).await.expect("the bridge starts");
        let _ = running.waiting().await;
    });
    ().serve(client_io).await.expect("the agent connects")
}

/// A client straight to the HTTP server, as a client that speaks HTTP would connect.
async fn direct(url: &str) -> RunningService<RoleClient, ()> {
    ().serve(StreamableHttpClientTransport::from_uri(url.to_string()))
        .await
        .expect("connects over HTTP")
}

async fn call(
    client: &RunningService<RoleClient, ()>,
    tool: &str,
    arguments: Value,
) -> CallToolResult {
    client
        .call_tool(
            CallToolRequestParams::new(tool.to_string())
                .with_arguments(arguments.as_object().cloned().unwrap_or_default()),
        )
        .await
        .expect("no protocol error")
}

fn code(result: &CallToolResult) -> Value {
    result
        .structured_content
        .as_ref()
        .map(|body| body["code"].clone())
        .unwrap_or(Value::Null)
}

fn names(tools: &[Tool]) -> Vec<String> {
    let mut names: Vec<String> = tools.iter().map(|tool| tool.name.to_string()).collect();
    names.sort();
    names
}

#[tokio::test]
async fn the_bridge_lists_the_servers_tools_and_passes_results_through_unchanged() {
    let port = free_port();
    let freecad = FreeCad::on(port, common::fake().await).await;
    let agent = through_bridge(&url(port)).await;
    let http = direct(&url(port)).await;

    let bridged = agent.list_all_tools().await.unwrap();
    let served = http.list_all_tools().await.unwrap();
    assert_eq!(
        serde_json::to_value(&bridged).unwrap(),
        serde_json::to_value(&served).unwrap()
    );
    assert_eq!(
        names(&bridged),
        names(&JoinwrightServer::tools(Settings::default()))
    );

    // A picture: image content and structured content, byte for byte.
    let args = json!({ "document": DOC, "width": 64, "height": 64 });
    let through = call(&agent, "view_image", args.clone()).await;
    let straight = call(&http, "view_image", args).await;
    assert_eq!(
        serde_json::to_value(&through).unwrap(),
        serde_json::to_value(&straight).unwrap()
    );
    let content = serde_json::to_value(&through.content).unwrap();
    assert!(
        content
            .as_array()
            .unwrap()
            .iter()
            .any(|block| block["type"] == "image" && block["mimeType"] == "image/png"),
        "{content}"
    );
    // Structured content, byte for byte.
    let args = json!({ "document": DOC });
    let through = call(&agent, "list_objects", args.clone()).await;
    assert!(through.structured_content.is_some());
    assert_eq!(
        serde_json::to_value(&through).unwrap(),
        serde_json::to_value(call(&http, "list_objects", args).await).unwrap()
    );

    // A change made through the bridge is made in FreeCAD.
    let added = call(&agent, "add_carcass", common::add("Bookcase")).await;
    assert_ne!(added.is_error, Some(true), "{added:?}");
    let design = call(&http, "get_design", json!({ "document": DOC })).await;
    assert_eq!(
        design.structured_content.unwrap()["pieces"][0]["name"],
        "Bookcase"
    );

    // A refusal comes through as it was made.
    let args = json!({ "document": DOC, "object": "Nothing" });
    let through = call(&agent, "get_object", args.clone()).await;
    assert_eq!(code(&through), "NO_OBJECT");
    assert_eq!(
        serde_json::to_value(&through).unwrap(),
        serde_json::to_value(call(&http, "get_object", args).await).unwrap()
    );
    let _ = agent.cancel().await;
    let _ = http.cancel().await;
    freecad.stop().await;
}

#[tokio::test]
async fn without_freecad_the_tools_are_listed_and_calls_say_to_start_it() {
    let port = free_port();
    let agent = through_bridge(&url(port)).await;
    let tools = agent.list_all_tools().await.unwrap();
    assert_eq!(
        names(&tools),
        names(&JoinwrightServer::tools(Settings::default()))
    );

    let result = call(&agent, "list_documents", json!({})).await;
    assert_eq!(result.is_error, Some(true));
    assert_eq!(code(&result), "FREECAD_NOT_RUNNING");
    let message = result.structured_content.unwrap()["message"]
        .as_str()
        .unwrap()
        .to_string();
    assert!(
        message.contains("ask the user to start FreeCAD"),
        "{message}"
    );
    assert!(message.contains("Joinwright add-on"), "{message}");

    // FreeCAD starts; the next call reaches it without restarting the bridge.
    let freecad = FreeCad::on(port, common::fake().await).await;
    let result = call(&agent, "list_documents", json!({})).await;
    assert_ne!(result.is_error, Some(true), "{result:?}");
    assert_eq!(
        result.structured_content.unwrap()["documents"][0]["name"],
        DOC
    );
    let _ = agent.cancel().await;
    freecad.stop().await;
}

#[tokio::test]
async fn a_freecad_that_stops_and_starts_again_is_reached_again() {
    let port = free_port();
    let freecad = FreeCad::on(port, common::fake().await).await;
    let agent = through_bridge(&url(port)).await;
    assert_ne!(
        call(&agent, "list_documents", json!({})).await.is_error,
        Some(true)
    );

    freecad.stop().await;
    let result = call(&agent, "list_documents", json!({})).await;
    assert_eq!(code(&result), "FREECAD_NOT_RUNNING", "{result:?}");

    let freecad = FreeCad::on(port, common::fake().await).await;
    let result = call(&agent, "list_documents", json!({})).await;
    assert_ne!(result.is_error, Some(true), "{result:?}");
    let _ = agent.cancel().await;
    freecad.stop().await;
}

#[tokio::test]
async fn a_restart_between_calls_gets_a_new_session_instead_of_failing() {
    let port = free_port();
    let freecad = FreeCad::on(port, common::fake().await).await;
    let agent = through_bridge(&url(port)).await;
    assert_ne!(
        call(&agent, "list_documents", json!({})).await.is_error,
        Some(true)
    );

    // FreeCAD restarts while the agent is thinking: the bridge's session id is stale.
    freecad.stop().await;
    let cad = joinwright_cad::CadHandle::inline(joinwright_cad::fake::FakeCad::new());
    cad.run(|cad| cad.new_document("Second").map(|_| ()))
        .await
        .unwrap()
        .unwrap();
    let freecad = FreeCad::on(port, cad).await;
    for _ in 0..2 {
        let result = call(&agent, "list_documents", json!({})).await;
        assert_ne!(result.is_error, Some(true), "{result:?}");
        assert_eq!(
            result.structured_content.unwrap()["documents"][0]["name"],
            "Second"
        );
    }
    let _ = agent.cancel().await;
    freecad.stop().await;
}

/// Reads one line from the bridge's stdout, failing the test if none comes in time.
fn line(lines: &std::sync::mpsc::Receiver<String>) -> Value {
    let line = lines
        .recv_timeout(Duration::from_secs(30))
        .expect("the bridge answered on stdout");
    serde_json::from_str(&line).unwrap_or_else(|_| panic!("stdout must be JSON-RPC: {line:?}"))
}

#[test]
fn the_program_speaks_only_json_rpc_on_stdout() {
    let port = free_port();
    let mut bridge = Command::new(env!("CARGO_BIN_EXE_joinwright-mcp"))
        .args(["--url", &url(port)])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let mut stdin = bridge.stdin.take().unwrap();
    let stdout = bridge.stdout.take().unwrap();
    let (send, lines) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        for line in BufReader::new(stdout).lines().map_while(Result::ok) {
            let _ = send.send(line);
        }
    });
    for message in [
        r#"{"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-06-18","capabilities":{},"clientInfo":{"name":"test","version":"0"}}}"#,
        r#"{"jsonrpc":"2.0","method":"notifications/initialized"}"#,
        r#"{"jsonrpc":"2.0","id":2,"method":"tools/list"}"#,
        r#"{"jsonrpc":"2.0","id":3,"method":"tools/call","params":{"name":"list_documents","arguments":{}}}"#,
    ] {
        writeln!(stdin, "{message}").unwrap();
    }
    stdin.flush().unwrap();
    // Requests run side by side, so answers can come in any order.
    let mut answers: Vec<Value> = (0..3).map(|_| line(&lines)).collect();
    answers.sort_by_key(|answer| answer["id"].as_u64());
    let [initialized, listed, called] = <[Value; 3]>::try_from(answers).unwrap();
    assert_eq!(initialized["id"], 1);
    assert_eq!(initialized["result"]["serverInfo"]["name"], "joinwright");
    assert_eq!(listed["id"], 2);
    assert!(listed["result"]["tools"].as_array().unwrap().len() > 20);
    assert_eq!(called["id"], 3);
    assert_eq!(called["result"]["isError"], true);
    assert_eq!(
        called["result"]["structuredContent"]["code"],
        "FREECAD_NOT_RUNNING"
    );
    // Closing stdin ends the bridge, with nothing more on stdout.
    drop(stdin);
    let status = bridge.wait().unwrap();
    assert!(status.success(), "{status}");
    assert!(lines.recv_timeout(Duration::from_secs(5)).is_err());
}

#[test]
fn help_and_refusals_go_to_stderr() {
    let help = Command::new(env!("CARGO_BIN_EXE_joinwright-mcp"))
        .arg("--help")
        .output()
        .unwrap();
    assert!(help.status.success());
    assert!(help.stdout.is_empty());
    let text = String::from_utf8_lossy(&help.stderr);
    assert!(text.contains("--url"), "{text}");
    assert!(text.contains("47652"), "{text}");

    let refused = Command::new(env!("CARGO_BIN_EXE_joinwright-mcp"))
        .args(["--url", "http://example.com:80/mcp"])
        .output()
        .unwrap();
    assert_eq!(refused.status.code(), Some(2));
    assert!(refused.stdout.is_empty());
    assert!(String::from_utf8_lossy(&refused.stderr).contains("loopback"));
}

#[tokio::test]
async fn the_bridge_lists_and_reads_the_guide_and_prompt_with_or_without_freecad() {
    use rmcp::model::{GetPromptRequestParams, ReadResourceRequestParams};
    let port = free_port();
    let agent = through_bridge(&url(port)).await;
    let guide = "joinwright://design-guide";
    // Without FreeCAD, from the bridge itself.
    let resources = agent.list_all_resources().await.unwrap();
    assert!(resources.iter().any(|r| r.uri == guide), "{resources:?}");
    let alone = agent
        .read_resource(ReadResourceRequestParams::new(guide))
        .await
        .unwrap();
    let prompts = agent.list_all_prompts().await.unwrap();
    assert!(prompts.iter().any(|p| p.name == "design_furniture"));
    let prompt = agent
        .get_prompt(GetPromptRequestParams::new("design_furniture"))
        .await
        .unwrap();
    // With FreeCAD, passed on unchanged: the same as asking FreeCAD directly.
    let freecad = FreeCad::on(port, common::fake().await).await;
    let http = direct(&url(port)).await;
    let read = agent
        .read_resource(ReadResourceRequestParams::new(guide))
        .await
        .unwrap();
    assert_eq!(
        serde_json::to_value(&read).unwrap(),
        serde_json::to_value(&alone).unwrap()
    );
    assert_eq!(
        serde_json::to_value(agent.list_all_prompts().await.unwrap()).unwrap(),
        serde_json::to_value(http.list_all_prompts().await.unwrap()).unwrap()
    );
    let served = http
        .get_prompt(GetPromptRequestParams::new("design_furniture"))
        .await
        .unwrap();
    assert_eq!(
        serde_json::to_value(&prompt).unwrap(),
        serde_json::to_value(&served).unwrap()
    );
    let _ = agent.cancel().await;
    let _ = http.cancel().await;
    freecad.stop().await;
}

/// A FreeCAD add-on from before prompts and resources: it offers tools only, and
/// answers anything else with method not found.
#[derive(Clone)]
struct OldAddOn;

impl rmcp::ServerHandler for OldAddOn {
    fn get_info(&self) -> rmcp::model::ServerConfig {
        rmcp::model::ServerConfig::new(
            rmcp::model::ServerCapabilities::builder()
                .enable_tools()
                .build(),
        )
    }
}

#[tokio::test]
async fn an_older_freecad_without_prompts_or_resources_gets_the_bridge_s_own() {
    use rmcp::model::{GetPromptRequestParams, ReadResourceRequestParams};
    use rmcp::transport::streamable_http_server::{
        StreamableHttpServerConfig, StreamableHttpService, session::local::LocalSessionManager,
    };
    let listener = TcpListener::bind(("127.0.0.1", 0)).await.unwrap();
    let port = listener.local_addr().unwrap().port();
    let shutdown = CancellationToken::new();
    let service = StreamableHttpService::new(
        || Ok(OldAddOn),
        LocalSessionManager::default().into(),
        StreamableHttpServerConfig::default().with_cancellation_token(shutdown.child_token()),
    );
    let router = axum::Router::new().route_service("/mcp", service);
    let stop = shutdown.clone();
    let server = tokio::spawn(async move {
        axum::serve(listener, router)
            .with_graceful_shutdown(async move { stop.cancelled().await })
            .await
    });
    // FreeCAD itself refuses them.
    let http = direct(&url(port)).await;
    assert!(http.list_all_prompts().await.is_err());
    // The bridge serves its own copies instead.
    let agent = through_bridge(&url(port)).await;
    let prompts = agent.list_all_prompts().await.unwrap();
    assert!(prompts.iter().any(|p| p.name == "design_furniture"));
    agent
        .get_prompt(GetPromptRequestParams::new("design_furniture"))
        .await
        .unwrap();
    let resources = agent.list_all_resources().await.unwrap();
    assert!(
        resources
            .iter()
            .any(|r| r.uri == "joinwright://design-guide")
    );
    agent
        .read_resource(ReadResourceRequestParams::new("joinwright://design-guide"))
        .await
        .unwrap();
    let _ = agent.cancel().await;
    let _ = http.cancel().await;
    shutdown.cancel();
    let _ = server.await;
}
