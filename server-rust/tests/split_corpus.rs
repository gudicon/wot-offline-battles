//! Original prepared type-2 row arithmetic; no full-world or driving acceptance.
use serde::Deserialize;
use wot_offline_server::solver::{
    BodyAccumulator, Limits, Row,
    split::{SplitRow, SplitSurfaceRow},
    surface::SurfaceRow,
};

#[derive(Deserialize)]
struct Case {
    main_accumulators: Vec<[f32; 6]>,
    split_accumulators: Vec<[f32; 6]>,
    velocity_coefficients: Vec<f32>,
    impulse_response: Vec<f32>,
    rhs: f32,
    feedback: f32,
    impulse: f32,
    split_rhs: f32,
    split_feedback: f32,
    split_impulse: f32,
    lower: f32,
    upper: f32,
    result_bits: Vec<Vec<u32>>,
}
#[derive(Deserialize)]
struct References {
    format: String,
    cases: Vec<Case>,
}

fn accumulator(values: [f32; 6]) -> BodyAccumulator {
    BodyAccumulator {
        linear: values[..3].try_into().unwrap(),
        angular: values[3..].try_into().unwrap(),
    }
}

fn check(references: References) {
    assert_eq!(references.format, "wot-split-reference-v1");
    assert!(!references.cases.is_empty());
    for (index, case) in references.cases.into_iter().enumerate() {
        let mut main: Vec<_> = case
            .main_accumulators
            .iter()
            .copied()
            .map(accumulator)
            .collect();
        let mut split: Vec<_> = case
            .split_accumulators
            .iter()
            .copied()
            .map(accumulator)
            .collect();
        let count = main.len();
        assert_eq!(case.result_bits.len(), 4);
        let mut surface_row = (count == 1).then(|| SplitSurfaceRow {
            main: SurfaceRow {
                body: 0,
                velocity_coefficients: case.velocity_coefficients.as_slice().try_into().unwrap(),
                impulse_response: case.impulse_response.as_slice().try_into().unwrap(),
                rhs: case.rhs,
                feedback: case.feedback,
                impulse: case.impulse,
                lower: case.lower,
                upper: case.upper,
            },
            rhs: case.split_rhs,
            feedback: case.split_feedback,
            impulse: case.split_impulse,
        });
        let mut pair_row = (count == 2).then(|| SplitRow {
            main: Row {
                body_a: 0,
                body_b: 1,
                velocity_coefficients: case.velocity_coefficients.as_slice().try_into().unwrap(),
                impulse_response: case.impulse_response.as_slice().try_into().unwrap(),
                rhs: case.rhs,
                feedback: case.feedback,
                impulse: case.impulse,
                limits: Limits::Bounded {
                    lower: case.lower,
                    upper: case.upper,
                },
            },
            rhs: case.split_rhs,
            impulse: case.split_impulse,
        });
        for (sweep, expected) in case.result_bits.into_iter().enumerate() {
            let impulses = if let Some(row) = &mut surface_row {
                row.solve(&mut main, &mut split).unwrap();
                [row.main.impulse, row.impulse]
            } else {
                let row = pair_row.as_mut().unwrap();
                row.solve(&mut main, &mut split).unwrap();
                [row.main.impulse, row.impulse]
            };
            let actual: Vec<_> = main
                .iter()
                .chain(&split)
                .flat_map(|b| b.linear.into_iter().chain(b.angular))
                .chain(impulses)
                .map(f32::to_bits)
                .collect();
            assert_eq!(actual, expected, "split row {index}, sweep {sweep}");
        }
    }
}

#[test]
#[ignore = "requires WOT_0922_SPLIT_CORPUS from audit_native_split_0922.py"]
fn native_split_row_bits() {
    let path = std::env::var_os("WOT_0922_SPLIT_CORPUS").expect("set WOT_0922_SPLIT_CORPUS");
    check(serde_json::from_reader(std::fs::File::open(path).unwrap()).unwrap());
}

#[test]
fn included_native_split_rows() {
    check(serde_json::from_slice(include_bytes!("fixtures/split-golden.json")).unwrap());
}

