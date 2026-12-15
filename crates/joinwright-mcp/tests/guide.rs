//! The design guide resource and the prompt that starts a design session with it.

mod common;

use rmcp::model::{GetPromptRequestParams, ReadResourceRequestParams};
use serde_json::json;

const GUIDE: &str = "joinwright://design-guide";

#[tokio::test]
async fn the_design_guide_is_a_resource_with_the_sizes_and_the_room() {
    let h = common::start().await;
    let resources = h.client.list_all_resources().await.unwrap();
    let guide = resources
        .iter()
        .find(|resource| resource.uri == GUIDE)
        .expect("the guide is listed");
    assert_eq!(guide.mime_type.as_deref(), Some("text/markdown"));
    assert!(resources.iter().any(|r| r.uri == "joinwright://catalog"));

    let read = h
        .client
        .read_resource(ReadResourceRequestParams::new(GUIDE))
        .await
        .unwrap();
    let body = serde_json::to_value(&read).unwrap();
    let text = body["contents"][0]["text"].as_str().unwrap();
    for words in [
        "560 to 580",
        "100 to 150 mm plinth",
        "38 mm",
        "20 to 30 mm",
        "300 to 350 deep",
        "500 to 600 mm above the worktop",
        "580 to 650",
        "1700 to 1800",
        "280 to 350",
        "250 to 350 mm between shelves",
        "720 to 760",
        "600 to 800 deep",
        "no wider than 600",
        "graduated",
        "place_piece",
        "rotation",
        "front left bottom corner",
        "counterclockwise seen from above",
        "create_shape",
        "PIECES_OVERLAP",
        "world_bounds",
        "You decide",
    ] {
        assert!(text.contains(words), "the guide should say {words:?}");
    }
    // Written plainly: no long dashes anywhere.
    assert!(
        !text.contains('\u{2013}') && !text.contains('\u{2014}'),
        "the guide has a long dash"
    );
    h.stop().await;
}

#[tokio::test]
async fn the_design_furniture_prompt_starts_with_the_guide() {
    let h = common::start().await;
    let prompts = h.client.list_all_prompts().await.unwrap();
    let prompt = prompts
        .iter()
        .find(|prompt| prompt.name == "design_furniture")
        .expect("the prompt is listed");
    assert!(
        prompt
            .description
            .as_deref()
            .unwrap_or_default()
            .contains("design guide")
    );
    let arguments = json!({ "request": "a kitchen along a 3 m wall" });
    let got = h
        .client
        .get_prompt(
            GetPromptRequestParams::new("design_furniture")
                .with_arguments(arguments.as_object().unwrap().clone()),
        )
        .await
        .unwrap();
    let body = serde_json::to_string(&got).unwrap();
    assert!(body.contains("a kitchen along a 3 m wall"), "{body}");
    assert!(body.contains(GUIDE), "{body}");
    assert!(
        body.contains("560 to 580"),
        "the guide comes with it: {body}"
    );
    // The request is optional.
    h.client
        .get_prompt(GetPromptRequestParams::new("design_furniture"))
        .await
        .unwrap();
    // An unknown prompt is an error, not an empty one.
    assert!(
        h.client
            .get_prompt(GetPromptRequestParams::new("design_spaceship"))
            .await
            .is_err()
    );
    h.stop().await;
}

#[tokio::test]
async fn the_instructions_point_at_the_guide_and_place_piece() {
    let h = common::start().await;
    let info = h.client.peer_info().expect("server info");
    let instructions = info.instructions.as_deref().unwrap_or_default();
    for words in [GUIDE, "design_furniture", "place_piece", "PIECES_OVERLAP"] {
        assert!(instructions.contains(words), "{words}: {instructions}");
    }
    h.stop().await;
}
