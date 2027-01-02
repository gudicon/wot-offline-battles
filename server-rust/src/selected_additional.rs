//! Concrete final SwayCompensator owner, after accepted primary substeps.
use crate::{
    additional_pose,
    additional_rows::{self, Plane},
    body::lifecycle::RigidBody,
    machine::{self, WHEEL_COUNT},
    selected_parent::Additional,
    simulation::{Constraint, StepReport},
    solver::{
        cache,
        owner::{BodyRole, PhaseInput},
        passes::PassSettings,
    },
    suspension::SpringMount,
};

#[derive(Clone, Copy, Debug, serde::Deserialize, serde::Serialize)]
pub struct Eligibility {
    /// Native entity +b8 and +38 respectively; either suppresses this phase.
    pub flag_b8: bool,
    pub flag_38: bool,
}

#[derive(Clone, Debug)]
pub struct State {
    pub settings: additional_rows::Settings,
    pub mounts: [SpringMount; WHEEL_COUNT],
    pub eligibility: Eligibility,
    pub zero_vector: [f32; 3],
    /// Native +2f0,+2fc,+308,+314,+320,+32c followed by ten +338 records.
    pub caches: [f32; 16],
    helper_body: usize,
    planes: [Option<Plane>; WHEEL_COUNT],
    observed: usize,
    pending: Option<[Option<usize>; 16]>,
}

impl State {
    pub fn new(
        helper_body: usize,
        settings: additional_rows::Settings,
        mounts: [SpringMount; WHEEL_COUNT],
        eligibility: Eligibility,
        zero_vector: [f32; 3],
        caches: [f32; 16],
    ) -> Result<Self, machine::Error> {
        if helper_body <= WHEEL_COUNT {
            return Err(machine::Error::InvalidLayout);
        }
        if !zero_vector.into_iter().chain(caches).all(f32::is_finite) {
            return Err(crate::solver::Error::NonFiniteInput.into());
        }
        Ok(Self {
            settings,
            mounts,
            eligibility,
            zero_vector,
            caches,
            helper_body,
            planes: [None; WHEEL_COUNT],
            observed: 0,
            pending: None,
        })
    }
    pub fn helper_index(&self) -> usize {
        self.helper_body
    }
}

impl Additional for State {
    fn observe(&mut self, wheel: usize, plane: Option<Plane>) -> Result<(), machine::Error> {
        if wheel == 0 && self.observed == WHEEL_COUNT {
            self.observed = 0;
        }
        if wheel != self.observed || wheel >= WHEEL_COUNT || self.pending.is_some() {
            return Err(machine::Error::InvalidLayout);
        }
        self.planes[wheel] = plane;
        self.observed += 1;
        Ok(())
    }

    fn prepare(
        &mut self,
        bodies: &mut [RigidBody],
        settings: PassSettings,
    ) -> Result<Option<PhaseInput>, machine::Error> {
        if self.pending.is_some() {
            return Err(machine::Error::InvalidLayout);
        }
        if self.eligibility.flag_b8 || self.eligibility.flag_38 {
            return Ok(None);
        }
        if self.observed != WHEEL_COUNT {
            return Err(machine::Error::InvalidLayout);
        }
        let core = bodies.first().ok_or(machine::Error::InvalidLayout)?;
        let mut helper = bodies
            .get(self.helper_body)
            .ok_or(machine::Error::InvalidLayout)?
            .clone();
        additional_pose::prepare(core, &mut helper, self.zero_vector)?;
        let mut constraints = Vec::with_capacity(16);
        let mut handles = [None; 16];
        for (slot, row) in additional_rows::angular(
            self.helper_body,
            core,
            &helper,
            self.settings,
            self.caches[..3].try_into().unwrap(),
            settings,
        )? {
            handles[slot] = Some(constraints.len());
            constraints.push(row);
        }
        for wheel in 0..WHEEL_COUNT {
            let row = additional_rows::spring(
                self.helper_body,
                core,
                &helper,
                additional_rows::Wheel {
                    center: bodies[wheel + 1].frame.center,
                    mount: self.mounts[wheel],
                    plane: self.planes[wheel],
                    cache: self.caches[6 + wheel],
                },
                self.settings,
                settings,
            )?;
            handles[6 + wheel] = Some(constraints.len());
            constraints.push(Constraint::Surface(row));
        }
        for (axis, row) in additional_rows::translation(
            self.helper_body,
            &helper,
            self.caches[3..6].try_into().unwrap(),
            settings,
        )
        .into_iter()
        .enumerate()
        {
            handles[3 + axis] = Some(constraints.len());
            constraints.push(row);
        }
        let mut roles = vec![BodyRole::Unchanged; bodies.len()];
        roles[self.helper_body] = BodyRole::AdditionalHelper;
        bodies[self.helper_body] = helper;
        self.pending = Some(handles);
        Ok(Some(PhaseInput {
            constraints,
            roles,
            callbacks: None,
        }))
    }

