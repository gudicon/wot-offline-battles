//! Original CPython 2.7 configuration arithmetic with native geometry preprojected.
use serde::Deserialize;
use serde_json::Value;
use std::collections::BTreeMap;
use wot_offline_server::vehicle_modes::{self, GeometryProjection, ModeDescriptor};

#[derive(Deserialize)]
struct Descriptor {
    vehicle_name: String,
    weight_kg: f64,
    has_siege_mode: bool,
    hull_aiming: Value,
}
#[derive(Deserialize)]
struct Geometry {
    hull_size: [f32; 3],
    hull_box_offset_z: f32,
    turret_top_position: [f32; 3],
    turret_top_width: f64,
}
#[derive(Deserialize)]
struct ModeInput {
    configuration: Value,
    descriptor: Descriptor,
    geometry: Geometry,
    gravity_factor: f64,
}
#[derive(Deserialize)]
struct ModeCase {
    input: ModeInput,
    result: Value,
}
#[derive(Deserialize)]
struct UpdateInput {
    base: Value,
    detailed: Value,
    configuration: Value,
    engine_name: String,
    chassis_name: String,
    material_map: Value,
}
#[derive(Deserialize)]
struct UpdateCase {
    input: UpdateInput,
    result: Value,
}
#[derive(Deserialize)]
struct FactorCase {
    input: Value,
    result: Value,
}
#[derive(Deserialize)]
struct ComposedInput {
    configuration: Value,
    descriptor: Descriptor,
    geometry: BTreeMap<String, Geometry>,
    gravity_factor: f64,
}
#[derive(Deserialize)]
struct ComposedCase {
    input: ComposedInput,
    result: Value,
}
#[derive(Deserialize)]
struct References {
    format: String,
    geometry_blocks_skipped: Vec<[usize; 2]>,
    modes: Vec<ModeCase>,
    updates: Vec<UpdateCase>,
    factors: Vec<FactorCase>,
    composed: Vec<ComposedCase>,
}

fn difference(actual: &Value, expected: &Value, path: &str) -> String {
    if actual == expected {
        return String::new();
    }
    if let (Some(a), Some(b)) = (actual.as_object(), expected.as_object()) {
        for key in a.keys().chain(b.keys()) {
            let next = difference(
                a.get(key).unwrap_or(&Value::Null),
                b.get(key).unwrap_or(&Value::Null),
                &format!("{path}.{key}"),
            );
            if !next.is_empty() {
                return next;
            }
        }
    }
    if let (Some(a), Some(b)) = (actual.as_array(), expected.as_array()) {
        for i in 0..a.len().max(b.len()) {
            let next = difference(
                a.get(i).unwrap_or(&Value::Null),
                b.get(i).unwrap_or(&Value::Null),
                &format!("{path}[{i}]"),
            );
            if !next.is_empty() {
                return next;
            }
        }
    }
    format!("{path}: actual={actual} expected={expected}")
}

fn check(references: References) {
    assert_eq!(references.format, "wot-vehicle-modes-reference-v1");
    assert_eq!(
        references.geometry_blocks_skipped,
        [[692, 864], [952, 1166]]
    );
    assert!(
        !references.modes.is_empty()
            && !references.updates.is_empty()
            && !references.factors.is_empty()
    );
    for (index, case) in references.modes.into_iter().enumerate() {
        let input = case.input;
        let descriptor = ModeDescriptor {
            vehicle_name: input.descriptor.vehicle_name,
            weight_kg: input.descriptor.weight_kg,
            has_siege_mode: input.descriptor.has_siege_mode,
            hull_aiming: input.descriptor.hull_aiming,
        };
        let geometry = GeometryProjection {
            hull_size: input.geometry.hull_size,
            hull_box_offset_z: input.geometry.hull_box_offset_z,
            turret_top_position: input.geometry.turret_top_position,
            turret_top_width: input.geometry.turret_top_width,
        };
        let before = input.configuration.clone();
        let actual = vehicle_modes::configure_mode(
            &input.configuration,
            &descriptor,
            &geometry,
            input.gravity_factor,
        )
        .unwrap();
        assert!(
            actual == case.result,
            "configure mode {index}: {}",
            difference(&actual, &case.result, "cfg")
        );
        assert_eq!(input.configuration, before);
    }
    for (index, case) in references.updates.into_iter().enumerate() {
        let input = case.input;
        let actual = vehicle_modes::update_config(
            &input.base,
            &input.detailed,
            &input.engine_name,
            &input.chassis_name,
            &input.configuration,
            &input.material_map,
        )
        .unwrap();
        assert_eq!(
            serde_json::json!({"detailed":actual.detailed,"configuration":actual.configuration}),
            case.result,
            "update {index}"
        );
    }
    for (index, case) in references.composed.into_iter().enumerate() {
        let input = case.input;
        let descriptor = ModeDescriptor {
            vehicle_name: input.descriptor.vehicle_name,
            weight_kg: input.descriptor.weight_kg,
            has_siege_mode: input.descriptor.has_siege_mode,
            hull_aiming: input.descriptor.hull_aiming,
        };
        let mut geometry: BTreeMap<_, _> = input
            .geometry
            .into_iter()
            .map(|(name, g)| {
                (
                    name,
                    GeometryProjection {
                        hull_size: g.hull_size,
                        hull_box_offset_z: g.hull_box_offset_z,
                        turret_top_position: g.turret_top_position,
                        turret_top_width: g.turret_top_width,
                    },
                )
            })
            .collect();
        let before = input.configuration.clone();
        let actual = vehicle_modes::configure_modes(
            &input.configuration,
            &descriptor,
            &geometry,
            input.gravity_factor,
        )
        .unwrap();
        assert!(
            actual == case.result,
            "composed modes {index}: {}",
            difference(&actual, &case.result, "cfg")
        );
        geometry.remove("normal");
        assert_eq!(
            vehicle_modes::configure_modes(
                &input.configuration,
                &descriptor,
                &geometry,
                input.gravity_factor
            ),
            Err(vehicle_modes::Error::MissingGeometry)
        );
        assert_eq!(input.configuration, before);
    }
    for (index, case) in references.factors.into_iter().enumerate() {
        assert_eq!(
            vehicle_modes::apply_factors(&case.input).unwrap(),
            case.result,
            "factors {index}"
        );
    }
}

#[test]
#[ignore = "requires WOT_0922_VEHICLE_MODES_CORPUS from CPython 2.7 audit_vehicle_modes_0922.py"]
fn pinned_vehicle_mode_arithmetic() {
    let path = std::env::var_os("WOT_0922_VEHICLE_MODES_CORPUS")
        .expect("set WOT_0922_VEHICLE_MODES_CORPUS");
    check(serde_json::from_reader(std::fs::File::open(path).unwrap()).unwrap());
}

#[test]
fn included_vehicle_mode_arithmetic() {
    check(serde_json::from_slice(include_bytes!("fixtures/vehicle-modes-golden.json")).unwrap());
}
