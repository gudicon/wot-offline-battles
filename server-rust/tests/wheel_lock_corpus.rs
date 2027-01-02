use serde::Deserialize;
use serde_json::{Value, json};
use wot_offline_server::{
    drive_frame::Flags,
    solver::{passes::PassSettings, prepare::Correction},
    transmission::{Control, Wheel, lock_row},
};

#[derive(Deserialize)]
struct Input {
    axis: [f32; 3],
    cache: f32,
    side: usize,
    brakes: [f32; 2],
    turning: bool,
    low_forward_speed: bool,
    force_lock: bool,
    contact: bool,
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

fn flags(turning: bool, low_forward_speed: bool) -> Flags {
    Flags {
        paired_mode: false,
        special_mode: false,
        turn_response: false,
        turning,
        moving: false,
        low_forward_speed,
    }
}
fn check(bytes: &[u8]) {
    let corpus: Corpus = serde_json::from_slice(bytes).unwrap();
    assert_eq!(corpus.format, "wot-wheel-lock-v1");
    for (index, case) in corpus.cases.into_iter().enumerate() {
        let c = case.input;
        let row = lock_row(
            Wheel {
                body: 1,
                control: c.side,
                contact: c.contact,
                axis: c.axis,
                cached_impulse: 0.,
            },
            Control {
                ratio: 0.,
                torque_limit: 0.,
                brake: c.brakes[c.side],
                brake_flag: false,
            },
            flags(c.turning, c.low_forward_speed),
            c.force_lock,
            c.cache,
            PassSettings::from_owner(0.01, 1, 3).unwrap(),
        )
        .unwrap();
        assert_eq!(
            row.is_some(),
            case.result.is_some(),
            "lock admission {index}"
        );
        if let (Some(row), Some(expected)) = (row, case.result) {
            assert_eq!(row.body, 1);
            assert!(matches!(row.correction, Correction::None));
            let coefficients: Vec<_> = row
                .coefficients
                .into_iter()
                .chain(row.coefficients)
                .map(f32::to_bits)
                .collect();
            assert_eq!(
                json!({ "coefficients": coefficients,
                "bounds": [row.lower.to_bits(), row.upper.to_bits()], "kind": 0,
                "cache": row.cached_impulse.to_bits(), "softness": row.softness.to_bits(),
                "flags": 0, "error": 0, "wheel": true, "other": 0 }),
                expected,
                "lock descriptor {index}"
            );
        }
    }
}
#[test]
fn included_original_wheel_locks() {
    check(include_bytes!("fixtures/wheel-lock-native.json"));
}
#[test]
#[ignore = "requires WOT_0922_WHEEL_LOCK_CORPUS from audit_native_wheel_lock_0922.py"]
fn full_original_wheel_locks() {
    check(&std::fs::read(std::env::var("WOT_0922_WHEEL_LOCK_CORPUS").unwrap()).unwrap());
}

#[test]
fn contact_load_limits_lock_without_applying_torque_twice() {
    use wot_offline_server::{
        body::lifecycle::RigidBody,
        orientation::FrameState,
        simulation::{self, Constraint},
        wheel_resistance::{self, Effect},
    };
    let identity = [[1., 0., 0.], [0., 1., 0.], [0., 0., 1.]];
    for contact in [false, true] {
        let mut bodies = vec![
            RigidBody::new(
                FrameState {
                    basis: identity,
                    center: [0.; 3],
                    local_inverse_inertia: identity,
                    normalization_count: 100,
                },
                1.,
                [0.; 3],
                [2., 0., 0.],
                true,
            )
            .unwrap(),
        ];
        let settings = PassSettings::from_owner(0.1, 2, 8).unwrap();
        let row = lock_row(
            Wheel {
                body: 0,
                control: 0,
                contact,
                axis: [1., 0., 0.],
                cached_impulse: 0.,
            },
            Control {
                ratio: 1.,
                torque_limit: 1.,
                brake: 0.,
                brake_flag: false,
            },
            flags(false, false),
            true,
            0.7,
            settings,
        )
        .unwrap()
        .unwrap();
        let mut row = Constraint::MixedSurface(row);
        let effect = wheel_resistance::Settings {
            rolling_friction: 1.,
            mode_factor: 1.,
            slope_threshold: 0.,
            slope_start: 0.,
            slope_end: 1.,
            slope_factor: 1.,
        }
        .evaluate(wheel_resistance::Input {
            contact,
            core_up_y: 1.,
            ratio: 1.,
            brake: 0.,
            axis: [1., 0., 0.],
            contact_normal: [0., 1., 0.],
            angular_velocity: [2., 0., 0.],
            normal_cache: 10.,
            ground_factor: 0.1,
            has_lock_row: true,
        })
        .unwrap();
        assert_eq!(
            effect,
            if contact {
                Effect::Bounds([-1., 1.])
            } else {
                Effect::Inactive
            }
        );
        effect.apply(&mut bodies[0], Some(&mut row)).unwrap();
        assert_eq!(bodies[0].buffers.torque, [0.; 3]);
        let Constraint::MixedSurface(ref descriptor) = row else {
            unreachable!()
        };
        assert_eq!(descriptor.cached_impulse, 0.7);
        let report =
            simulation::advance(&mut bodies, &[0.1], &[row], settings, None, 1000).unwrap();
        let expected = if contact { 1.9 } else { 2. };
        assert!((bodies[0].angular_velocity[0] - expected).abs() < 1e-6);
        assert!(report.rows[0].impulse().abs() <= if contact { 1. } else { 0. });
        assert_eq!(bodies[0].linear_velocity, [0.; 3]);
    }
}