    fn accept(
        &mut self,
        bodies: &mut [RigidBody],
        input: &PhaseInput,
        report: &StepReport,
    ) -> Result<(), machine::Error> {
        let handles = self.pending.ok_or(machine::Error::InvalidLayout)?;
        if input.constraints.len() != report.rows.len()
            || input.roles.len() != bodies.len()
            || input.roles.get(self.helper_body) != Some(&BodyRole::AdditionalHelper)
        {
            return Err(machine::Error::InvalidLayout);
        }
        let mut caches = [0.; 16];
        for (slot, handle) in handles.into_iter().enumerate() {
            caches[slot] = cache::publish(&report.rows, handle)?;
        }
        bodies
            .get_mut(self.helper_body)
            .ok_or(machine::Error::InvalidLayout)?
            .buffers
            .clear_forces_and_main();
        self.caches = caches;
        self.pending = None;
        self.observed = 0;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fixture() -> (State, Vec<RigidBody>) {
        let identity = [[1., 0., 0.], [0., 1., 0.], [0., 0., 1.]];
        let body = RigidBody::new(
            crate::orientation::FrameState {
                basis: identity,
                center: [0.; 3],
                local_inverse_inertia: identity,
                normalization_count: 7,
            },
            1.,
            [0.; 3],
            [0.; 3],
            true,
        )
        .unwrap();
        let mount = SpringMount {
            local_mount: [0.; 3],
            reference_axis: 0.,
            axis_factor: 1.,
            penetration: 0.1,
            clearance: 0.4,
            radius: 0.3,
            rest_compression: 0.2,
            spring: crate::spring::Spring {
                stiffness0: 100.,
                stiffness1: 40.,
                factor: 1.,
            },
            damping: 20.,
        };
        let mut state = State::new(
            12,
            additional_rows::Settings {
                collision_extend: 0.2,
                stiffness0: 1.,
                stiffness1: 1.,
                damping: 1.,
                max_pitch: 0.1,
                max_roll: 0.,
                restitution: 0.8,
            },
            [mount; 10],
            Eligibility {
                flag_b8: false,
                flag_38: false,
            },
            [0.; 3],
            [0.25; 16],
        )
        .unwrap();
        for wheel in 0..10 {
            state.observe(wheel, None).unwrap();
        }
        (state, vec![body; 13])
    }

    #[test]
    fn fresh_rows_clear_absent_caches_and_accept_once() {
        let (mut state, mut bodies) = fixture();
        let settings = PassSettings::from_owner(0.01, 0, 2).unwrap();
        let input = state.prepare(&mut bodies, settings).unwrap().unwrap();
        assert_eq!(input.constraints.len(), 14);
        assert!(state.prepare(&mut bodies, settings).is_err());
        let before = bodies.clone();
        let mut integration = vec![crate::simulation::Integration::Unchanged; bodies.len()];
        integration[12] = crate::simulation::Integration::Rigid { dt: settings.dt() };
        let report = crate::simulation::advance_with_integrations(
            &mut bodies,
            &integration,
            &input.constraints,
            settings,
            None,
            10000,
        )
        .unwrap();
        assert_eq!(bodies[..12], before[..12]);
        let saved = bodies.clone();
        let caches = state.caches;
        let mut invalid = report.clone();
        invalid.rows.pop();
        assert!(state.accept(&mut bodies, &input, &invalid).is_err());
        assert_eq!(bodies, saved);
        assert_eq!(state.caches, caches);
        state.accept(&mut bodies, &input, &report).unwrap();
        assert_eq!(state.caches[1..3], [0.; 2]);
        assert!(state.accept(&mut bodies, &input, &report).is_err());
        assert!(state.prepare(&mut bodies, settings).is_err());
    }

    #[test]
    fn final_wheel_failure_preserves_pose_history_and_pending_state() {
        let (mut state, mut bodies) = fixture();
        bodies[0].frame.center = [1., 2., 3.];
        state.mounts[9].damping = f32::NAN;
        let saved = bodies.clone();
        let caches = state.caches;
        assert!(
            state
                .prepare(&mut bodies, PassSettings::from_owner(0.01, 0, 2).unwrap())
                .is_err()
        );
        assert_eq!(bodies, saved);
        assert_eq!(state.caches, caches);
        assert!(state.pending.is_none());
    }
}
