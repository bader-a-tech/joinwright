mod common;

use rmcp::model::ReadResourceRequestParams;

#[tokio::test]
async fn the_server_introduces_itself() {
    let h = common::start().await;
    let info = h.client.peer_info().expect("server info");
    let server = info.server_info.as_ref().expect("named");
    assert_eq!(server.name, "joinwright");
    assert!(
        info.instructions
            .as_deref()
            .unwrap_or_default()
            .contains("get_catalog")
    );
    assert!(
        info.instructions
            .as_deref()
            .unwrap_or_default()
            .contains("document")
    );
    h.stop().await;
}

#[tokio::test]
async fn the_catalog_is_a_tool_and_a_resource() {
    let h = common::start().await;
    let catalog = h.ok("get_catalog", serde_json::json!({})).await;
    assert_eq!(catalog["version"], "2026.12.0");
    assert!(
        catalog["materials"]
            .as_array()
            .unwrap()
            .iter()
            .any(|m| m["id"] == "melamine-white-18")
    );

    let read = h
        .client
        .read_resource(ReadResourceRequestParams::new("joinwright://catalog"))
        .await
        .unwrap();
    let text = serde_json::to_string(&read).unwrap();
    assert!(text.contains("melamine-white-18"));
    h.stop().await;
}
