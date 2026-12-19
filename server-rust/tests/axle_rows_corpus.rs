use serde::Deserialize;
use serde_json::{Value, json};
use wot_offline_server::{
    orientation::FrameState,
    simulation::Constraint,
    solver::{Limits, passes::PassSettings, prepare::Correction},
    wheel_joint::axle_rows,
};

#[derive(Deserialize)]
struct Input {
    core_basis: [[f32; 3]; 3],
    wheel_axis: [f32; 3],
    caches: [f32; 2],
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

fn frame(basis: [[f32; 3]; 3]) -> FrameState {
    FrameState {
        basis,
        center: [0.; 3],
        local_inverse_inertia: [[0.; 3]; 3],
        normalization_count: 100,
    }
}
fn check(bytes: &[u8]) {
    let corpus: Corpus = serde_json::from_slice(bytes).unwrap();
    assert_eq!(corpus.format, "wot-axle-rows-v1");
    for (index, case) in corpus.cases.into_iter().enumerate() {
        let c = case.input;
        let mut wheel = frame([[0.; 3]; 3]);
        wheel.basis[0] = c.wheel_axis;
        let rows = axle_rows(
            0,
            1,
            &frame(c.core_basis),
            &wheel,
            c.caches,
            PassSettings::from_owner(0.01, 1, 3).unwrap(),
        )
        .unwrap();
        assert_eq!(case.rows.len(), 2);
        for (row, expected) in rows.into_iter().zip(case.rows) {
            let Constraint::MixedPair(row) = row else {
                panic!("ordinary angular row required")
            };
            assert!(matches!(row.limits, Limits::Unbounded));
            let Correction::Position {
                factor,
                deadzone,
                error,
            } = row.correction
            else {
                panic!("correction required")
            };
            assert_eq!(
                json!({"coefficients": row.coefficients.map(f32::to_bits),
                "limits": [(-f32::MAX).to_bits(), f32::MAX.to_bits()], "kind": 1,
                "correction": [factor.to_bits(), deadzone.to_bits()], "cache": row.cached_impulse.to_bits(),
                "softness": row.softness.to_bits(), "flags": 2, "error": error.to_bits()}),
                expected,
                "axle case {index}"
            );
        }
    }
}

#[test]
fn included_original_axle_descriptors() {
    check(include_bytes!("fixtures/axle-rows-native.json"));
}

#[test]
#[ignore = "requires WOT_0922_AXLE_ROWS_CORPUS from audit_native_axle_rows_0922.py"]
fn full_original_axle_descriptors() {
    check(&std::fs::read(std::env::var("WOT_0922_AXLE_ROWS_CORPUS").unwrap()).unwrap());
}
