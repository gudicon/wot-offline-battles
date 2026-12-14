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
            let (c, row_type) = match row {
                Constraint::SplitPair(c) => (c, 2),
                Constraint::Pair(c) => (c, 1),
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
            let Limits::Bounded { lower, upper } = c.limits else {
                panic!("missing bounds")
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
