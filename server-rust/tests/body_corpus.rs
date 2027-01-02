//! Original arithmetic with an explicit supplied D3DX result boundary.
use serde::Deserialize;
use std::fs::File;
use wot_offline_server::{
    body::{BodyInput, StepBodies},
    solver::{BodyAccumulator, Error},
};

#[derive(Deserialize)]
struct Sample {
    center: [f32; 3],
    inverse_mass: f32,
    inverse_inertia: [[f32; 3]; 3],
    linear_velocity: [f32; 3],
    angular_velocity: [f32; 3],
    force: [f32; 3],
    torque_response: [f32; 3],
}
impl Sample {
    fn input(&self) -> BodyInput {
        BodyInput {
            center: self.center,
            inverse_mass: self.inverse_mass,
            inverse_inertia: self.inverse_inertia,
            linear_velocity: self.linear_velocity,
            angular_velocity: self.angular_velocity,
            force: self.force,
            torque_response: self.torque_response,
        }
    }
}
#[derive(Deserialize)]
struct Registration {
    sample: Sample,
    dt: f32,
    result_bits: [u32; 12],
}
#[derive(Deserialize)]
struct Motion {
    sample: Sample,
    dt: f32,
    correction: [f32; 6],
    split: [f32; 6],
    result_bits: Option<[u32; 15]>,
}
#[derive(Deserialize)]
struct References {
    format: String,
    transform_boundary: String,
    registrations: Vec<Registration>,
    motions: Vec<Motion>,
}

#[test]
#[ignore = "requires WOT_0922_BODY_CORPUS pointing to body-references.json"]
fn original_body_arithmetic_bits() {
    let path = std::env::var_os("WOT_0922_BODY_CORPUS").expect("set WOT_0922_BODY_CORPUS");
    check(serde_json::from_reader(File::open(path).unwrap()).unwrap());
}

#[test]
fn included_body_arithmetic_bits() {
    check(serde_json::from_slice(include_bytes!("fixtures/body-golden.json")).unwrap());
}

fn check(references: References) {
    assert_eq!(references.format, "wot-body-arithmetic-reference-v1");
    assert_eq!(references.transform_boundary, "supplied_torque_response");
    assert!(!references.registrations.is_empty() && !references.motions.is_empty());
    for (i, case) in references.registrations.iter().enumerate() {
        let mut step = StepBodies::new(case.dt).unwrap();
        let index = step.register(42, &case.sample.input()).unwrap();
        assert_eq!(index, 0);
        let (properties, accumulators) = step.buffers_mut();
        let actual: Vec<_> = properties[0]
            .free_motion
            .into_iter()
            .chain(accumulators[0].linear)
            .chain(accumulators[0].angular)
            .map(f32::to_bits)
            .collect();
        assert_eq!(actual.as_slice(), case.result_bits, "registration case {i}");
    }
    let accumulator = |v: [f32; 6]| BodyAccumulator {
        linear: v[0..3].try_into().unwrap(),
        angular: v[3..6].try_into().unwrap(),
    };
    for (i, case) in references.motions.iter().enumerate() {
        let step = StepBodies::new(case.dt).unwrap();
        let result = step.motion_terms(
            &case.sample.input(),
            accumulator(case.correction),
            accumulator(case.split),
        );
        if let Some(expected) = case.result_bits {
            let result = result.unwrap();
            let actual: Vec<_> = result
                .linear_velocity
                .into_iter()
                .chain(result.angular_velocity)
                .chain(result.pose_linear_velocity)
                .chain(result.pose_angular_velocity)
                .chain(result.center_candidate)
                .map(f32::to_bits)
                .collect();
            assert_eq!(actual.as_slice(), expected, "motion case {i}");
        } else {
            assert_eq!(
                result,
                Err(Error::NativeMotionLimit),
                "motion guard case {i}"
            );
        }
    }
    eprintln!(
        "Validated {} registrations and {} motion predictions with supplied torque response",
        references.registrations.len(),
        references.motions.len()
    );
}
