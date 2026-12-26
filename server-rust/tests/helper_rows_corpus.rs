//! Descriptor captures stop before native registration and callbacks.
use serde_json::Value;
use wot_offline_server::{
    body::lifecycle::RigidBody,
    helper_rows::{self, AnchorControl, RailGeometry},
    orientation::FrameState,
    solver::passes::PassSettings,
};

fn check(corpus: Value) {
    assert_eq!(corpus["format"], "wot-helper-rows-v1");
    for (index, case) in corpus["cases"].as_array().unwrap().iter().enumerate() {
        let input = &case["input"];
        let scalar = |key: &str| input[key].as_f64().unwrap() as f32;
        let flag = |key: &str| input[key].as_bool().unwrap();
        let core = RigidBody::new(
            FrameState {
                basis: serde_json::from_value(input["basis"].clone()).unwrap(),
                center: [0.; 3],
                local_inverse_inertia: [[1., 0., 0.], [0., 1., 0.], [0., 0., 1.]],
                normalization_count: 0,
            },
            1.,
            serde_json::from_value(input["velocity"].clone()).unwrap(),
            [0.; 3],
            false,
        )
        .unwrap();
        let com = serde_json::from_value(input["com"].clone()).unwrap();
        let settings = PassSettings::from_owner(0.02, 1, 2).unwrap();
        let anchor = helper_rows::anchor(
            0,
            &core,
            com,
            AnchorControl {
                motor_enabled: flag("motor_enabled"),
                motor_power_factor: scalar("power_factor"),
                core_mode: input["core_mode"].as_u64().unwrap() as u32,
                requested: input["requested"].as_u64().unwrap() as u32,
                idle_predicate: flag("idle_predicate"),
            },
            scalar("cache"),
            settings,
        )
        .unwrap();
        assert_eq!(
            anchor.is_some(),
            !case["anchor"].is_null(),
            "admission {index}"
        );
        let rail = helper_rows::rail(
            0,
            &core,
            com,
            flag("flag_610"),
            RailGeometry {
                clearance: scalar("clearance"),
                penetration: scalar("penetration"),
                com_friction_y_offset: scalar("offset"),
            },
            scalar("cache"),
            settings,
        )
        .unwrap();
        for (name, row) in [("rail", Some(rail)), ("anchor", anchor.map(|x| x.0))] {
            if let Some(row) = row {
                let words = |key: &str| -> Vec<u32> {
                    serde_json::from_value(case[name][key].clone()).unwrap()
                };
                assert_eq!(
                    row.axis.map(f32::to_bits).to_vec(),
                    words("axis_bits"),
                    "axis {name} {index}"
                );
                assert_eq!(
                    row.anchor.map(f32::to_bits).to_vec(),
                    words("anchor_bits"),
                    "anchor {name} {index}"
                );
                assert_eq!(
                    row.cached_impulse.to_bits(),
                    case[name]["cache_bits"].as_u64().unwrap() as u32
                );
                assert_eq!(case[name]["kind"], 0);
            }
        }
    }
}

#[test]
fn helper_rows_match_captured_native_descriptors() {
    check(serde_json::from_slice(include_bytes!("fixtures/helper-rows-golden.json")).unwrap());
}

#[test]
#[ignore = "requires WOT_0922_HELPER_ROWS_CORPUS from the fenced native audit"]
fn helper_rows_match_full_native_corpus() {
    let path =
        std::env::var_os("WOT_0922_HELPER_ROWS_CORPUS").expect("WOT_0922_HELPER_ROWS_CORPUS");
    check(serde_json::from_reader(std::fs::File::open(path).unwrap()).unwrap());
}
