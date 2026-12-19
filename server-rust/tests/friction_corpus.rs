//! Original frozen-bound friction instructions, not contact/world acceptance.
use serde::Deserialize;
use wot_offline_server::solver::{
    BodyAccumulator, Limits, Row,
    friction::{
        FrictionLink, PairFrictionConstraint, PairFrictionRow, SurfaceFrictionConstraint,
        SurfaceFrictionRow,
    },
    native_reciprocal,
    prepare::BodyProperties,
    surface::SurfaceRow,
};

#[derive(Deserialize)]
struct Input {
    kind: String,
    velocity: Vec<f32>,
    velocity_coefficients: Vec<f32>,
    impulse_response: Vec<f32>,
    rhs: f32,
    feedback: f32,
    impulse: f32,
    normal_impulse: f32,
    later_normal_impulse: f32,
    negative_coefficient: f32,
    positive_coefficient: f32,
}
#[derive(Deserialize)]
struct Case {
    input: Input,
    bounds_bits: [u32; 2],
    sweep_bits: Vec<Vec<u32>>,
}
#[derive(Deserialize)]
struct References {
    format: String,
    cases: Vec<Case>,
    #[serde(default)]
    preparations: Vec<PreparationCase>,
    math_version: Option<[u32; 4]>,
    #[serde(default)]
    math_profile: Vec<String>,
    reciprocal_provider: Option<String>,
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
    kind: String,
    properties: Vec<Properties>,
    axis: [f32; 3],
    anchor_a: [f32; 3],
    anchor_b: [f32; 3],
    inverse_dt: f32,
    normal_impulse: f32,
    later_normal_impulse: f32,
    negative_coefficient: f32,
    positive_coefficient: f32,
    accumulators: Vec<[f32; 6]>,
}
#[derive(Deserialize)]
struct PreparationCase {
    input: PreparationInput,
    prepared_bits: Vec<u32>,
    bounds_bits: [u32; 2],
    sweep_bits: Vec<Vec<u32>>,
    diagonal_bits: Option<[u32; 4]>,
    reciprocal_bits: Option<[u32; 4]>,
}

enum Friction {
    Surface(SurfaceFrictionRow),
    Pair(PairFrictionRow),
}