#[derive(Deserialize)]
struct Properties {
    center: [f32; 3],
    inverse_mass: f32,
    inverse_inertia: [[f32; 3]; 3],
    free_motion: [f32; 6],
}
#[derive(Deserialize)]
struct PreparationInput {
    bodies: Vec<Properties>,
    axis: [f32; 3],
    anchor_a: [f32; 3],
    anchor_b: [f32; 3],
    inverse_dt: f32,
    softness: f32,
    cached_impulse: f32,
    correction: Option<[f32; 3]>,
    limits: [f32; 2],
    accumulators: Vec<f32>,
}
#[derive(Deserialize)]
struct PreparationCase {
    input: PreparationInput,
    diagonal_bits: Option<[u32; 4]>,
    reciprocal_bits: Option<[u32; 4]>,
    result_bits: Vec<u32>,
}
#[derive(Deserialize)]
struct PreparationReferences {
    format: String,
    reciprocal_provider: String,
    math_version: [u32; 4],
    cases: Vec<PreparationCase>,
}

#[test]
#[ignore = "requires WOT_0922_SPLIT_PREPARE_CORPUS from audit_native_split_prepare_0922.py"]
fn native_split_preparation_bits() {
    use wot_offline_server::solver::{
        native_reciprocal,
        prepare::{BodyProperties, Constraint, Correction},
        surface::SurfaceConstraint,
    };
    let path = std::env::var_os("WOT_0922_SPLIT_PREPARE_CORPUS")
        .expect("set WOT_0922_SPLIT_PREPARE_CORPUS");
    let refs: PreparationReferences =
        serde_json::from_reader(std::fs::File::open(path).unwrap()).unwrap();
    assert_eq!(refs.format, "wot-split-prepare-reference-v1");
    assert_eq!(refs.reciprocal_provider, "host_native_rcpps");
    assert_eq!(refs.math_version, [9, 29, 952, 3111]);
    assert!(!refs.cases.is_empty());
    for (index, case) in refs.cases.into_iter().enumerate() {
        if let (Some(diagonals), Some(reciprocals)) = (case.diagonal_bits, case.reciprocal_bits) {
            for (diagonal, expected) in diagonals.into_iter().zip(reciprocals) {
                assert_eq!(
                    native_reciprocal(f32::from_bits(diagonal))
                        .unwrap()
                        .to_bits(),
                    expected,
                    "host reciprocal mismatch; regenerate corpus on this host"
                );
            }
        }
        let input = case.input;
        let properties: Vec<_> = input
            .bodies
            .into_iter()
            .map(|p| BodyProperties {
                center: p.center,
                inverse_mass: p.inverse_mass,
                inverse_inertia: p.inverse_inertia,
                free_motion: p.free_motion,
            })
            .collect();
        let mut accumulators: Vec<_> = input
            .accumulators
            .chunks_exact(6)
            .map(|v| accumulator(v.try_into().unwrap()))
            .collect();
        let correction = input
            .correction
            .map_or(Correction::None, |[factor, deadzone, error]| {
                Correction::Position {
                    factor,
                    deadzone,
                    error,
                }
            });
        let (coefficients, response, state, split) = if properties.len() == 1 {
            let constraint = SurfaceConstraint {
                body: 0,
                axis: input.axis,
                anchor: input.anchor_a,
                inverse_dt: input.inverse_dt,
                softness: input.softness,
                cached_impulse: input.cached_impulse,
                correction,
                lower: input.limits[0],
                upper: input.limits[1],
            };
            let row =
                SplitSurfaceRow::prepare(&constraint, &properties, &mut accumulators).unwrap();
            (
                row.main.velocity_coefficients.to_vec(),
                row.main.impulse_response.to_vec(),
                [row.main.rhs, row.main.feedback, row.main.impulse],
                [row.rhs, row.impulse],
            )
        } else {
            let constraint = Constraint {
                body_a: 0,
                body_b: 1,
                axis: input.axis,
                anchor_a: input.anchor_a,
                anchor_b: input.anchor_b,
                inverse_dt: input.inverse_dt,
                softness: input.softness,
                cached_impulse: input.cached_impulse,
                correction,
                limits: Limits::Bounded {
                    lower: input.limits[0],
                    upper: input.limits[1],
                },
            };
            let row = SplitRow::prepare(&constraint, &properties, &mut accumulators).unwrap();
            (
                row.main.velocity_coefficients.to_vec(),
                row.main.impulse_response.to_vec(),
                [row.main.rhs, row.main.feedback, row.main.impulse],
                [row.rhs, row.impulse],
            )
        };
        let actual: Vec<_> = coefficients
            .into_iter()
            .chain(response)
            .chain(state)
            .chain(
                accumulators
                    .iter()
                    .flat_map(|b| b.linear.into_iter().chain(b.angular)),
            )
            .chain(split)
            .map(f32::to_bits)
            .collect();
        assert_eq!(actual, case.result_bits, "split preparation {index}");
    }
}
