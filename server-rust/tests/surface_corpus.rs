//! Prepared one-body arithmetic only; no contact or gameplay acceptance.
use serde::Deserialize;
use wot_offline_server::solver::{BodyAccumulator, surface::SurfaceRow};

#[derive(Deserialize)]
struct Case {
    velocity: [f32; 6],
    velocity_coefficients: [f32; 6],
    impulse_response: [f32; 6],
    feedback: f32,
    rhs: f32,
    impulse: f32,
    lower: f32,
    upper: f32,
    result_bits: Vec<[u32; 7]>,
}

#[derive(Deserialize)]
struct References {
    format: String,
    cases: Vec<Case>,
}

fn check(references: References) {
    assert_eq!(references.format, "wot-surface-reference-v1");
    assert!(!references.cases.is_empty());
    for (index, case) in references.cases.into_iter().enumerate() {
        let mut bodies = [BodyAccumulator {
            linear: case.velocity[..3].try_into().unwrap(),
            angular: case.velocity[3..].try_into().unwrap(),
        }];
        let mut row = SurfaceRow {
            body: 0,
            velocity_coefficients: case.velocity_coefficients,
            impulse_response: case.impulse_response,
            feedback: case.feedback,
            rhs: case.rhs,
            impulse: case.impulse,
            lower: case.lower,
            upper: case.upper,
        };
        assert_eq!(case.result_bits.len(), 4);
        for (sweep, expected) in case.result_bits.into_iter().enumerate() {
            row.solve(&mut bodies).unwrap();
            let actual: Vec<_> = bodies[0]
                .linear
                .into_iter()
                .chain(bodies[0].angular)
                .chain([row.impulse])
                .map(f32::to_bits)
                .collect();
            assert_eq!(
                actual.as_slice(),
                expected,
                "surface {index}, sweep {sweep}"
            );
        }
    }
}

#[test]
#[ignore = "requires WOT_0922_SURFACE_CORPUS from audit_native_surface_0922.py"]
fn native_surface_row_bits() {
    let path = std::env::var_os("WOT_0922_SURFACE_CORPUS").expect("set WOT_0922_SURFACE_CORPUS");
    check(serde_json::from_reader(std::fs::File::open(path).unwrap()).unwrap());
}

#[test]
fn included_native_surface_rows() {
    check(serde_json::from_slice(include_bytes!("fixtures/surface-golden.json")).unwrap());
}
