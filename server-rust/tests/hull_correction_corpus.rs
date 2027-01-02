use serde_json::{Value, json};
use wot_offline_server::{
    hull_aiming::{Input, Motion, Settings, State},
    solver::Error,
};

fn number(value: &Value, key: &str) -> f32 {
    value[key].as_f64().unwrap() as f32
}

fn check(corpus: Value) {
    assert_eq!(corpus["format"], "wot-hull-aiming-v1");
    let built = wot_offline_server::selected_chassis::ModeConstruction::native_initial();
    let initial = &corpus["construction"];
    assert_eq!(
        built.joint_offsets.map(f32::to_bits),
        serde_json::from_value::<[u32; 5]>(initial["joint_offset_bits"].clone()).unwrap()
    );
    assert_eq!(initial["joint_offset_bits"], initial["wheel_offset_bits"]);
    assert_eq!(
        built.load_weights.map(f32::to_bits),
        serde_json::from_value::<[u32; 5]>(initial["load_weight_bits"].clone()).unwrap()
    );
    let a = built.additional;
    assert_eq!(
        [
            a.collision_extend,
            a.stiffness0,
            a.stiffness1,
            a.damping,
            a.max_pitch,
            a.max_roll,
            a.restitution
        ]
        .map(f32::to_bits),
        serde_json::from_value::<[u32; 7]>(initial["additional_bits"].clone()).unwrap()
    );
    for (index, case) in corpus["cases"].as_array().unwrap().iter().enumerate() {
        let c = &case["input"];
        let s = &c["settings"];
        let i = &c["input"];
        let before = &c["state"];
        let mode = json!({"chassis":{"hullAiming":{"pitch":{
            "correctionCenterZ":s["reference_axis"],"correctionSpeed":s["speed"],
            "pitchMin":s["minimum"],"pitchMax":s["maximum"],"correctionStiffness":s["stiffness"],
            "correctionDamping":s["damping"],"correctionScale":s["scale"]}}},
            "gimlet":{"wPushedRot":s["yaw_push"]}});
        let settings = Settings::read(&mode).unwrap();
        assert_eq!(settings.reference_axis, number(s, "reference_axis"));
        let input = Input {
            pitch_active: i["pitch_active"].as_bool().unwrap(),
            yaw_active: i["yaw_active"].as_bool().unwrap(),
            correction_enabled: i["correction_enabled"].as_bool().unwrap(),
            target: serde_json::from_value(i["target"].clone()).unwrap(),
        };
        let mut state = State {
            pitch_error: number(before, "pitch_error"),
            yaw_error: number(before, "yaw_error"),
            correction: number(before, "correction"),
            angular_acceleration: serde_json::from_value(before["angular_acceleration"].clone())
                .unwrap(),
        };
        let axis = state
            .advance(
                settings,
                input,
                Motion {
                    basis: serde_json::from_value(c["basis"].clone()).unwrap(),
                    angular_velocity: serde_json::from_value(c["angular_velocity"].clone())
                        .unwrap(),
                    dt: number(c, "dt"),
                    rotation_factor: number(c, "rotation_factor"),
                    category_factor: number(c, "category_factor"),
                },
            )
            .unwrap();
        for (actual, expected) in [state.pitch_error, state.yaw_error, state.correction, axis]
            .into_iter()
            .zip(
                case["state_bits"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .chain(std::iter::once(&case["axis_bits"])),
            )
        {
            let expected = f32::from_bits(expected.as_u64().unwrap() as u32);
            assert!(
                (actual - expected).abs() <= 2e-6 * expected.abs().max(1.),
                "case {index}: {actual} vs {expected}"
            );
        }
        state
            .accept_primary(
                serde_json::from_value(c["angular_velocity"].clone()).unwrap(),
                serde_json::from_value(c["after_velocity"].clone()).unwrap(),
                number(c, "dt"),
            )
            .unwrap();
        assert_eq!(
            state.angular_acceleration.map(f32::to_bits),
            serde_json::from_value::<[u32; 3]>(case["acceleration_bits"].clone()).unwrap(),
            "acceleration {index}"
        );
        for sample in case["math"].as_array().unwrap() {
            let value = f64::from(f32::from_bits(sample["input_bits"].as_u64().unwrap() as u32));
            let actual = if sample["op"] == 7 {
                value.asin()
            } else {
                value.tan()
            } as f32;
            let expected = sample["result_bits"].as_u64().unwrap() as u32;
            assert!(
                actual.to_bits().abs_diff(expected) <= 1,
                "math case {index}: {value}, {} vs {}",
                actual.to_bits(),
                expected
            );
        }
        state.additional_dispatch();
        assert_eq!(state.angular_acceleration.map(f32::to_bits), [0; 3]);
    }
}

#[test]
fn original_hull_aim_correction_axis_and_acceleration() {
    let bytes = std::env::var_os("WOT_0922_HULL_CORRECTION_CORPUS")
        .map(|p| std::fs::read(p).unwrap())
        .unwrap_or_else(|| include_bytes!("fixtures/hull-correction-golden.json").to_vec());
    check(serde_json::from_slice(&bytes).unwrap());
}

#[test]
fn missing_settings_and_failed_active_update_preserve_state() {
    assert!(matches!(
        Settings::read(&json!({})),
        Err(Error::MissingMaterial)
    ));
    let mut state = State::native_initial();
    let saved = state;
    let result = state.advance(
        Settings {
            reference_axis: 0.,
            speed: 1.,
            minimum: -1.,
            maximum: 1.,
            stiffness: 1.,
            damping: 1.,
            scale: 1.,
            yaw_push: 1.,
        },
        Input {
            pitch_active: true,
            yaw_active: true,
            correction_enabled: true,
            target: [[f32::NAN; 3]; 3],
        },
        Motion {
            basis: [[1., 0., 0.], [0., 1., 0.], [0., 0., 1.]],
            angular_velocity: [0.; 3],
            dt: 0.02,
            rotation_factor: 1.,
            category_factor: 1.,
        },
    );
    assert!(result.is_err());
    assert_eq!(state, saved);
}
