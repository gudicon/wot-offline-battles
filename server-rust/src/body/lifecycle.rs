//! Reviewed rigid-body state transitions, separate from native world scheduling.
use super::{MotionTerms, StepBodies};
use crate::orientation::{FrameState, Mat3};
use crate::solver::{BodyAccumulator, Error};

const ZERO: BodyAccumulator = BodyAccumulator {
    linear: [0.; 3],
    angular: [0.; 3],
};

#[derive(Clone, Debug, PartialEq)]
pub struct ForceBuffers {
    pub force: [f32; 3],
    pub torque: [f32; 3],
    pub main: BodyAccumulator,
    pub split: BodyAccumulator,
}

impl Default for ForceBuffers {
    fn default() -> Self {
        Self {
            force: [0.; 3],
            torque: [0.; 3],
            main: ZERO,
            split: ZERO,
        }
    }
}

impl ForceBuffers {
    /// 0x00f4e330 clears +0xc8..+0xf4, leaving split +0xf8..+0x10c intact.
    /// The external phase owner chooses when to call this; integration does not.
    pub fn clear_forces_and_main(&mut self) {
        self.force = [0.; 3];
        self.torque = [0.; 3];
        self.main = ZERO;
    }
}

/// Only these fields are recorded by native 0x00f70780. In particular the
/// normalization counter, local tensor, forces and selected dt are not saved.
#[derive(Clone, Debug, PartialEq)]
pub struct MotionSnapshot {
    pub basis: Mat3,
    pub center: [f32; 3],
    pub linear_velocity: [f32; 3],
    pub angular_velocity: [f32; 3],
}

#[derive(Clone, Debug, PartialEq)]
pub struct BodyHistory {
    entries: [MotionSnapshot; 3],
    next: usize,
}

