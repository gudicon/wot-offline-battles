//! Original x86 preparation with host-native RCPPS replacing Unicorn's division.
use serde::Deserialize;
use std::fs::File;
use wot_offline_server::solver::prepare::{BodyProperties, Constraint, Correction};
use wot_offline_server::solver::{BodyAccumulator, Limits, native_reciprocal};

#[derive(Deserialize)]
struct Body {
    center: [f32; 3],
    inverse_mass: f32,
    inverse_inertia: [[f32; 3]; 3],
    free_motion: [f32; 6],
}
#[derive(Deserialize)]
struct Input {
    bodies: [Body; 2],
    axis: [f32; 3],
    anchor_a: [f32; 3],
    anchor_b: [f32; 3],
    inverse_dt: f32,
    softness: f32,
    cached_impulse: f32,
    correction: Option<[f32; 3]>,
    limits: Option<[f32; 2]>,
    accumulators: [f32; 12],
}
#[derive(Deserialize)]
struct Case {
    input: Input,
    diagonal_bits: [u32; 4],
    reciprocal_bits: [u32; 4],
    result_bits: Vec<u32>,
}
#[derive(Deserialize)]
struct References {
    format: String,
    reciprocal_provider: String,
    cases: Vec<Case>,
}

#[test]
#[ignore = "requires WOT_0922_ROW_PREPARE_CORPUS generated with this host's reciprocal helper"]
fn hybrid_row_preparation_bits() {
    let path =
        std::env::var_os("WOT_0922_ROW_PREPARE_CORPUS").expect("set WOT_0922_ROW_PREPARE_CORPUS");
    let references: References = serde_json::from_reader(File::open(path).unwrap()).unwrap();
    assert_eq!(references.format, "wot-hybrid-row-prepare-reference-v1");
    assert_eq!(references.reciprocal_provider, "host_native_rcpps");
    assert!(!references.cases.is_empty());
    for (i, case) in references.cases.iter().enumerate() {
        let input = &case.input;
        for j in 0..4 {
            assert_eq!(
                native_reciprocal(f32::from_bits(case.diagonal_bits[j]))
                    .unwrap()
                    .to_bits(),
                case.reciprocal_bits[j],
                "host RCPPS mismatch; regenerate corpus on this host: case {i}"
            );
        }
        let properties: Vec<_> = input
            .bodies
            .iter()
            .map(|b| BodyProperties {
                center: b.center,
                inverse_mass: b.inverse_mass,
                inverse_inertia: b.inverse_inertia,
                free_motion: b.free_motion,
            })
            .collect();
        let mut accumulators = [
            BodyAccumulator {
                linear: input.accumulators[0..3].try_into().unwrap(),
                angular: input.accumulators[3..6].try_into().unwrap(),
            },
            BodyAccumulator {
                linear: input.accumulators[6..9].try_into().unwrap(),
                angular: input.accumulators[9..12].try_into().unwrap(),
            },
        ];
        let constraint = Constraint {
            body_a: 0,
            body_b: 1,
            axis: input.axis,
            anchor_a: input.anchor_a,
            anchor_b: input.anchor_b,
            inverse_dt: input.inverse_dt,
            softness: input.softness,
            cached_impulse: input.cached_impulse,
            correction: input
                .correction
                .map_or(Correction::None, |[factor, deadzone, error]| {
                    Correction::Position {
                        factor,
                        deadzone,
                        error,
                    }
                }),
            limits: input
                .limits
                .map_or(Limits::Unbounded, |[lower, upper]| Limits::Bounded {
                    lower,
                    upper,
                }),
        };
        let row = constraint.prepare(&properties, &mut accumulators).unwrap();
        let actual: Vec<_> = row
            .velocity_coefficients
            .into_iter()
            .chain(row.impulse_response)
            .chain([row.rhs, row.feedback, row.impulse])
            .chain(
                accumulators
                    .into_iter()
                    .flat_map(|a| a.linear.into_iter().chain(a.angular)),
            )
            .map(f32::to_bits)
            .collect();
        assert_eq!(actual, case.result_bits, "preparation case {i}");
    }
    eprintln!(
        "Validated {} hybrid host-RCPPS preparation cases",
        references.cases.len()
    );
}