fn check(references: References) {
    assert_eq!(references.format, "wot-friction-reference-v1");
    assert!(!references.cases.is_empty());
    if !references.preparations.is_empty() {
        assert_eq!(references.math_version, Some([9, 29, 952, 3111]));
        assert!(
            references
                .math_profile
                .iter()
                .any(|p| p == "D3DXVec3TransformNormal 305a7 1baf1a")
        );
        assert_eq!(
            references.reciprocal_provider.as_deref(),
            Some("host_native_rcpps")
        );
    }
    for (index, case) in references.cases.into_iter().enumerate() {
        let input = case.input;
        let link = FrictionLink {
            normal_constraint: 0,
            negative_coefficient: input.negative_coefficient,
            positive_coefficient: input.positive_coefficient,
        };
        let mut bodies: Vec<_> = input
            .velocity
            .chunks_exact(6)
            .map(|v| BodyAccumulator {
                linear: v[..3].try_into().unwrap(),
                angular: v[3..].try_into().unwrap(),
            })
            .collect();
        let mut caches = [input.normal_impulse];
        let mut friction = match input.kind.as_str() {
            "surface" => Friction::Surface(SurfaceFrictionRow {
                row: SurfaceRow {
                    body: 0,
                    velocity_coefficients: input.velocity_coefficients.try_into().unwrap(),
                    impulse_response: input.impulse_response.try_into().unwrap(),
                    rhs: input.rhs,
                    feedback: input.feedback,
                    impulse: input.impulse,
                    lower: 0.,
                    upper: 0.,
                },
                link,
            }),
            "pair" => Friction::Pair(PairFrictionRow {
                row: Row {
                    body_a: 0,
                    body_b: 1,
                    velocity_coefficients: input.velocity_coefficients.try_into().unwrap(),
                    impulse_response: input.impulse_response.try_into().unwrap(),
                    rhs: input.rhs,
                    feedback: input.feedback,
                    impulse: input.impulse,
                    limits: Limits::Unbounded,
                },
                link,
            }),
            kind => panic!("unexpected friction kind {kind}"),
        };
        match &mut friction {
            Friction::Surface(row) => row.freeze_limits(&caches).unwrap(),
            Friction::Pair(row) => row.freeze_limits(&caches).unwrap(),
        }
        assert_eq!(case.sweep_bits.len(), 4);
        for (sweep, expected) in case.sweep_bits.into_iter().enumerate() {
            if sweep == 1 {
                caches[0] = input.later_normal_impulse;
                assert_eq!(caches[0].to_bits(), input.later_normal_impulse.to_bits());
            }
            let (impulse, bounds) = match &mut friction {
                Friction::Surface(row) => {
                    row.solve(&mut bodies).unwrap();
                    (row.row.impulse, [row.row.lower, row.row.upper])
                }
                Friction::Pair(row) => {
                    row.solve(&mut bodies).unwrap();
                    let Limits::Bounded { lower, upper } = row.row.limits else {
                        panic!("unbounded friction row");
                    };
                    (row.row.impulse, [lower, upper])
                }
            };
            assert_eq!(
                bounds.map(f32::to_bits),
                case.bounds_bits,
                "bounds case {index}, sweep {sweep}"
            );
            let actual: Vec<_> = bodies
                .iter()
                .flat_map(|b| b.linear.into_iter().chain(b.angular))
                .chain([impulse])
                .map(f32::to_bits)
                .collect();
            assert_eq!(actual, expected, "friction case {index}, sweep {sweep}");
        }
    }
    for (index, case) in references.preparations.into_iter().enumerate() {
        let input = case.input;
        let link = FrictionLink {
            normal_constraint: 0,
            negative_coefficient: input.negative_coefficient,
            positive_coefficient: input.positive_coefficient,
        };
        let properties: Vec<_> = input
            .properties
            .iter()
            .map(|p| BodyProperties {
                center: p.center,
                inverse_mass: p.inverse_mass,
                inverse_inertia: p.inverse_inertia,
                free_motion: p.free_motion,
            })
            .collect();
        let mut bodies: Vec<_> = input
            .accumulators
            .iter()
            .map(|v| BodyAccumulator {
                linear: v[..3].try_into().unwrap(),
                angular: v[3..].try_into().unwrap(),
            })
            .collect();
        let mut friction = match input.kind.as_str() {
            "surface" => {
                assert!(case.diagonal_bits.is_none() && case.reciprocal_bits.is_none());
                Friction::Surface(
                    SurfaceFrictionConstraint {
                        body: 0,
                        axis: input.axis,
                        anchor: input.anchor_a,
                        inverse_dt: input.inverse_dt,
                        link,
                    }
                    .prepare(&properties, &mut bodies)
                    .unwrap(),
                )
            }
            "pair" => {
                let diagonals = case.diagonal_bits.unwrap();
                let reciprocals = case.reciprocal_bits.unwrap();
                for lane in 0..4 {
                    assert_eq!(
                        native_reciprocal(f32::from_bits(diagonals[lane]))
                            .unwrap()
                            .to_bits(),
                        reciprocals[lane],
                        "regenerate host RCPPS corpus: case {index}, lane {lane}"
                    );
                }
                Friction::Pair(
                    PairFrictionConstraint {
                        body_a: 0,
                        body_b: 1,
                        axis: input.axis,
                        anchor_a: input.anchor_a,
                        anchor_b: input.anchor_b,
                        inverse_dt: input.inverse_dt,
                        link,
                    }
                    .prepare(&properties, &mut bodies)
                    .unwrap(),
                )
            }
            kind => panic!("unexpected prepared friction kind {kind}"),
        };
        let mut prepared: Vec<f32> = match &friction {
            Friction::Surface(friction) => {
                let r = &friction.row;
                assert_eq!([r.lower, r.upper], [-f32::MAX, f32::MAX]);
                r.velocity_coefficients
                    .into_iter()
                    .chain(r.impulse_response)
                    .chain([r.rhs, r.feedback, r.impulse])
                    .collect()
            }
            Friction::Pair(friction) => {
                let r = &friction.row;
                assert!(
                    matches!(r.limits, Limits::Bounded { lower, upper } if lower == -f32::MAX && upper == f32::MAX)
                );
                r.velocity_coefficients
                    .into_iter()
                    .chain(r.impulse_response)
                    .chain([r.rhs, r.feedback, r.impulse])
                    .collect()
            }
        };
        prepared.extend(
            bodies
                .iter()
                .flat_map(|b| b.linear.into_iter().chain(b.angular)),
        );
        assert_eq!(
            prepared.into_iter().map(f32::to_bits).collect::<Vec<_>>(),
            case.prepared_bits,
            "wrapper preparation {index}"
        );
        let mut caches = [input.normal_impulse];
        match &mut friction {
            Friction::Surface(row) => row.freeze_limits(&caches).unwrap(),
            Friction::Pair(row) => row.freeze_limits(&caches).unwrap(),
        }
        assert_eq!(case.sweep_bits.len(), 4);
        for (sweep, expected) in case.sweep_bits.into_iter().enumerate() {
            if sweep == 1 {
                caches[0] = input.later_normal_impulse;
                assert_eq!(caches[0].to_bits(), input.later_normal_impulse.to_bits());
            }
            let (impulse, bounds) = match &mut friction {
                Friction::Surface(row) => {
                    row.solve(&mut bodies).unwrap();
                    (row.row.impulse, [row.row.lower, row.row.upper])
                }
                Friction::Pair(row) => {
                    row.solve(&mut bodies).unwrap();
                    let Limits::Bounded { lower, upper } = row.row.limits else {
                        panic!("unbounded friction row");
                    };
                    (row.row.impulse, [lower, upper])
                }
            };
            assert_eq!(
                bounds.map(f32::to_bits),
                case.bounds_bits,
                "prepared bounds {index}, sweep {sweep}"
            );
            let actual: Vec<_> = bodies
                .iter()
                .flat_map(|b| b.linear.into_iter().chain(b.angular))
                .chain([impulse])
                .map(f32::to_bits)
                .collect();
            assert_eq!(actual, expected, "prepared friction {index}, sweep {sweep}");
        }
    }
}

#[test]
#[ignore = "requires WOT_0922_FRICTION_CORPUS from audit_native_friction_0922.py"]
fn native_frozen_bound_friction_bits() {
    let path = std::env::var_os("WOT_0922_FRICTION_CORPUS").expect("set WOT_0922_FRICTION_CORPUS");
    check(serde_json::from_reader(std::fs::File::open(path).unwrap()).unwrap());
}

#[test]
fn included_native_friction_rows() {
    check(serde_json::from_slice(include_bytes!("fixtures/friction-golden.json")).unwrap());
}
