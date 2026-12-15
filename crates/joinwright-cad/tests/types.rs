//! The JSON shapes agents write and read.

use joinwright_cad::{Measurement, Placement, PropertyValue, Rotation, ShapeSpec, Vector};
use serde_json::json;

#[test]
fn shapes_are_tagged_by_kind_and_strict() {
    let spec: ShapeSpec =
        serde_json::from_value(json!({ "kind": "cylinder", "radius": 10, "height": 40 })).unwrap();
    assert_eq!(
        spec,
        ShapeSpec::Cylinder {
            radius: 10.0,
            height: 40.0
        }
    );
    for bad in [
        json!({ "kind": "cylinder", "radius": 10 }),
        json!({ "kind": "cylinder", "radius": 10, "height": 40, "colour": "red" }),
        json!({ "kind": "pyramid", "height": 40 }),
    ] {
        assert!(
            serde_json::from_value::<ShapeSpec>(bad.clone()).is_err(),
            "{bad}"
        );
    }
}

#[test]
fn a_placement_without_a_rotation_is_not_turned() {
    let placement: Placement =
        serde_json::from_value(json!({ "position": { "x": 1, "y": 2, "z": 3 } })).unwrap();
    assert_eq!(placement.position, Vector::new(1.0, 2.0, 3.0));
    assert_eq!(placement.rotation, Rotation::default());
    assert_eq!(placement.rotation.axis, Vector::new(0.0, 0.0, 1.0));
}

#[test]
fn property_values_carry_their_type() {
    assert_eq!(
        serde_json::to_value(PropertyValue::Length(12.5)).unwrap(),
        json!({ "type": "length", "value": 12.5 })
    );
    let color: PropertyValue =
        serde_json::from_value(json!({ "type": "color", "value": [1, 0.5, 0] })).unwrap();
    assert_eq!(color, PropertyValue::Color([1.0, 0.5, 0.0]));
}

#[test]
fn measurements_say_what_they_are() {
    let distance = Measurement::Distance {
        distance: 30.0,
        from: Vector::default(),
        to: Vector::new(30.0, 0.0, 0.0),
    };
    assert_eq!(serde_json::to_value(&distance).unwrap()["kind"], "distance");
}

#[test]
fn every_argument_type_has_a_described_schema() {
    let schema = serde_json::to_value(schemars::schema_for!(ShapeSpec)).unwrap();
    let text = schema.to_string();
    assert!(text.contains("Millimeters"), "{text}");
    let schema = serde_json::to_value(schemars::schema_for!(Placement)).unwrap();
    assert_eq!(schema["required"], json!(["position"]), "{schema}");
}
