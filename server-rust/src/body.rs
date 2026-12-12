//! Native registration arithmetic and pre-orientation motion terms.
//! The orientation module supplies reviewed-profile torque and frame candidates.
//! The native world scheduler remains external; no authoritative pose is committed.
use crate::solver::{BodyAccumulator, Error, prepare::BodyProperties};
use std::collections::BTreeMap;

pub mod lifecycle;

#[derive(Clone, Debug)]
pub struct BodyInput {
    pub center: [f32; 3],
    pub inverse_mass: f32,
    pub inverse_inertia: [[f32; 3]; 3],
    pub linear_velocity: [f32; 3],
    pub angular_velocity: [f32; 3],
    pub force: [f32; 3],
    /// Required output of the native torque/inverse-inertia transform. This
    /// value can be supplied by orientation::FrameState::body_input.
    pub torque_response: [f32; 3],
}

#[derive(Clone, Debug, PartialEq)]
pub struct MotionTerms {
    pub linear_velocity: [f32; 3],
    pub angular_velocity: [f32; 3],
    pub pose_linear_velocity: [f32; 3],
    pub pose_angular_velocity: [f32; 3],
    /// Native translation proposal before orientation/transform acceptance.
    pub center_candidate: [f32; 3],
}

impl BodyInput {
    fn validate(&self) -> Result<(), Error> {
        if self
            .center
            .into_iter()
            .chain([self.inverse_mass])
            .chain(self.inverse_inertia.into_iter().flatten())
            .chain(self.linear_velocity)
            .chain(self.angular_velocity)
            .chain(self.force)
            .chain(self.torque_response)
            .all(f32::is_finite)
        {
            Ok(())
        } else {
            Err(Error::NonFiniteInput)
        }
    }

    fn free_motion(&self, inverse_dt: f32) -> Result<[f32; 6], Error> {
        self.validate()?;
        let values = std::array::from_fn(|i| {
            if i < 3 {
                (self.force[i] * self.inverse_mass) + (self.linear_velocity[i] * inverse_dt)
            } else {
                (self.angular_velocity[i - 3] * inverse_dt) + self.torque_response[i - 3]
            }
        });
        if values.into_iter().all(f32::is_finite) {
            Ok(values)
        } else {
            Err(Error::UndefinedResult)
        }
    }
}

/// One step's registration owner. Duplicate IDs preserve the first registration
/// and any accumulated corrections. A new step starts with fresh IDs/buffers;
/// cross-frame constraint-impulse ownership is separate.
pub struct StepBodies {
    dt: f32,
    inverse_dt: f32,
    indices: BTreeMap<u64, usize>,
    properties: Vec<BodyProperties>,
    accumulators: Vec<BodyAccumulator>,
}

impl StepBodies {
    /// dt must already be selected by the caller. Native minimum-step clamping
    /// and phase/iteration policy are not implemented here.
    pub fn new(dt: f32) -> Result<Self, Error> {
        if !dt.is_finite() || dt <= 0. {
            return Err(Error::InvalidTimeStep);
        }
        let inverse_dt = 1. / dt;
        if !inverse_dt.is_finite() {
            return Err(Error::InvalidTimeStep);
        }
        Ok(Self {
            dt,
            inverse_dt,
            indices: BTreeMap::new(),
            properties: Vec::new(),
            accumulators: Vec::new(),
        })
    }

    /// 0x00f711a0: compute the registered free-motion snapshot and clear the
    /// main correction buffer exactly once for this body's step identity.
    pub fn register(&mut self, id: u64, input: &BodyInput) -> Result<usize, Error> {
        if let Some(&index) = self.indices.get(&id) {
            return Ok(index);
        }
        let free_motion = input.free_motion(self.inverse_dt)?;
        let index = self.properties.len();
        self.properties.push(BodyProperties {
            center: input.center,
            inverse_mass: input.inverse_mass,
            inverse_inertia: input.inverse_inertia,
            free_motion,
        });
        self.accumulators.push(BodyAccumulator {
            linear: [0.; 3],
            angular: [0.; 3],
        });
        self.indices.insert(id, index);
        Ok(index)
    }

    pub fn buffers_mut(&mut self) -> (&[BodyProperties], &mut [BodyAccumulator]) {
        (&self.properties, &mut self.accumulators)
    }

