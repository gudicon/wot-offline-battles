use serde::Deserialize;
use serde_json::{Value, json};
use wot_offline_server::{
    solver::{Limits, passes::PassSettings, prepare::Correction},
    transmission::{Control, Plan, Wheel},
};

fn frame_flags() -> wot_offline_server::drive_frame::Flags {
    // These row-only tests do not consume chassis pre-step flags.
    wot_offline_server::drive_frame::Flags {
        paired_mode: false,
        special_mode: false,
        turn_response: false,
        turning: false,
        moving: false,
        low_forward_speed: false,
    }
}

#[derive(Deserialize)]
struct InputControl {
    ratio: f32,
    torque_limit: f32,
}
#[derive(Deserialize)]
struct InputWheel {
    control: usize,
    contact: bool,
    axis: [f32; 3],
    cached_impulse: f32,
}
#[derive(Deserialize)]
struct Input {
    controls: Vec<InputControl>,
    wheels: Vec<InputWheel>,
    require_both_contacts: bool,
}
#[derive(Deserialize)]
struct Case {
    input: Input,
    rows: Vec<Value>,
}
#[derive(Deserialize)]
struct Corpus {
    format: String,
    cases: Vec<Case>,
}

fn check(bytes: &[u8]) {
    let corpus: Corpus = serde_json::from_slice(bytes).unwrap();
    assert_eq!(corpus.format, "wot-transmission-v1");
    for (index, case) in corpus.cases.into_iter().enumerate() {
        let c = case.input;
        let plan = Plan {
            motor_body: 0,
            frame: frame_flags(),
            require_both_contacts: c.require_both_contacts,
            controls: c
                .controls
                .iter()
                .map(|c| Control {
                    ratio: c.ratio,
                    torque_limit: c.torque_limit,
                    brake: 0.,
                    brake_flag: false,
                })
                .collect(),
        };
        let wheels: Vec<_> = c
            .wheels
            .iter()
            .enumerate()
            .map(|(i, w)| Wheel {
                body: i + 1,
                control: w.control,
                contact: w.contact,
                axis: w.axis,
                cached_impulse: w.cached_impulse,
            })
            .collect();
        let rows = plan
            .rows(&wheels, PassSettings::from_owner(0.01, 1, 3).unwrap())
            .unwrap();
        assert_eq!(rows.len(), case.rows.len(), "case {index} admission");
        for (link, expected) in rows.into_iter().zip(case.rows) {
            let row = link.constraint;
            assert_eq!(row.body_a, 0);
            assert_eq!(row.body_b, link.wheel + 1);
            assert!(matches!(row.limits, Limits::Unbounded));
            assert!(matches!(row.correction, Correction::None));
            // Original initialization retains these inactive bias fields;
            // correction kind zero means the Rust solver must not consume them.
            assert_eq!(
                json!({"wheel": link.wheel, "coefficients": row.coefficients.map(f32::to_bits),
                "bounds": link.descriptor_bounds.map(f32::to_bits), "correction_kind": 0,
                "correction": [0.8_f32.to_bits(), 0.02_f32.to_bits()], "cache": row.cached_impulse.to_bits(),
                "softness": row.softness.to_bits(), "flags": 2, "error": 0, "motor_body": true}),
                expected,
                "case {index} descriptor"
            );
        }
    }
}

#[test]
fn included_original_transmission_descriptors_and_admission() {
    check(include_bytes!("fixtures/transmission-native.json"));
}

#[test]
#[ignore = "requires WOT_0922_TRANSMISSION_CORPUS from audit_native_transmission_0922.py"]
fn full_original_transmission_descriptors_and_admission() {
    check(&std::fs::read(std::env::var("WOT_0922_TRANSMISSION_CORPUS").unwrap()).unwrap());
}

#[test]
fn motor_torque_reaches_both_wheels_without_a_chassis_force() {
    use wot_offline_server::{
        body::lifecycle::RigidBody,
        orientation::FrameState,
        simulation::{self, Constraint},
    };
    let identity = [[1., 0., 0.], [0., 1., 0.], [0., 0., 1.]];
    let body = RigidBody::new(
        FrameState {
            basis: identity,
            center: [0.; 3],
            local_inverse_inertia: identity,
            normalization_count: 100,
        },
        1.,
        [0.; 3],
        [0.; 3],
        true,
    )
    .unwrap();
    let mut bodies = vec![body; 3];
    bodies[0].buffers.torque[0] = 12.;
    let settings = PassSettings::from_owner(0.01, 2, 40).unwrap();
    let plan = Plan {
        motor_body: 0,
        frame: frame_flags(),
        controls: vec![Control {
            ratio: 2.,
            torque_limit: f32::MAX,
            brake: 0.,
            brake_flag: false,
        }],
        require_both_contacts: false,
    };
    let wheels = [1, 2].map(|body| Wheel {
        body,
        control: 0,
        contact: false,
        axis: [1., 0., 0.],
        cached_impulse: 0.,
    });
    let rows: Vec<_> = plan
        .rows(&wheels, settings)
        .unwrap()
        .into_iter()
        .map(|link| Constraint::MixedPair(link.constraint))
        .collect();
    simulation::advance(&mut bodies, &[0.01; 3], &rows, settings, None, 1000).unwrap();
    assert!(bodies[0].angular_velocity[0] > 0.);
    for wheel in &bodies[1..] {
        assert!(wheel.angular_velocity[0] > 0.);
        assert!((wheel.angular_velocity[0] - 2. * bodies[0].angular_velocity[0]).abs() < 0.0001);
    }
    for body in &bodies {
        assert_eq!(body.linear_velocity, [0.; 3]);
        assert_eq!(body.buffers.force, [0.; 3]);
    }
}
