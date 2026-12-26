//! Additional pose prefix and all saved lanes, under the reviewed math profile.
use serde_json::Value;
use wot_offline_server::{additional_pose, body::lifecycle::RigidBody, orientation::FrameState};

fn words(body: &RigidBody) -> Vec<u32> {
    let b = &body.buffers;
    let mut values: Vec<_> = body
        .frame
        .basis
        .into_iter()
        .flatten()
        .chain(body.frame.center)
        .chain(
            body.frame
                .world_inverse_inertia()
                .unwrap()
                .into_iter()
                .flatten(),
        )
        .chain(body.linear_velocity)
        .chain(body.angular_velocity)
        .chain(b.force)
        .chain(b.torque)
        .chain(b.main.linear)
        .chain(b.main.angular)
        .chain(b.split.linear)
        .chain(b.split.angular)
        .chain([body.last_dt().unwrap_or(0.)])
        .map(f32::to_bits)
        .collect();
    if let Some(history) = body.history() {
        for entry in history.entries() {
            values.extend(
                entry
                    .basis
                    .into_iter()
                    .flatten()
                    .chain(entry.center)
                    .chain(entry.linear_velocity)
                    .chain(entry.angular_velocity)
                    .map(f32::to_bits),
            );
        }
    }
    values
}

fn check(corpus: Value, exact: bool) {
    assert_eq!(corpus["format"], "wot-additional-pose-v1");
    assert_eq!(corpus["profile"][0], "fpcw 639");
    for (index, case) in corpus["cases"].as_array().unwrap().iter().enumerate() {
        let input = &case["input"];
        let initial = &input["initial"];
        let mut helper = RigidBody::new(
            FrameState {
                basis: serde_json::from_value(initial["basis"].clone()).unwrap(),
                center: serde_json::from_value(initial["center"].clone()).unwrap(),
                local_inverse_inertia: serde_json::from_value(
                    initial["local_inverse_inertia"].clone(),
                )
                .unwrap(),
                normalization_count: initial["normalization_count"].as_u64().unwrap() as u32,
            },
            initial["inverse_mass"].as_f64().unwrap() as f32,
            serde_json::from_value(initial["linear_velocity"].clone()).unwrap(),
            serde_json::from_value(initial["angular_velocity"].clone()).unwrap(),
            initial["record_history"].as_bool().unwrap(),
        )
        .unwrap();
        let mut copy_core = helper.clone();
        let buffers: [f32; 18] = serde_json::from_value(input["copy_buffers"].clone()).unwrap();
        copy_core.buffers.force = buffers[0..3].try_into().unwrap();
        copy_core.buffers.torque = buffers[3..6].try_into().unwrap();
        copy_core.buffers.main.linear = buffers[6..9].try_into().unwrap();
        copy_core.buffers.main.angular = buffers[9..12].try_into().unwrap();
        copy_core.buffers.split.linear = buffers[12..15].try_into().unwrap();
        copy_core.buffers.split.angular = buffers[15..18].try_into().unwrap();
        let copy = RigidBody::additional_from_core(&copy_core, [0.; 3]).unwrap();
        let mut core = helper.clone();
        core.frame.basis = serde_json::from_value(input["core_basis"].clone()).unwrap();
        core.frame.center = serde_json::from_value(input["core_center"].clone()).unwrap();
        additional_pose::prepare(&core, &mut helper, [0.; 3]).unwrap();
        for (body, result) in [
            (&helper, &case["result_bits"]),
            (&copy, &case["copy"]["result_bits"]),
        ] {
            let expected: Vec<u32> = serde_json::from_value(result.clone()).unwrap();
            let actual = words(body);
            assert_eq!(actual.len(), expected.len());
            for (word, (a, b)) in actual.into_iter().zip(expected).enumerate() {
                if exact {
                    assert_eq!(a, b, "case {index} word {word}");
                } else {
                    let a = f32::from_bits(a);
                    let b = f32::from_bits(b);
                    assert!(
                        (a - b).abs() <= 1e-5 * (1. + a.abs().max(b.abs())),
                        "case {index} word {word}: {a} {b}"
                    );
                }
            }
        }
        assert_eq!(
            helper.frame.normalization_count as u64,
            case["normalization_count"].as_u64().unwrap()
        );
        assert_eq!(
            helper.history().map_or(0, |h| h.next_slot()) as u64,
            case["next_slot"].as_u64().unwrap()
        );
    }
}

#[test]
fn additional_pose_matches_included_geometry_and_history() {
    check(
        serde_json::from_slice(include_bytes!("fixtures/additional-pose-golden.json")).unwrap(),
        false,
    );
}

#[test]
#[ignore = "requires WOT_0922_ADDITIONAL_POSE_CORPUS generated on this D3DX/CPU capture host"]
fn additional_pose_matches_full_native_profile_bits() {
    let path = std::env::var_os("WOT_0922_ADDITIONAL_POSE_CORPUS")
        .expect("WOT_0922_ADDITIONAL_POSE_CORPUS");
    check(
        serde_json::from_reader(std::fs::File::open(path).unwrap()).unwrap(),
        true,
    );
}
