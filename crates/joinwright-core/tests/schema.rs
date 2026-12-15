#![cfg(feature = "schema")]

use joinwright_core::template::{BackStyle, CarcassParams, Connector, Template};
use joinwright_core::units::{Length, ParseLengthError};
use serde_json::{Value, json};

fn strings(value: &Value) -> Vec<&str> {
    value
        .as_array()
        .unwrap_or_else(|| panic!("expected an array, got {value}"))
        .iter()
        .map(|v| v.as_str().unwrap())
        .collect()
}

/// Every tagged variant must require its tag and refuse other fields, as serde does.
fn assert_tagged_variants_are_closed(schema: &Value, tag: &str, variants: &[&str]) {
    let one_of = schema["oneOf"].as_array().expect("a oneOf of variants");
    let mut seen = Vec::new();
    for variant in one_of {
        assert_eq!(variant["additionalProperties"], false, "{variant}");
        assert!(strings(&variant["required"]).contains(&tag), "{variant}");
        seen.push(variant["properties"][tag]["const"].as_str().unwrap());
    }
    assert_eq!(seen, variants);
}

#[test]
fn tagged_enum_schemas_match_what_serde_accepts() {
    let back = serde_json::to_value(schemars::schema_for!(BackStyle)).unwrap();
    assert_tagged_variants_are_closed(&back, "style", &["open", "grooved", "applied"]);
    let connector = serde_json::to_value(schemars::schema_for!(Connector)).unwrap();
    assert_tagged_variants_are_closed(&connector, "type", &["cam_dowel", "confirmat"]);

    // serde refuses what the schemas refuse.
    let extra = json!({ "style": "grooved", "material": "hdf-3", "screw": "screw-4x30" });
    assert!(serde_json::from_value::<BackStyle>(extra).is_err());
    let untagged = json!({ "screw": "confirmat-7x50" });
    assert!(serde_json::from_value::<Connector>(untagged).is_err());
}

#[test]
fn the_template_schema_carries_its_tag_beside_the_carcass_fields() {
    let schema = serde_json::to_value(schemars::schema_for!(Template)).unwrap();
    assert_tagged_variants_are_closed(&schema, "template", &["carcass"]);
    let carcass = &schema["oneOf"][0];
    let required = strings(&carcass["required"]);
    for field in ["width", "back", "connector"] {
        assert!(
            required.contains(&field),
            "{field} missing from {required:?}"
        );
    }
    for optional in [
        "front_edge_band",
        "fixed_shelves",
        "adjustable_shelves",
        "shelf_pin",
    ] {
        assert!(!required.contains(&optional), "{optional} has a default");
    }
    assert_eq!(carcass["properties"]["shelf_pin"]["default"], "shelf-pin-5");

    // And serde reads exactly that shape, numbers for lengths included.
    let template: Template = serde_json::from_value(json!({
        "template": "carcass",
        "width": 800, "height": "720", "depth": 560.5,
        "material": "melamine-white-18",
        "top_bottom": "between_sides",
        "back": { "style": "open" },
        "connector": { "type": "confirmat", "screw": "confirmat-7x50" }
    }))
    .unwrap();
    let Template::Carcass(params) = template;
    assert_eq!(params.depth, Length::tenth_mm(5605));
    assert_eq!(params.shelf_pin.0, "shelf-pin-5");
}

#[test]
fn a_length_schema_takes_strings_and_numbers() {
    let schema = serde_json::to_value(schemars::schema_for!(Length)).unwrap();
    let text = schema.to_string();
    assert!(
        text.contains("\"string\"") && text.contains("\"number\""),
        "{text}"
    );
}