    /// Rotation/inertia candidate after motion_terms, using the reviewed math
    /// profile. Full world pose acceptance and body-flag handling remain external.
    pub fn frame_candidate(
        &self,
        frame: &crate::orientation::FrameState,
        motion: &MotionTerms,
    ) -> Result<crate::orientation::FrameState, Error> {
        frame.advance(
            motion.pose_angular_velocity,
            motion.center_candidate,
            self.dt,
        )
    }

    /// Reviewed arithmetic within 0x00f70040..0x00f703c5, given an already
    /// transformed torque response. Pure prediction: does not commit pose,
    /// rotate inertia, reset force buffers or implement native orientation.
    pub fn motion_terms(
        &self,
        input: &BodyInput,
        correction: BodyAccumulator,
        split: BodyAccumulator,
    ) -> Result<MotionTerms, Error> {
        input.validate()?;
        if !correction
            .linear
            .into_iter()
            .chain(correction.angular)
            .chain(split.linear)
            .chain(split.angular)
            .all(f32::is_finite)
        {
            return Err(Error::NonFiniteInput);
        }
        let mass_dt = input.inverse_mass * self.dt;
        let linear_velocity: [f32; 3] = std::array::from_fn(|i| {
            ((input.force[i] * mass_dt) + input.linear_velocity[i])
                + (correction.linear[i] * self.dt)
        });
        let angular_velocity: [f32; 3] = std::array::from_fn(|i| {
            ((input.torque_response[i] * self.dt) + input.angular_velocity[i])
                + (correction.angular[i] * self.dt)
        });
        let pose_linear_velocity: [f32; 3] =
            std::array::from_fn(|i| (split.linear[i] * self.dt) + linear_velocity[i]);
        let pose_angular_velocity: [f32; 3] =
            std::array::from_fn(|i| angular_velocity[i] + (split.angular[i] * self.dt));
        if !linear_velocity
            .into_iter()
            .chain(angular_velocity)
            .chain(pose_linear_velocity)
            .chain(pose_angular_velocity)
            .all(f32::is_finite)
        {
            return Err(Error::UndefinedResult);
        }
        let square = |v: [f32; 3]| ((v[0] * v[0]) + (v[1] * v[1])) + (v[2] * v[2]);
        // Exact #1513 guard constants at 0x0151e588 / 0x014bf328.
        if square(pose_linear_velocity) >= 1e10_f32
            || square(pose_angular_velocity).sqrt() >= 10_000.
        {
            return Err(Error::NativeMotionLimit);
        }
        let center_candidate =
            std::array::from_fn(|i| (self.dt * pose_linear_velocity[i]) + input.center[i]);
        if !center_candidate.into_iter().all(f32::is_finite) {
            return Err(Error::UndefinedResult);
        }
        Ok(MotionTerms {
            linear_velocity,
            angular_velocity,
            pose_linear_velocity,
            pose_angular_velocity,
            center_candidate,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn sample() -> BodyInput {
        BodyInput {
            center: [0.; 3],
            inverse_mass: 1.,
            inverse_inertia: [[1., 0., 0.], [0., 1., 0.], [0., 0., 1.]],
            linear_velocity: [0.; 3],
            angular_velocity: [0.; 3],
            force: [0.; 3],
            torque_response: [0.; 3],
        }
    }
    fn zero() -> BodyAccumulator {
        BodyAccumulator {
            linear: [0.; 3],
            angular: [0.; 3],
        }
    }

    #[test]
    fn registration_freezes_the_first_snapshot_without_clearing_existing_corrections() {
        let mut input = sample();
        input.inverse_mass = 0.5;
        input.linear_velocity = [1.; 3];
        input.force = [2.; 3];
        input.angular_velocity = [2.; 3];
        input.torque_response = [3.; 3];
        let mut step = StepBodies::new(0.25).unwrap();
        assert_eq!(step.register(7, &input), Ok(0));
        let (properties, accumulators) = step.buffers_mut();
        assert_eq!(properties[0].free_motion, [5., 5., 5., 11., 11., 11.]);
        assert_eq!(accumulators[0], zero());
        accumulators[0].linear[1] = 9.;
        input.force = [f32::NAN; 3];
        assert_eq!(step.register(7, &input), Ok(0));
        let (properties, accumulators) = step.buffers_mut();
        assert_eq!(properties[0].free_motion, [5., 5., 5., 11., 11., 11.]);
        assert_eq!(accumulators[0].linear[1], 9.);
        assert_eq!(
            StepBodies::new(0.25).unwrap().register(7, &input),
            Err(Error::NonFiniteInput)
        );
    }

    #[test]
    fn split_corrections_drive_pose_terms_without_changing_physical_velocity() {
        let mut input = sample();
        input.center = [3.; 3];
        input.inverse_mass = 0.5;
        input.force = [2.; 3];
        input.linear_velocity = [1.; 3];
        input.angular_velocity = [1.; 3];
        input.torque_response = [2.; 3];
        let motion = StepBodies::new(0.5)
            .unwrap()
            .motion_terms(
                &input,
                BodyAccumulator {
                    linear: [2.; 3],
                    angular: [3.; 3],
                },
                BodyAccumulator {
                    linear: [4.; 3],
                    angular: [4.; 3],
                },
            )
            .unwrap();
        assert_eq!(motion.linear_velocity, [2.5; 3]);
        assert_eq!(motion.angular_velocity, [3.5; 3]);
        assert_eq!(motion.pose_linear_velocity, [4.5; 3]);
        assert_eq!(motion.pose_angular_velocity, [5.5; 3]);
        assert_eq!(motion.center_candidate, [5.25; 3]);
        assert_eq!(input.center, [3.; 3]);
    }

    #[test]
    fn native_motion_guards_use_pose_driving_terms_and_reject_the_exact_limit() {
        let step = StepBodies::new(1.).unwrap();
        let mut input = sample();
        input.linear_velocity[0] = 100_000.;
        assert_eq!(
            step.motion_terms(&input, zero(), zero()),
            Err(Error::NativeMotionLimit)
        );
        input.linear_velocity[0] = 99_999.;
        assert!(step.motion_terms(&input, zero(), zero()).is_ok());
        input.linear_velocity = [0.; 3];
        assert_eq!(
            step.motion_terms(
                &input,
                zero(),
                BodyAccumulator {
                    linear: [0.; 3],
                    angular: [10_000., 0., 0.]
                }
            ),
            Err(Error::NativeMotionLimit)
        );
    }

    #[test]
    fn invalid_time_or_body_data_does_not_add_a_partial_registration() {
        for dt in [0., -0., -1., f32::NAN, f32::INFINITY, f32::from_bits(1)] {
            assert!(matches!(StepBodies::new(dt), Err(Error::InvalidTimeStep)));
        }
        let mut step = StepBodies::new(0.1).unwrap();
        let mut input = sample();
        input.torque_response[1] = f32::NAN;
        assert_eq!(step.register(1, &input), Err(Error::NonFiniteInput));
        assert_eq!(step.register(2, &sample()), Ok(0));
        assert_eq!(
            step.motion_terms(&input, zero(), zero()),
            Err(Error::NonFiniteInput)
        );
    }

    #[test]
    #[cfg(target_arch = "x86_64")]
    fn registration_preparation_sweep_and_motion_share_the_native_time_scale() {
        use crate::solver::{
            Limits,
            prepare::{Constraint, Correction},
        };
        let mut a = sample();
        a.linear_velocity[1] = -2.;
        let b = sample();
        let mut step = StepBodies::new(0.5).unwrap();
        let ia = step.register(10, &a).unwrap();
        let ib = step.register(20, &b).unwrap();
        let (properties, accumulators) = step.buffers_mut();
        let mut row = Constraint {
            body_a: ia,
            body_b: ib,
            axis: [0., 1., 0.],
            anchor_a: [0.; 3],
            anchor_b: [0.; 3],
            inverse_dt: 2.,
            softness: 0.,
            cached_impulse: 0.,
            correction: Correction::None,
            limits: Limits::Unbounded,
        }
        .prepare(properties, accumulators)
        .unwrap();
        row.solve(accumulators).unwrap();
        let ca = accumulators[ia];
        let cb = accumulators[ib];
        let ma = step.motion_terms(&a, ca, zero()).unwrap();
        let mb = step.motion_terms(&b, cb, zero()).unwrap();
        assert!(ma.linear_velocity[1] > -2. && ma.linear_velocity[1] < 0.);
        assert!(mb.linear_velocity[1] < 0.);
        assert_eq!(ma.linear_velocity[1] + mb.linear_velocity[1], -2.);
        assert_eq!(ma.center_candidate[1] + mb.center_candidate[1], -1.);
    }
}
