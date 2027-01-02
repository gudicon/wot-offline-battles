use serde::Deserialize;
use wot_offline_server::solver::{
    BodyAccumulator, Limits,
    mixed::{MixedPairConstraint, MixedSurfaceConstraint},
    prepare::{BodyProperties, Correction},
};

#[derive(Deserialize)]
struct Body {
    center: [f32; 3],
    inverse_mass: f32,
    inverse_inertia: [[f32; 3]; 3],
    free_motion: [f32; 6],
}
impl Body {
    fn properties(&self) -> BodyProperties {
        BodyProperties {
            center: self.center,
            inverse_mass: self.inverse_mass,
            inverse_inertia: self.inverse_inertia,
            free_motion: self.free_motion,
        }
    }
}
#[derive(Deserialize)]
struct PairInput {
    bodies: [Body; 2],
    coefficients: [f32; 12],
    inverse_dt: f32,
    softness: f32,
    cached_impulse: f32,
    correction: Option<[f32; 3]>,
    limits: Option<[f32; 2]>,
    accumulators: [f32; 12],
}
#[derive(Deserialize)]
struct PairCase {
    input: PairInput,
    result_bits: Vec<u32>,
}
#[derive(Deserialize)]
struct SurfaceInput {
    properties: Body,
    coefficients: [f32; 6],
    inverse_dt: f32,
    softness: f32,
    cached_impulse: f32,
    correction: Option<[f32; 3]>,
    lower: f32,
    upper: f32,
    accumulator: [f32; 6],
}
#[derive(Deserialize)]
struct SurfaceCase {
    input: SurfaceInput,
    prepared_bits: Vec<u32>,
    sweep_bits: Vec<Vec<u32>>,
}
#[derive(Deserialize)]
struct Corpus {
    format: String,
    cases: Vec<PairCase>,
    surfaces: Vec<SurfaceCase>,
}

fn correction(raw: Option<[f32; 3]>) -> Correction {
    raw.map_or(Correction::None, |[factor, deadzone, error]| {
        Correction::Position {
            factor,
            deadzone,
            error,
        }
    })
}
fn accumulator(raw: &[f32]) -> BodyAccumulator {
    BodyAccumulator {
        linear: raw[..3].try_into().unwrap(),
        angular: raw[3..6].try_into().unwrap(),
    }
}

#[test]
#[ignore = "requires WOT_0922_MIXED_CORPUS generated with same-host reciprocal and D3DX helpers"]
fn native_mixed_pair_and_surface_preparation_bits() {
    let path = std::env::var("WOT_0922_MIXED_CORPUS").unwrap();
    let corpus: Corpus = serde_json::from_slice(&std::fs::read(path).unwrap()).unwrap();
    assert_eq!(corpus.format, "wot-mixed-pair-reference-v1");
    assert!(!corpus.cases.is_empty());
    assert!(!corpus.surfaces.is_empty());
    for (index, case) in corpus.cases.iter().enumerate() {
        let c = &case.input;
        let mut accumulators = [
            accumulator(&c.accumulators[..6]),
            accumulator(&c.accumulators[6..]),
        ];
        let row = MixedPairConstraint {
            body_a: 0,
            body_b: 1,
            coefficients: c.coefficients,
            inverse_dt: c.inverse_dt,
            softness: c.softness,
            cached_impulse: c.cached_impulse,
            correction: correction(c.correction),
            limits: c
                .limits
                .map_or(Limits::Unbounded, |[lower, upper]| Limits::Bounded {
                    lower,
                    upper,
                }),
        }
        .prepare(
            &c.bodies.iter().map(Body::properties).collect::<Vec<_>>(),
            &mut accumulators,
        )
        .unwrap();
        let words: Vec<_> = row
            .velocity_coefficients
            .into_iter()
            .chain(row.impulse_response)
            .chain([row.rhs, row.feedback, row.impulse])
            .chain(
                accumulators
                    .iter()
                    .flat_map(|a| a.linear.into_iter().chain(a.angular)),
            )
            .map(f32::to_bits)
            .collect();
        assert_eq!(words, case.result_bits, "mixed pair {index}");
    }
    for (index, case) in corpus.surfaces.iter().enumerate() {
        let c = &case.input;
        let mut accumulators = [accumulator(&c.accumulator)];
        let mut row = MixedSurfaceConstraint {
            body: 0,
            coefficients: c.coefficients,
            inverse_dt: c.inverse_dt,
            softness: c.softness,
            cached_impulse: c.cached_impulse,
            correction: correction(c.correction),
            lower: c.lower,
            upper: c.upper,
        }
        .prepare(&[c.properties.properties()], &mut accumulators)
        .unwrap();
        let words: Vec<_> = row
            .velocity_coefficients
            .into_iter()
            .chain(row.impulse_response)
            .chain([row.rhs, row.feedback, row.impulse])
            .chain(accumulators[0].linear)
            .chain(accumulators[0].angular)
            .map(f32::to_bits)
            .collect();
        assert_eq!(words, case.prepared_bits, "mixed surface {index}");
        for expected in &case.sweep_bits {
            row.solve(&mut accumulators).unwrap();
            let words: Vec<_> = accumulators[0]
                .linear
                .into_iter()
                .chain(accumulators[0].angular)
                .chain([row.impulse])
                .map(f32::to_bits)
                .collect();
            assert_eq!(&words, expected, "mixed surface sweep {index}");
        }
    }
}

#[test]
fn an_angular_coupling_transfers_rotation_without_linear_traction() {
    let properties = std::array::from_fn::<_, 2, _>(|i| BodyProperties {
        center: [0.; 3],
        inverse_mass: 1.,
        inverse_inertia: [[1., 0., 0.], [0., 1., 0.], [0., 0., 1.]],
        free_motion: if i == 0 {
            [0., 0., 0., 0., 4., 0.]
        } else {
            [0.; 6]
        },
    });
    let mut accumulators = [BodyAccumulator {
        linear: [0.; 3],
        angular: [0.; 3],
    }; 2];
    let mut row = MixedPairConstraint {
        body_a: 0,
        body_b: 1,
        coefficients: [0., 0., 0., 0., 1., 0., 0., 0., 0., 0., 1., 0.],
        inverse_dt: 32.,
        softness: 0.,
        cached_impulse: 0.,
        correction: Correction::None,
        limits: Limits::Unbounded,
    }
    .prepare(&properties, &mut accumulators)
    .unwrap();
    for _ in 0..4 {
        row.solve(&mut accumulators).unwrap();
    }
    assert_eq!(accumulators[0].linear, [0.; 3]);
    assert_eq!(accumulators[1].linear, [0.; 3]);
    assert!((accumulators[0].angular[1] + 2.).abs() < 0.0001);
    assert!((accumulators[1].angular[1] - 2.).abs() < 0.0001);
}
