//! The HTTP transport, served in-process on a free port and spoken to over raw TCP.

use joinwright_cad::CadHandle;
use joinwright_cad::fake::FakeCad;
use joinwright_core::catalog::Catalog;
use joinwright_mcp::JoinwrightServer;
use joinwright_mcp::http::{MAX_REQUEST_BODY_BYTES, serve};
use std::net::SocketAddr;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};
use tokio_util::sync::CancellationToken;

const INITIALIZE: &str = r#"{"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-06-18","capabilities":{},"clientInfo":{"name":"test","version":"0"}}}"#;

struct Running {
    address: SocketAddr,
    shutdown: CancellationToken,
    task: tokio::task::JoinHandle<Result<(), String>>,
}

async fn start() -> Running {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    let shutdown = CancellationToken::new();
    let server = JoinwrightServer::new(Catalog::builtin(), CadHandle::inline(FakeCad::new()));
    let task = tokio::spawn(serve(server, listener, shutdown.clone()));
    Running {
        address,
        shutdown,
        task,
    }
}

impl Running {
    async fn stop(self) {
        self.shutdown.cancel();
        self.task.await.unwrap().unwrap();
    }

    /// POSTs `body` to /mcp with the given extra headers and returns the status code
    /// and the whole response as text.
    async fn post(&self, headers: &[(&str, String)], body: &[u8]) -> (u16, String) {
        let mut stream = TcpStream::connect(self.address).await.unwrap();
        let mut request = format!(
            "POST /mcp HTTP/1.1\r\nContent-Type: application/json\r\nAccept: application/json, text/event-stream\r\nContent-Length: {}\r\nConnection: close\r\n",
            body.len()
        );
        let mut has_host = false;
        for (name, value) in headers {
            has_host |= name.eq_ignore_ascii_case("host");
            request.push_str(&format!("{name}: {value}\r\n"));
        }
        if !has_host {
            request.push_str(&format!("Host: {}\r\n", self.address));
        }
        request.push_str("\r\n");
        stream.write_all(request.as_bytes()).await.unwrap();
        // The server may answer before reading a body that is too large and close the
        // connection, so a failed write is not a failure here.
        let _ = stream.write_all(body).await;
        let mut response = Vec::new();
        let _ = stream.read_to_end(&mut response).await;
        let text = String::from_utf8_lossy(&response).into_owned();
        let status = text
            .split_whitespace()
            .nth(1)
            .and_then(|code| code.parse().ok())
            .unwrap_or_else(|| panic!("no status line in {text:?}"));
        (status, text)
    }
}

#[tokio::test]
async fn a_foreign_host_is_forbidden_and_a_local_client_is_served() {
    let running = start().await;
    let (status, text) = running
        .post(
            &[("Host", "evil.example".to_string())],
            INITIALIZE.as_bytes(),
        )
        .await;
    assert_eq!(status, 403, "{text}");

    let (status, text) = running.post(&[], INITIALIZE.as_bytes()).await;
    assert_eq!(status, 200, "{text}");
    assert!(text.contains(r#""name":"joinwright""#), "{text}");
    running.stop().await;
}

#[tokio::test]
async fn only_local_browser_origins_are_allowed() {
    let running = start().await;
    let port = running.address.port();
    let (status, text) = running
        .post(
            &[("Origin", "https://evil.example".to_string())],
            INITIALIZE.as_bytes(),
        )
        .await;
    assert_eq!(status, 403, "{text}");
    for origin in [
        format!("http://localhost:{port}"),
        format!("http://127.0.0.1:{port}"),
    ] {
        let (status, text) = running
            .post(&[("Origin", origin.clone())], INITIALIZE.as_bytes())
            .await;
        assert_eq!(status, 200, "{origin}: {text}");
    }
    running.stop().await;
}

#[tokio::test]
async fn an_oversized_body_is_refused() {
    assert_eq!(MAX_REQUEST_BODY_BYTES, 8 * 1024 * 1024);
    let running = start().await;
    let padded = |bytes: usize| {
        let padding = "x".repeat(bytes);
        format!(
            r#"{{"jsonrpc":"2.0","id":1,"method":"initialize","params":{{"padding":"{padding}"}}}}"#
        )
    };
    let (status, text) = running
        .post(&[], padded(MAX_REQUEST_BODY_BYTES).as_bytes())
        .await;
    assert_eq!(status, 413, "{}", &text[..text.len().min(300)]);
    // Above rmcp's own 4 MiB default but under ours: the limit is the one set here.
    let (status, text) = running.post(&[], padded(5 * 1024 * 1024).as_bytes()).await;
    assert_ne!(status, 413, "{}", &text[..text.len().min(300)]);
    running.stop().await;
}
