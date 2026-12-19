use serde::Deserialize;
use serde_json::{Value, json};
use wot_offline_server::{
    solver::{Limits, passes::PassSettings, prepare::Correction},
    transmission::{Control, Wheel, brake_row},
};
#[derive(Deserialize)]
struct Input {
    axis: [f32; 3],
    cache: f32,
    side: usize,
    brakes: [f32; 2],
}
#[derive(Deserialize)]
struct Case {
    input: Input,
    result: Option<Value>,
}
#[derive(Deserialize)]
struct Corpus {
    format: String,
    cases: Vec<Case>,
}
fn check(bytes: &[u8]) {
    let corpus: Corpus = serde_json::from_slice(bytes).unwrap();
    assert_eq!(corpus.format, "wot-wheel-brake-v1");
    for (index, case) in corpus.cases.into_iter().enumerate() {
        let c = case.input;
        let row = brake_row(
            0,
            Wheel {
                body: 1,
                control: c.side,
                contact: false,
                axis: c.axis,
                cached_impulse: 0.,
            },
            Control {
                ratio: 0.,
                torque_limit: 0.,
                brake: c.brakes[c.side],
                brake_flag: false,
            },
            c.cache,
            PassSettings::from_owner(0.01, 1, 3).unwrap(),
        )
        .unwrap();
        assert_eq!(
            row.is_some(),
            case.result.is_some(),
            "brake case {index} admission"
        );
        if let (Some(row), Some(expected)) = (row, case.result) {
            assert_eq!((row.body_a, row.body_b), (0, 1));
            assert!(matches!(row.correction, Correction::None));
            let Limits::Bounded { lower, upper } = row.limits else {
                panic!("bounded brake required")
            };
            assert_eq!(
                json!({"coefficients":row.coefficients.map(f32::to_bits),
                "bounds":[lower.to_bits(),upper.to_bits()],"kind":0,"cache":row.cached_impulse.to_bits(),
                "softness":row.softness.to_bits(),"flags":0,"error":0,"core":true,"wheel":true}),
                expected,
                "brake case {index}"
            );
        }
    }
}
#[test]
fn included_original_wheel_brakes() {
    check(include_bytes!("fixtures/wheel-brake-native.json"));
}
#[test]
#[ignore = "requires WOT_0922_WHEEL_BRAKE_CORPUS from audit_native_wheel_brake_0922.py"]
fn full_original_wheel_brakes() {
    check(&std::fs::read(std::env::var("WOT_0922_WHEEL_BRAKE_CORPUS").unwrap()).unwrap());
}

#[test]
fn bounded_brake_reduces_axle_speed_and_respects_its_torque_limit() {
    use wot_offline_server::{
        body::lifecycle::RigidBody,
        orientation::FrameState,
        simulation::{self, Constraint},
    };
    let identity = [[1., 0., 0.], [0., 1., 0.], [0., 0., 1.]];
    let mut bodies: Vec<_> = (0..2)
        .map(|i| {
            RigidBody::new(
                FrameState {
                    basis: identity,
                    center: [0.; 3],
                    local_inverse_inertia: if i == 0 { [[0.; 3]; 3] } else { identity },
                    normalization_count: 100,
                },
                if i == 0 { 0. } else { 1. },
                [0.; 3],
                [if i == 0 { 0. } else { 8. }, 0., 0.],
                true,
            )
            .unwrap()
        })
        .collect();
    let settings = PassSettings::from_owner(0.01, 2, 8).unwrap();
    let row = brake_row(
        0,
        Wheel {
            body: 1,
            control: 0,
            contact: false,
            axis: [1., 0., 0.],
            cached_impulse: 0.,
        },
        Control {
            ratio: 0.,
            torque_limit: 0.,
            brake: 3.,
            brake_flag: false,
        },
        0.,
        settings,
    )
    .unwrap()
    .unwrap();
    let report = simulation::advance(
        &mut bodies,
        &[0.01; 2],
        &[Constraint::MixedPair(row)],
        settings,
        None,
        1000,
    )
    .unwrap();
    assert!(bodies[1].angular_velocity[0] < 8.);
    assert!(bodies[1].angular_velocity[0] > 7.9);
    assert!(report.rows[0].impulse().abs() <= 3.);
    assert_eq!(bodies[0].angular_velocity, [0.; 3]);
    assert_eq!(bodies[1].linear_velocity, [0.; 3]);
}
