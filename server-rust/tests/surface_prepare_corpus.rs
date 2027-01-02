//! Native one-body preparation/sweeps with the explicit reviewed D3DX profile.
use serde::Deserialize;
use wot_offline_server::solver::{
    BodyAccumulator,
    prepare::{BodyProperties, Correction},
    surface::SurfaceConstraint,
};

#[derive(Deserialize)]
struct Properties {
    center: [f32; 3],
    inverse_mass: f32,
    inverse_inertia: [[f32; 3]; 3],
    free_motion: [f32; 6],
}
#[derive(Deserialize)]
struct Input {
    properties: Properties,
    axis: [f32; 3],
    anchor: [f32; 3],
    inverse_dt: f32,
    softness: f32,
    cached_impulse: f32,
    correction: Option<[f32; 3]>,
    lower: f32,
    upper: f32,
    accumulator: [f32; 6],
}
#[derive(Deserialize)]
struct Case {
    input: Input,
    prepared_bits: Vec<u32>,
    sweep_bits: Vec<[u32; 7]>,
}
#[derive(Deserialize)]
struct References {
    format: String,
    math_version: [u32; 4],
    math_profile: Vec<String>,
    cases: Vec<Case>,
}

fn check(references: References) {
    assert_eq!(references.format, "wot-surface-prepare-reference-v1");
    assert_eq!(references.math_version, [9, 29, 952, 3111]);
    assert!(
        references
            .math_profile
            .iter()
            .any(|p| p == "D3DXVec3TransformNormal 305a7 1baf1a")
    );
    assert!(!references.cases.is_empty());
    for (index, case) in references.cases.into_iter().enumerate() {
        let input = case.input;
        let properties = [BodyProperties {
            center: input.properties.center,
            inverse_mass: input.properties.inverse_mass,
            inverse_inertia: input.properties.inverse_inertia,
            free_motion: input.properties.free_motion,
        }];
        let mut bodies = [BodyAccumulator {
            linear: input.accumulator[..3].try_into().unwrap(),
            angular: input.accumulator[3..].try_into().unwrap(),
        }];
        let constraint = SurfaceConstraint {
            body: 0,
            axis: input.axis,
            anchor: input.anchor,
            inverse_dt: input.inverse_dt,
            softness: input.softness,
            cached_impulse: input.cached_impulse,
            lower: input.lower,
            upper: input.upper,
            correction: input
                .correction
                .map_or(Correction::None, |[factor, deadzone, error]| {
                    Correction::Position {
                        factor,
                        deadzone,
                        error,
                    }
                }),
        };
        let mut row = constraint.prepare(&properties, &mut bodies).unwrap();
        let prepared: Vec<_> = row
            .velocity_coefficients
            .into_iter()
            .chain(row.impulse_response)
            .chain([row.rhs, row.feedback, row.impulse])
            .chain(bodies[0].linear)
            .chain(bodies[0].angular)
            .map(f32::to_bits)
            .collect();
        assert_eq!(prepared, case.prepared_bits, "preparation {index}");
        assert_eq!(case.sweep_bits.len(), 4);
        for (sweep, expected) in case.sweep_bits.into_iter().enumerate() {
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
                "prepared surface {index}, sweep {sweep}"
            );
        }
    }
}

#[test]
#[ignore = "requires WOT_0922_SURFACE_PREPARE_CORPUS from audit_native_surface_prepare_0922.py"]
fn native_surface_preparation_bits() {
    let path = std::env::var_os("WOT_0922_SURFACE_PREPARE_CORPUS")
        .expect("set WOT_0922_SURFACE_PREPARE_CORPUS");
    check(serde_json::from_reader(std::fs::File::open(path).unwrap()).unwrap());
}

#[test]
fn included_native_surface_preparations() {
    check(serde_json::from_slice(include_bytes!("fixtures/surface-prepare-golden.json")).unwrap());
}
