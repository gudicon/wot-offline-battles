use serde::Deserialize;
use serde_json::{Value, json};
use wot_offline_server::{
    simulation::Constraint,
    solver::{Limits, passes::PassSettings, prepare::Correction},
    wheel_joint::SlidingJoint,
};

#[derive(Deserialize)]
struct Input {
    mount: [f32; 3],
    wheel: [f32; 3],
    slide_axis: [f32; 3],
    transverse_axes: [[f32; 3]; 2],
    lower_travel: f32,
    upper_travel: f32,
    correction_factor: f32,
    transverse_deadzone: f32,
    limit_deadzone: f32,
    caches: [f32; 3],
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
    assert_eq!(corpus.format, "wot-wheel-joint-v1");
    for (index, case) in corpus.cases.into_iter().enumerate() {
        let c = case.input;
        let rows = SlidingJoint {
            body_a: 0,
            body_b: 1,
            mount: c.mount,
            wheel: c.wheel,
            slide_axis: c.slide_axis,
            transverse_axes: c.transverse_axes,
            lower_travel: c.lower_travel,
            upper_travel: c.upper_travel,
            correction_factor: c.correction_factor,
            transverse_deadzone: c.transverse_deadzone,
            limit_deadzone: c.limit_deadzone,
            caches: c.caches,
        }
        .rows(PassSettings::from_owner(0.01, 1, 3).unwrap())
        .unwrap();
        assert_eq!(rows.len(), case.rows.len(), "case {index} row count");
        for (row, expected) in rows.into_iter().zip(case.rows) {
            let c = match row {
                Constraint::Pair(c) => c,
                _ => panic!("unexpected wheel joint row"),
            };
            let Correction::Position {
                factor,
                deadzone,
                error,
            } = c.correction
            else {
                panic!("missing correction")
            };
            let (lower, upper, row_type) = match c.limits {
                Limits::Bounded { lower, upper } => (lower, upper, 1),
                Limits::Unbounded => (-f32::MAX, f32::MAX, 2),
            };
            assert_eq!(
                json!({
                    "axis": c.axis.map(f32::to_bits), "anchor_a": c.anchor_a.map(f32::to_bits),
                    "anchor_b": c.anchor_b.map(f32::to_bits), "limits": [lower.to_bits(), upper.to_bits()],
                    "kind": 1, "correction": [factor.to_bits(), deadzone.to_bits()],
                    "cache": c.cached_impulse.to_bits(), "softness": c.softness.to_bits(),
                    "row_type": row_type, "error": error.to_bits(),
                }),
                expected,
                "case {index}"
            );
        }
    }
}

#[test]
fn included_native_sliding_joint_descriptors() {
    check(include_bytes!("fixtures/wheel-joint-native.json"));
}

#[test]
#[ignore = "requires WOT_0922_WHEEL_JOINT_CORPUS from audit_native_wheel_joint_0922.py"]
fn full_native_sliding_joint_descriptors() {
    check(&std::fs::read(std::env::var("WOT_0922_WHEEL_JOINT_CORPUS").unwrap()).unwrap());
}

#[test]
fn transverse_joint_corrects_physical_motion_instead_of_only_the_pose() {
    use wot_offline_server::{body::lifecycle::RigidBody, orientation::FrameState, simulation};
    let identity = [[1., 0., 0.], [0., 1., 0.], [0., 0., 1.]];
    let mut bodies: Vec<_> = (0..2)
        .map(|i| {
            RigidBody::new(
                FrameState {
                    basis: identity,
                    center: [if i == 0 { 0. } else { 0.1 }, 0., 0.],
                    local_inverse_inertia: if i == 0 { [[0.; 3]; 3] } else { identity },
                    normalization_count: 100,
                },
                if i == 0 { 0. } else { 1. },
                [0.; 3],
                [0.; 3],
                true,
            )
            .unwrap()
        })
        .collect();
    let settings = PassSettings::from_owner(0.01, 1, 3).unwrap();
    let rows = SlidingJoint {
        body_a: 0,
        body_b: 1,
        mount: [0.; 3],
        wheel: bodies[1].frame.center,
        slide_axis: [0., 1., 0.],
        transverse_axes: [[1., 0., 0.], [0., 0., 1.]],
        lower_travel: -1.,
        upper_travel: 1.,
        correction_factor: 0.9,
        transverse_deadzone: 0.,
        limit_deadzone: 0.02,
        caches: [0.; 3],
    }
    .rows(settings)
    .unwrap();
    simulation::advance(&mut bodies, &[0.01; 2], &rows, settings, None, 100).unwrap();
    assert!(bodies[1].linear_velocity[0] < -8.);
    assert!(bodies[1].linear_velocity[0] > -10.);
    assert_eq!(bodies[1].linear_velocity[1..], [0., 0.]);
    assert_eq!(bodies[0].frame.center, [0.; 3]);
}
