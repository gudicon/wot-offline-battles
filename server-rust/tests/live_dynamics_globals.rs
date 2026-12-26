//! Explicit synthetic import contracts, not captured stock runtime settings.
use serde_json::{Value, json};
use wot_offline_server::physics_runtime::RuntimeParameters;

fn initial() -> RuntimeParameters {
    let fixture: Value =
        serde_json::from_slice(include_bytes!("fixtures/physics-runtime-golden.json")).unwrap();
    RuntimeParameters::read_initial(serde_json::to_vec(&fixture["initial"]).unwrap().as_slice())
        .unwrap()
}
fn capture() -> Value {
    serde_json::from_slice(include_bytes!("fixtures/live-dynamics-synthetic.json")).unwrap()
}

#[test]
fn complete_capture_populates_all_selected_globals_and_materials() {
    let mut runtime = initial();
    let globals = runtime
        .apply_live_dynamics(serde_json::to_vec(&capture()).unwrap().as_slice())
        .unwrap();
    assert_eq!(
        runtime.wheel_resistance_globals().unwrap(),
        [0.01, 0., 1., 0.25]
    );
    assert_eq!(runtime.rail_blend_range(), [0.5, 0.]);
    assert_eq!(runtime.group_count(), 2);
    assert_eq!(runtime.mapped_material(105), 1);
    assert_eq!(runtime.mapped_material(255), -1);
    assert_eq!(globals.chassis.impulse_cap_scale, 2.5);
    assert_eq!(globals.chassis.brake_factors.braked, 0.2);
    assert_eq!(globals.chassis.brake_factors.released, 1.);
    let roller = globals.chassis.roller_friction;
    assert_eq!(
        [
            roller.gain_min,
            roller.gain_max,
            roller.angle_min_degrees,
            roller.angle_max_degrees
        ],
        [0.05, 0.25, 20., 45.]
    );
    assert_eq!(globals.joint_limit_deadzone, 0.02);
    assert!(globals.force_wheel_lock);
    assert_eq!(globals.squared_alignment_threshold, 1e-8);
}

#[test]
fn corrupt_or_partial_capture_preserves_every_runtime_owner() {
    let mut cases = vec![];
    for key in [
        "format",
        "client_build",
        "state_scope",
        "consistency",
        "stage_source",
        "stage_label",
        "captured_at",
        "image_base",
    ] {
        let mut bad = capture();
        bad[key] = json!("");
        cases.push(bad);
    }
    let mut bad = capture();
    bad["values"].as_array_mut().unwrap().pop();
    cases.push(bad);
    let mut bad = capture();
    bad["values"][9] = bad["values"][8].clone();
    cases.push(bad);
    let mut bad = capture();
    bad["values"][10]["bits"] = json!(0x7f800000u32);
    cases.push(bad);
    let mut bad = capture();
    bad["values"][11]["value"] = json!(3.);
    cases.push(bad);
    let mut bad = capture();
    bad["values"][4]["address"] = json!("0x1a5b9f4");
    cases.push(bad);
    let mut bad = capture();
    bad["values"][15]["bits"] = json!(256);
    cases.push(bad);
    let mut bad = capture();
    bad["values"][15]["value"] = json!(false);
    cases.push(bad);
    let mut bad = capture();
    bad["ground_materials"]["entries"]
        .as_array_mut()
        .unwrap()
        .pop();
    cases.push(bad);
    let mut bad = capture();
    bad["ground_materials"]["entries"][105] = json!(2);
    cases.push(bad);
    let mut bad = capture();
    bad["ground_materials"]["entries"][105] = json!(-2);
    cases.push(bad);
    let mut bad = capture();
    bad["ground_materials"]["group_count"]["address"] = json!("0x1a5b96c");
    cases.push(bad);
    let mut runtime = initial();
    let saved = runtime.clone();
    for (index, bad) in cases.into_iter().enumerate() {
        assert!(
            runtime
                .apply_live_dynamics(serde_json::to_vec(&bad).unwrap().as_slice())
                .is_err(),
            "case {index}"
        );
        assert_eq!(runtime, saved, "partial publication {index}");
    }
}

#[test]
fn capture_addresses_follow_the_actual_relocated_image_base() {
    let mut resource = capture();
    resource["image_base"] = json!("0x500000");
    let relocate = |value: &mut Value| {
        let address =
            u32::from_str_radix(value.as_str().unwrap().strip_prefix("0x").unwrap(), 16).unwrap();
        *value = json!(format!("0x{:x}", address + 0x100000));
    };
    for entry in resource["values"].as_array_mut().unwrap() {
        relocate(&mut entry["address"]);
    }
    relocate(&mut resource["ground_materials"]["address"]);
    relocate(&mut resource["ground_materials"]["group_count"]["address"]);
    let mut runtime = initial();
    let globals = runtime
        .apply_live_dynamics(serde_json::to_vec(&resource).unwrap().as_slice())
        .unwrap();
    assert_eq!(globals.chassis.impulse_cap_scale, 2.5);
    assert_eq!(runtime.group_count(), 2);
}