impl BodyHistory {
    pub fn entries(&self) -> &[MotionSnapshot; 3] {
        &self.entries
    }
    pub fn next_slot(&self) -> usize {
        self.next
    }
    fn save(&mut self, snapshot: MotionSnapshot) {
        self.entries[self.next] = snapshot;
        self.next = (self.next + 1) % 3;
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct RigidBody {
    pub frame: FrameState,
    pub inverse_mass: f32,
    pub linear_velocity: [f32; 3],
    pub angular_velocity: [f32; 3],
    pub buffers: ForceBuffers,
    history: Option<BodyHistory>,
    last_dt: Option<f32>,
}

impl RigidBody {
    /// f91170 -> f6fb90/f6fbf0: copy current core physical state, reseed all
    /// history poses from its current frame, retain its ring/dt/counter and
    /// split buffer, clear forces/main, then zero all current/saved velocities.
    pub fn additional_from_core(core: &Self, zero_vector: [f32; 3]) -> Result<Self, Error> {
        core.frame.body_input(
            core.inverse_mass,
            zero_vector,
            zero_vector,
            [0.; 3],
            [0.; 3],
        )?;
        let mut helper = core.clone();
        helper.buffers.clear_forces_and_main();
        helper.linear_velocity = zero_vector;
        helper.angular_velocity = zero_vector;
        let snapshot = helper.snapshot();
        if let Some(history) = &mut helper.history {
            history.entries = std::array::from_fn(|_| snapshot.clone());
        }
        Ok(helper)
    }

    /// Explicit caller-supplied body properties. Recording seeds all three
    /// slots with the initial motion state, as the reviewed constructor does.
    pub fn new(
        frame: FrameState,
        inverse_mass: f32,
        linear_velocity: [f32; 3],
        angular_velocity: [f32; 3],
        record_history: bool,
    ) -> Result<Self, Error> {
        frame.body_input(
            inverse_mass,
            linear_velocity,
            angular_velocity,
            [0.; 3],
            [0.; 3],
        )?;
        let mut body = Self {
            frame,
            inverse_mass,
            linear_velocity,
            angular_velocity,
            buffers: ForceBuffers::default(),
            history: None,
            last_dt: None,
        };
        if record_history {
            let snapshot = body.snapshot();
            body.history = Some(BodyHistory {
                entries: std::array::from_fn(|_| snapshot.clone()),
                next: 0,
            });
        }
        Ok(body)
    }

    fn snapshot(&self) -> MotionSnapshot {
        MotionSnapshot {
            basis: self.frame.basis,
            center: self.frame.center,
            linear_velocity: self.linear_velocity,
            angular_velocity: self.angular_velocity,
        }
    }

    pub fn history(&self) -> Option<&BodyHistory> {
        self.history.as_ref()
    }
    pub fn last_dt(&self) -> Option<f32> {
        self.last_dt
    }

    /// Replace physical angular velocity and the three recorded angular lanes.
    /// Motor setter 0xf560d0 uses this without changing saved frames, linear
    /// motion, ring position, buffers or the selected integration timestep.
    pub fn set_angular_velocity_with_history(&mut self, value: [f32; 3]) -> Result<(), Error> {
        if !value.into_iter().all(f32::is_finite) {
            return Err(Error::NonFiniteInput);
        }
        self.angular_velocity = value;
        if let Some(history) = &mut self.history {
            for snapshot in &mut history.entries {
                snapshot.angular_velocity = value;
            }
        }
        Ok(())
    }

    /// f80870 replaces the frame and all saved frame lanes, clearing +0x1c0
    /// (last dt, NOT normalization count). The additional-body prefix also
    /// replaces every saved linear/angular lane. Ring position/buffers survive.
    pub fn reset_motion_with_history(
        &mut self,
        basis: Mat3,
        center: [f32; 3],
        linear: [f32; 3],
        angular: [f32; 3],
    ) -> Result<(), Error> {
        if !linear
            .into_iter()
            .chain(angular)
            .chain(center)
            .all(f32::is_finite)
        {
            return Err(Error::NonFiniteInput);
        }
        let mut frame = self.frame.clone();
        frame.basis = basis;
        frame.center = center;
        frame.world_inverse_inertia()?;
        self.frame = frame;
        self.linear_velocity = linear;
        self.angular_velocity = angular;
        self.last_dt = None;
        if let Some(history) = &mut self.history {
            for snapshot in &mut history.entries {
                snapshot.basis = basis;
                snapshot.center = center;
                snapshot.linear_velocity = linear;
                snapshot.angular_velocity = angular;
            }
        }
        Ok(())
    }

    /// Compose registration-compatible inputs, motion, orientation and tensor
    /// acceptance. Successful native steps save the old physical motion and
    /// clear only split corrections. Forces and main corrections persist.
    /// Unlike the native extreme-motion reset branch, any Rust failure leaves
    /// the entire body/history unchanged and reports the local error.
    pub fn advance(&mut self, dt: f32) -> Result<MotionTerms, Error> {
        let step = StepBodies::new(dt)?;
        let input = self.frame.body_input(
            self.inverse_mass,
            self.linear_velocity,
            self.angular_velocity,
            self.buffers.force,
            self.buffers.torque,
        )?;
        let motion = step.motion_terms(&input, self.buffers.main, self.buffers.split)?;
        let frame = step.frame_candidate(&self.frame, &motion)?;
        frame.world_inverse_inertia()?;
        let snapshot = self.snapshot();
        if let Some(history) = &mut self.history {
            history.save(snapshot);
        }
        self.frame = frame;
        self.linear_velocity = motion.linear_velocity;
        self.angular_velocity = motion.angular_velocity;
        self.buffers.split = ZERO;
        self.last_dt = Some(dt);
        Ok(motion)
    }

    /// 0x00f70670 clamps the request to three slots, restores only recorded
    /// motion and sets next_slot to the selected slot plus one (modulo three).
    /// Zero or disabled history is a no-op. This is not whole-world rollback.
    pub fn rewind(&mut self, steps: u32) -> Result<bool, Error> {
        let Some(history) = &self.history else {
            return Ok(false);
        };
        if steps == 0 {
            return Ok(false);
        }
        let slot = (history.next + 3 - steps.min(3) as usize) % 3;
        let saved = &history.entries[slot];
        let frame = FrameState {
            basis: saved.basis,
            center: saved.center,
            ..self.frame.clone()
        };
        frame.world_inverse_inertia()?;
        self.frame = frame;
        self.linear_velocity = saved.linear_velocity;
        self.angular_velocity = saved.angular_velocity;
        self.history.as_mut().unwrap().next = (slot + 1) % 3;
        Ok(true)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn body(record: bool) -> RigidBody {
        let identity = [[1., 0., 0.], [0., 1., 0.], [0., 0., 1.]];
        RigidBody::new(
            FrameState {
                basis: identity,
                center: [0.; 3],
                local_inverse_inertia: identity,
                normalization_count: 100,
            },
            1.,
            [0.; 3],
            [0.; 3],
            record,
        )
        .unwrap()
    }

    #[test]
    fn additional_copy_preserves_core_ring_dt_split_and_reseeds_motion() {
        let mut core = body(true);
        core.linear_velocity = [1., 2., 3.];
        core.angular_velocity = [0.1, 0.2, 0.3];
        core.advance(0.01).unwrap();
        core.buffers.force = [1., 2., 3.];
        core.buffers.main.angular = [2.; 3];
        core.buffers.split.linear = [4.; 3];
        let saved = core.clone();
        let helper = RigidBody::additional_from_core(&core, [0.; 3]).unwrap();
        assert_eq!(core, saved);
        assert_eq!(helper.frame, core.frame);
        assert_eq!(helper.inverse_mass, core.inverse_mass);
        assert_eq!(helper.last_dt(), core.last_dt());
        assert_eq!(helper.history().unwrap().next_slot(), 1);
        assert_eq!(helper.buffers.split, core.buffers.split);
        assert_eq!(helper.buffers.force, [0.; 3]);
        assert_eq!(helper.buffers.main, ZERO);
        assert_eq!(helper.linear_velocity, [0.; 3]);
        assert_eq!(helper.angular_velocity, [0.; 3]);
        assert!(
            helper
                .history()
                .unwrap()
                .entries()
                .iter()
                .all(|s| s.basis == core.frame.basis
                    && s.center == core.frame.center
                    && s.linear_velocity == [0.; 3]
                    && s.angular_velocity == [0.; 3])
        );
    }

    #[test]
    fn reset_motion_preserves_ring_counter_tensor_and_buffers_transactionally() {
        let mut body = body(true);
        body.advance(0.01).unwrap();
        body.buffers.force = [1., 2., 3.];
        body.buffers.split.angular = [4., 5., 6.];
        let before = body.clone();
        let mut invalid = body.frame.basis;
        invalid[0][0] = f32::NAN;
        assert!(
            body.reset_motion_with_history(invalid, [2.; 3], [3.; 3], [4.; 3])
                .is_err()
        );
        assert_eq!(body, before);
        body.reset_motion_with_history(body.frame.basis, [2.; 3], [3.; 3], [4.; 3])
            .unwrap();
        assert_eq!(body.last_dt(), None);
        assert_eq!(body.history().unwrap().next_slot(), 1);
        assert_eq!(
            body.frame.normalization_count,
            before.frame.normalization_count
        );
        assert_eq!(
            body.frame.local_inverse_inertia,
            before.frame.local_inverse_inertia
        );
        assert_eq!(body.buffers, before.buffers);
        assert!(
            body.history()
                .unwrap()
                .entries()
                .iter()
                .all(|s| s.center == [2.; 3]
                    && s.linear_velocity == [3.; 3]
                    && s.angular_velocity == [4.; 3])
        );
    }

    #[test]
    fn successful_steps_preserve_external_forces_and_main_corrections() {
        let mut body = body(true);
        body.buffers.force[0] = 2.;
        body.buffers.main.linear[0] = 1.;
        body.advance(1.).unwrap();
        assert_eq!(body.linear_velocity, [3., 0., 0.]);
        assert_eq!(body.frame.center, [3., 0., 0.]);
        body.advance(1.).unwrap();
        assert_eq!(body.linear_velocity, [6., 0., 0.]);
        assert_eq!(body.frame.center, [9., 0., 0.]);
        assert_eq!(body.buffers.force[0], 2.);
        assert_eq!(body.buffers.main.linear[0], 1.);
        body.buffers.clear_forces_and_main();
        body.advance(1.).unwrap();
        assert_eq!(body.linear_velocity[0], 6.);
        assert_eq!(body.frame.center[0], 15.);
    }

    #[test]
    fn force_clear_retains_split_and_success_consumes_it_once() {
        let mut body = body(true);
        body.buffers.force = [f32::NAN; 3];
        body.buffers.torque = [f32::INFINITY; 3];
        body.buffers.main = BodyAccumulator {
            linear: [2.; 3],
            angular: [3.; 3],
        };
        body.buffers.split.linear = [2., 0., 0.];
        let split = body.buffers.split;
        body.buffers.clear_forces_and_main();
        assert_eq!(body.buffers.split, split);
        assert_eq!(body.buffers.main, ZERO);
        let motion = body.advance(0.5).unwrap();
        assert_eq!(motion.linear_velocity, [0.; 3]);
        assert_eq!(motion.pose_linear_velocity, [1., 0., 0.]);
        assert_eq!(body.frame.center, [0.5, 0., 0.]);
        assert_eq!(body.buffers.split, ZERO);
        body.advance(0.5).unwrap();
        assert_eq!(body.frame.center, [0.5, 0., 0.]);
    }

    #[test]
    fn history_records_physical_motion_and_rewind_keeps_unsaved_fields() {
        let mut body = body(true);
        body.buffers.force[0] = 1.;
        body.buffers.split.linear[0] = 2.;
        body.advance(1.).unwrap();
        body.advance(0.5).unwrap();
        assert_eq!(body.history().unwrap().next_slot(), 2);
        let count = body.frame.normalization_count;
        let buffers = body.buffers.clone();
        body.frame.local_inverse_inertia[0][0] = 2.;
        assert_eq!(body.rewind(1), Ok(true));
        assert_eq!(body.frame.center, [3., 0., 0.]);
        assert_eq!(body.linear_velocity, [1., 0., 0.]);
        assert_eq!(body.frame.normalization_count, count);
        assert_eq!(body.frame.local_inverse_inertia[0][0], 2.);
        assert_eq!(body.last_dt(), Some(0.5));
        assert_eq!(body.buffers, buffers);
        assert_eq!(body.history().unwrap().next_slot(), 2);
        let unchanged = body.clone();
        assert_eq!(body.rewind(0), Ok(false));
        assert_eq!(body, unchanged);
    }

    #[test]
    fn rewind_uses_three_slot_clamp_and_selected_slot_successor() {
        let mut body = body(true);
        body.linear_velocity[0] = 1.;
        for _ in 0..5 {
            body.advance(1.).unwrap();
        }
        assert_eq!(body.frame.center[0], 5.);
        assert_eq!(body.history().unwrap().next_slot(), 2);
        assert_eq!(body.rewind(u32::MAX), Ok(true));
        assert_eq!(body.frame.center[0], 2.);
        assert_eq!(body.history().unwrap().next_slot(), 0);
        body.advance(1.).unwrap();
        assert_eq!(body.frame.center[0], 3.);
        assert_eq!(body.history().unwrap().next_slot(), 1);
        assert_eq!(body.rewind(2), Ok(true));
        assert_eq!(body.frame.center[0], 2.);
        assert_eq!(body.history().unwrap().next_slot(), 0);
    }

    #[test]
    fn disabled_history_skips_recording_and_rewind() {
        let mut body = body(false);
        body.advance(1.).unwrap();
        let unchanged = body.clone();
        assert_eq!(body.rewind(3), Ok(false));
        assert_eq!(body, unchanged);
        assert!(body.history().is_none());
    }

    #[test]
    fn invalid_step_and_motion_limit_preserve_body_buffers_and_history() {
        let mut body = body(true);
        body.advance(1.).unwrap();
        let unchanged = body.clone();
        assert_eq!(body.advance(0.), Err(Error::InvalidTimeStep));
        assert_eq!(body, unchanged);
        body.buffers.force[0] = 100_000.;
        body.buffers.split.linear[1] = 1.;
        let unchanged = body.clone();
        assert_eq!(body.advance(1.), Err(Error::NativeMotionLimit));
        assert_eq!(body, unchanged);
        body.buffers.force[0] = f32::INFINITY;
        let unchanged = body.clone();
        assert_eq!(body.advance(1.), Err(Error::NonFiniteInput));
        assert_eq!(body, unchanged);
    }
}
