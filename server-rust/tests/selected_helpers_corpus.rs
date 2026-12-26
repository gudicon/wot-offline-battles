//! Selected helper registration/initial publication against original instructions.
use serde_json::Value;
use wot_offline_server::{
    body::lifecycle::RigidBody,
    material_settings::GroundRecord,
    orientation::FrameState,
    selected_helpers::{Control, Preparation, Settings, State},
    simulation::Constraint,
    solver::passes::PassSettings,
};

fn check(corpus: Value) {
    assert_eq!(corpus["format"], "wot-selected-helpers-v1");
    let selected = Settings::read(&corpus["mode"], &corpus["mode"]).unwrap();
    for (index, case) in corpus["cases"].as_array().unwrap().iter().enumerate() {
        let c = &case["control"];
        let scalar = |key: &str| c[key].as_f64().unwrap() as f32;
        let flag = |key: &str| c[key].as_bool().unwrap();
        let core = RigidBody::new(
            FrameState {
                basis: serde_json::from_value(case["basis"].clone()).unwrap(),
                center: [0.; 3],
                local_inverse_inertia: [[1., 0., 0.], [0., 1., 0.], [0., 0., 1.]],
                normalization_count: 0,
            },
            1.,
            serde_json::from_value(case["velocity"].clone()).unwrap(),
            [0.; 3],
            false,
        )
        .unwrap();
        let mut state = State::new([case["cache"].as_f64().unwrap() as f32; 3], 5.);
        let mut rows = vec![];
        state
            .prepare(
                &selected,
                Control {
                    requested: c["requested"].as_u64().unwrap() as u32,
                    core_mode: c["core_mode"].as_u64().unwrap() as u32,
                    motor_enabled: flag("motor_enabled"),
                    motor_power_factor: scalar("power_factor"),
                    any_brake: flag("any_brake"),
                    idle_predicate: flag("idle_predicate"),
                    flag_610: flag("flag_610"),
                    flag_730: flag("flag_730"),
                    yaw_active: flag("yaw_active"),
                    yaw: scalar("yaw"),
                    turn_time: scalar("turn_time"),
                },
                Preparation {
                    core: &core,
                    center_of_mass: serde_json::from_value(case["com"].clone()).unwrap(),
                    report_loads: serde_json::from_value(case["loads"].clone()).unwrap(),
                    track_factors: serde_json::from_value(case["factors"].clone()).unwrap(),
                    track_friction: serde_json::from_value(case["friction"].clone()).unwrap(),
                    contact_bits: serde_json::from_value(case["contacts"].clone()).unwrap(),
                    ground: GroundRecord {
                        fields: serde_json::from_value(case["ground"].clone()).unwrap(),
                    },
                    category_factor: case["category_factor"].as_f64().unwrap() as f32,
                    rail_blend: [0.5, 0.],
                },
                PassSettings::from_owner(case["dt"].as_f64().unwrap() as f32, 2, 8).unwrap(),
                &mut rows,
            )
            .unwrap();
        let expected: Vec<[u32; 2]> = serde_json::from_value(case["limits"].clone()).unwrap();
        assert_eq!(rows.len(), expected.len(), "admission {index}");
        for (row, expected) in rows.iter().zip(expected) {
            let limits = match row {
                Constraint::Surface(row) => [row.lower, row.upper],
                Constraint::MixedSurface(row) => [row.lower, row.upper],
                _ => panic!("unexpected helper row"),
            };
            assert_eq!(limits.map(f32::to_bits), expected, "initial limits {index}");
        }
        let callbacks = state
            .callbacks([1.; 10], [true; 2], GroundRecord { fields: [1.; 10] })
            .unwrap();
        assert_eq!(
            callbacks.anchors[0].constraint.is_some(),
            !case["anchor"].is_null()
        );
        assert_eq!(
            callbacks.gimlet.as_ref().unwrap().constraint.is_some(),
            !case["gimlet"].is_null()
        );
        assert_eq!(callbacks.rail.as_ref().unwrap().constraint, rows.len() - 1);
    }
}

#[test]
fn selected_helpers_match_included_initial_native_callbacks() {
    check(serde_json::from_slice(include_bytes!("fixtures/selected-helpers-golden.json")).unwrap());
}

#[test]
#[ignore = "requires WOT_0922_SELECTED_HELPERS_CORPUS from audit_native_selected_helpers_0922.py"]
fn selected_helpers_match_full_native_corpus() {
    let path = std::env::var_os("WOT_0922_SELECTED_HELPERS_CORPUS")
        .expect("WOT_0922_SELECTED_HELPERS_CORPUS");
    check(serde_json::from_reader(std::fs::File::open(path).unwrap()).unwrap());
}
