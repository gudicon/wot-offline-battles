//! Original Gimlet descriptors captured before registration and callbacks.
use serde_json::Value;
use wot_offline_server::{
    body::lifecycle::RigidBody,
    helper_rows::{self, GimletControl, GimletSettings, RotationMaterial, YawSettings},
    orientation::FrameState,
    solver::{passes::PassSettings, prepare::Correction},
};

fn check(corpus: Value) {
    assert_eq!(corpus["format"], "wot-gimlet-row-v1");
    for (index, case) in corpus["cases"].as_array().unwrap().iter().enumerate() {
        let input = &case["input"];
        let scalar = |key: &str| input[key].as_f64().unwrap() as f32;
        let flag = |key: &str| input[key].as_bool().unwrap();
        let core = RigidBody::new(
            FrameState {
                basis: [
                    [1., 0., 0.],
                    serde_json::from_value(input["up"].clone()).unwrap(),
                    [0., 0., 1.],
                ],
                center: [0.; 3],
                local_inverse_inertia: [[1., 0., 0.], [0., 1., 0.], [0., 0., 1.]],
                normalization_count: 0,
            },
            1.,
            [0.; 3],
            [0.; 3],
            false,
        )
        .unwrap();
        let row = helper_rows::gimlet(
            0,
            &core,
            GimletControl {
                motor_enabled: flag("motor_enabled"),
                any_brake: flag("any_brake"),
                idle_predicate: flag("idle_predicate"),
                core_mode: input["core_mode"].as_u64().unwrap() as u32,
                requested: input["requested"].as_u64().unwrap() as u32,
                chassis_flag_111: flag("chassis_flag_111"),
                chassis_yaw: scalar("chassis_yaw"),
                vehicle_flag_730: flag("vehicle_flag_730"),
            },
            GimletSettings {
                push_when_moving: scalar("push_when_moving"),
                push_on_spot: scalar("push_on_spot"),
                yaw: YawSettings {
                    stiffness: scalar("stiffness"),
                    damping: scalar("damping"),
                    restitution: scalar("restitution"),
                    engagement_threshold: scalar("engagement_threshold"),
                    direct_threshold: scalar("direct_threshold"),
                },
                full_mass: scalar("full_mass"),
                material: Some(RotationMaterial {
                    rotation_factor: scalar("rotation_factor"),
                    category_factor: scalar("category_factor"),
                }),
            },
            scalar("cache"),
            PassSettings::from_owner(scalar("dt"), 1, 2).unwrap(),
        )
        .unwrap();
        assert_eq!(row.is_some(), !case["row"].is_null(), "admission {index}");
        if let Some(row) = row {
            let expected: Vec<u32> =
                serde_json::from_value(case["row"]["coefficient_bits"].clone()).unwrap();
            assert_eq!(
                row.coefficients.map(f32::to_bits).to_vec(),
                expected,
                "coefficients {index}"
            );
            let Correction::Position {
                factor,
                deadzone,
                error,
            } = row.correction
            else {
                panic!("position correction")
            };
            assert_eq!(deadzone, 0.);
            for (key, actual) in [
                ("factor_bits", factor),
                ("softness_bits", row.softness),
                ("error_bits", error),
                ("cache_bits", row.cached_impulse),
            ] {
                assert_eq!(
                    u64::from(actual.to_bits()),
                    case["row"][key].as_u64().unwrap(),
                    "{key} {index}"
                );
            }
        }
    }
}

#[test]
fn gimlet_rows_match_included_native_descriptors() {
    check(serde_json::from_slice(include_bytes!("fixtures/gimlet-row-golden.json")).unwrap());
}

#[test]
#[ignore = "requires WOT_0922_GIMLET_ROW_CORPUS from audit_native_gimlet_row_0922.py"]
fn gimlet_rows_match_full_native_corpus() {
    let path = std::env::var_os("WOT_0922_GIMLET_ROW_CORPUS").expect("WOT_0922_GIMLET_ROW_CORPUS");
    check(serde_json::from_reader(std::fs::File::open(path).unwrap()).unwrap());
}