#[test]
fn the_length_pattern_matches_exactly_the_strings_parse_mm_reads() {
    let schema = serde_json::to_value(schemars::schema_for!(Length)).unwrap();
    let string = schema["oneOf"]
        .as_array()
        .unwrap()
        .iter()
        .find(|branch| branch["type"] == "string")
        .expect("a string branch");
    let pattern = regex::Regex::new(string["pattern"].as_str().unwrap()).unwrap();
    let samples = [
        "18",
        "18.5",
        "0.4",
        ".5",
        "5.",
        "-.5",
        "-0",
        "1.5000",
        "-2.25",
        " 600 ",
        "\t7\n",
        "0.001",
        "1.123",
        "1.1230000",
        "007",
        "",
        " ",
        "-",
        ".",
        "1.2.3",
        "1,5",
        "12mm",
        "+5",
        "- 5",
        "1e2",
        "0x10",
        "1.2345",
        "1.0001",
        "-1.2345",
        ".0005",
        "\u{0661}\u{0662}",
    ];
    for text in samples {
        let parsed = Length::parse_mm(text);
        assert_eq!(
            pattern.is_match(text),
            parsed.is_ok(),
            "{text:?}: pattern and parse_mm disagree ({parsed:?})"
        );
    }
    // The one thing a pattern can't say is the size limit: these match it, and
    // parse_mm refuses them only as too large.
    for text in ["99999999999999999", "-9223372036854775.809"] {
        assert!(pattern.is_match(text), "{text:?}");
        assert!(
            matches!(Length::parse_mm(text), Err(ParseLengthError::OutOfRange(_))),
            "{text:?}"
        );
    }
}

#[test]
fn the_length_schema_states_the_number_limits() {
    let schema = serde_json::to_value(schemars::schema_for!(Length)).unwrap();
    let number = &schema["oneOf"][0];
    assert_eq!(number["type"], "number");
    let max = number["maximum"].as_i64().unwrap();
    let min = number["minimum"].as_i64().unwrap();
    assert_eq!(Length::parse_mm(&max.to_string()), Ok(Length::mm(max)));
    assert_eq!(Length::parse_mm(&min.to_string()), Ok(Length::mm(min)));
    assert!(Length::parse_mm(&(max + 1).to_string()).is_err());
    assert!(Length::parse_mm(&(min - 1).to_string()).is_err());
    let description = schema["description"].as_str().unwrap();
    assert!(description.contains("at most 3 decimals"), "{description}");
    assert!(
        description.contains("returned as a string"),
        "{description}"
    );
}

#[test]
fn the_carcass_schema_lists_required_fields_and_rejects_extras() {
    let schema = serde_json::to_value(schemars::schema_for!(CarcassParams)).unwrap();
    let required: Vec<&str> = schema["required"]
        .as_array()
        .unwrap()
        .iter()
        .map(|v| v.as_str().unwrap())
        .collect();
    for field in [
        "width",
        "height",
        "depth",
        "material",
        "top_bottom",
        "back",
        "connector",
    ] {
        assert!(
            required.contains(&field),
            "{field} missing from {required:?}"
        );
    }
    assert_eq!(schema["additionalProperties"], false);
    for field in [
        "width",
        "fixed_shelves",
        "adjustable_shelves",
        "front_edge_band",
    ] {
        let description = schema["properties"][field]["description"]
            .as_str()
            .unwrap_or_default();
        assert!(
            !description.is_empty(),
            "{field} needs a description for AI clients"
        );
    }
}

#[test]
fn the_base_schema_matches_what_serde_accepts() {
    use joinwright_core::template::Base;
    let base = serde_json::to_value(schemars::schema_for!(Base)).unwrap();
    assert_tagged_variants_are_closed(&base, "type", &["plinth", "legs"]);
    let carcass = serde_json::to_value(schemars::schema_for!(CarcassParams)).unwrap();
    assert!(!strings(&carcass["required"]).contains(&"base"));
    let description = carcass["properties"]["base"]["description"]
        .as_str()
        .unwrap_or_default();
    assert!(description.contains("plinth"), "{description}");
}

#[test]
fn the_front_schemas_match_what_serde_accepts() {
    use joinwright_core::template::{Doors, Fronts, Section};
    let section = serde_json::to_value(schemars::schema_for!(Section)).unwrap();
    assert_tagged_variants_are_closed(&section, "type", &["door", "drawer"]);
    let doors = serde_json::to_value(schemars::schema_for!(Doors)).unwrap();
    assert_tagged_variants_are_closed(&doors, "hinged", &["left", "right", "pair"]);
    let fronts = serde_json::to_value(schemars::schema_for!(Fronts)).unwrap();
    assert_eq!(fronts["additionalProperties"], false);
    assert_eq!(strings(&fronts["required"]), ["sections"]);
    let carcass = serde_json::to_value(schemars::schema_for!(CarcassParams)).unwrap();
    assert!(!strings(&carcass["required"]).contains(&"fronts"));
    let description = carcass["properties"]["fronts"]["description"]
        .as_str()
        .unwrap_or_default();
    assert!(description.contains("Doors"), "{description}");
}
