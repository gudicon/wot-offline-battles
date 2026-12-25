//! Fenced original arithmetic; not native gameplay acceptance.
use serde::Deserialize;
use wot_offline_server::{
    body::lifecycle::RigidBody, orientation::FrameState, vehicle_preparation,
};

#[derive(Deserialize)]
struct Input {
    core_center: [f32; 3],
    core_mass: f32,
    full_mass: f32,
    wheel_masses: [f32; 10],
    wheel_centers: [[f32; 3]; 10],
    timers: [f32; 2],
    dt: f32,
}
#[derive(Deserialize)]
struct Case {
    input: Input,
    com_bits: [u32; 3],
    timer_bits: [u32; 2],
}
#[derive(Deserialize)]
struct Corpus {
    format: String,
    cases: Vec<Case>,
}

fn body(center: [f32; 3]) -> RigidBody {
    let identity = [[1., 0., 0.], [0., 1., 0.], [0., 0., 1.]];
    RigidBody::new(
        FrameState {
            basis: identity,
            center,
            local_inverse_inertia: identity,
            normalization_count: 0,
        },
        1.,
        [0.; 3],
        [0.; 3],
        false,
    )
    .unwrap()
}

fn check(bytes: &[u8]) {
    let corpus: Corpus = serde_json::from_slice(bytes).unwrap();
    assert_eq!(corpus.format, "wot-vehicle-preparation-v1");
    assert!(!corpus.cases.is_empty());
    for (index, case) in corpus.cases.iter().enumerate() {
        let input = &case.input;
        let actual = vehicle_preparation::center_of_mass(
            &body(input.core_center),
            input.core_mass,
            &input.wheel_centers.map(body),
            input.wheel_masses,
            input.full_mass,
        )
        .unwrap();
        assert_eq!(actual.map(f32::to_bits), case.com_bits, "COM {index}");
        assert_eq!(
            vehicle_preparation::release_timers(input.timers, input.dt)
                .unwrap()
                .map(f32::to_bits),
            case.timer_bits,
            "timer {index}"
        );
    }
}

#[test]
fn captured_parent_arithmetic() {
    check(include_bytes!("fixtures/vehicle-preparation-golden.json"));
}

#[test]
#[ignore = "requires WOT_0922_VEHICLE_PREPARATION_CORPUS from the native audit"]
fn full_parent_arithmetic() {
    let path = std::env::var_os("WOT_0922_VEHICLE_PREPARATION_CORPUS").unwrap();
    check(&std::fs::read(path).unwrap());
}
