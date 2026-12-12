//! Original prepared-row arithmetic, not native world or driving acceptance.
use serde::Deserialize;
use std::fs::File;
use wot_offline_server::solver::{BodyAccumulator, Limits, Row};

#[derive(Deserialize)]
struct Case {
    velocity: [f32; 12],
    velocity_coefficients: [f32; 12],
    impulse_response: [f32; 12],
    rhs: f32,
    feedback: f32,
    impulse: f32,
    limits: Option<[f32; 2]>,
    result_bits: [u32; 13],
}

#[derive(Deserialize)]
struct References {
    format: String,
    cases: Vec<Case>,
}

#[test]
#[ignore = "requires WOT_0922_SOLVER_CORPUS pointing to solver-references.json"]
fn native_two_body_row_bits() {
    let path = std::env::var_os("WOT_0922_SOLVER_CORPUS").expect("set WOT_0922_SOLVER_CORPUS");
    let references: References = serde_json::from_reader(File::open(path).unwrap()).unwrap();
    check_references(references);
}

#[test]
fn included_native_two_body_rows() {
    let references: References =
        serde_json::from_slice(include_bytes!("fixtures/solver-golden.json")).unwrap();
    check_references(references);
}

fn check_references(references: References) {
    assert_eq!(references.format, "wot-native-solver-reference-v1");
    assert!(!references.cases.is_empty());
    for (i, case) in references.cases.iter().enumerate() {
        let mut bodies = [
            BodyAccumulator {
                linear: case.velocity[0..3].try_into().unwrap(),
                angular: case.velocity[3..6].try_into().unwrap(),
            },
            BodyAccumulator {
                linear: case.velocity[6..9].try_into().unwrap(),
                angular: case.velocity[9..12].try_into().unwrap(),
            },
        ];
        let mut row = Row {
            body_a: 0,
            body_b: 1,
            velocity_coefficients: case.velocity_coefficients,
            impulse_response: case.impulse_response,
            rhs: case.rhs,
            feedback: case.feedback,
            impulse: case.impulse,
            limits: case
                .limits
                .map_or(Limits::Unbounded, |[lower, upper]| Limits::Bounded {
                    lower,
                    upper,
                }),
        };
        row.solve(&mut bodies).unwrap();
        let actual: Vec<u32> = bodies
            .into_iter()
            .flat_map(|b| b.linear.into_iter().chain(b.angular))
            .chain([row.impulse])
            .map(f32::to_bits)
            .collect();
        assert_eq!(actual.as_slice(), case.result_bits, "row case {i}");
    }
    eprintln!(
        "Validated {} original prepared-row cases",
        references.cases.len()
    );
}
