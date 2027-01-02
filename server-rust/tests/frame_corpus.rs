//! Original frame arithmetic composed with the explicit system-D3DX profile.
use serde::Deserialize;
use std::fs::File;
use wot_offline_server::orientation::{FrameState, Mat3};

#[derive(Deserialize)]
struct Input {
    basis: Mat3,
    center: [f32; 3],
    local_inverse_inertia: Mat3,
    normalization_count: u32,
    angular_velocity: [f32; 3],
    linear_velocity: [f32; 3],
    dt: f32,
    torque: [f32; 3],
}
#[derive(Deserialize)]
struct Case {
    input: Input,
    result_bits: [u32; 24],
    normalization_count: u32,
}
#[derive(Deserialize)]
struct References {
    format: String,
    profile: Vec<String>,
    cases: Vec<Case>,
}

#[test]
#[ignore = "requires WOT_0922_FRAME_CORPUS generated with the reviewed x86 system-D3DX helper"]
fn accepted_frame_profile_bits() {
    let path = std::env::var_os("WOT_0922_FRAME_CORPUS").expect("set WOT_0922_FRAME_CORPUS");
    let refs: References = serde_json::from_reader(File::open(path).unwrap()).unwrap();
    assert_eq!(refs.format, "wot-frame-profile-reference-v1");
    assert_eq!(refs.profile[0], "fpcw 639");
    assert_eq!(refs.profile[1], "mxcsr_control 8064");
    assert!(!refs.cases.is_empty());
    for (i, case) in refs.cases.iter().enumerate() {
        let input = &case.input;
        let frame = FrameState {
            basis: input.basis,
            center: input.center,
            local_inverse_inertia: input.local_inverse_inertia,
            normalization_count: input.normalization_count,
        };
        let center =
            std::array::from_fn(|j| (input.dt * input.linear_velocity[j]) + input.center[j]);
        let next = frame
            .advance(input.angular_velocity, center, input.dt)
            .unwrap();
        let world = next.world_inverse_inertia().unwrap();
        let body = next
            .body_input(1., [0.; 3], [0.; 3], [0.; 3], input.torque)
            .unwrap();
        let actual: Vec<_> = next
            .basis
            .into_iter()
            .flatten()
            .chain(next.center)
            .chain(world.into_iter().flatten())
            .chain(body.torque_response)
            .map(f32::to_bits)
            .collect();
        assert_eq!(actual.as_slice(), case.result_bits, "frame {i}");
        assert_eq!(
            next.normalization_count, case.normalization_count,
            "frame counter {i}"
        );
    }
    eprintln!(
        "Validated {} accepted frame updates against original instructions and explicit D3DX oracle",
        refs.cases.len()
    );
}
