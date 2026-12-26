//! Selected Tank motor owner joined to explicit parent/helper lifecycle work.
//! Parent production is mandatory: absence is never interpreted as no work.
use crate::{
    body::lifecycle::RigidBody,
    machine::{self, Dynamics, Helpers, PrimaryContext, WHEEL_COUNT, WheelContext, WheelWork},
    selected_drive,
    simulation::{Constraint, StepReport},
    solver::{
        callbacks::TrackChassis,
        owner::{OwnerPhase, PhaseInput},
        passes::PassSettings,
    },
    transmission,
};

/// Parent/helper construction has independent resource and eligibility owners.
/// Implementations must stage all state locally; machine::State supplies the
/// whole-frame transaction, including a late additional-phase failure.
pub trait Parent: Clone {
    /// Parent forces/preparation precede Tank motor refresh and control planning.
    fn prepare(
        &mut self,
        context: &mut PrimaryContext<'_>,
        drive: &selected_drive::State,
        input: &selected_drive::Input,
    ) -> Result<(), machine::Error>;
    /// f91831..f91865: helpers see current motor/planner results and follow
    /// motor-limit rows, before chassis/wheel row production.
    fn after_motor(
        &mut self,
        context: &mut PrimaryContext<'_>,
        drive: &selected_drive::State,
        input: &selected_drive::Input,
    ) -> Result<(), machine::Error>;
    fn wheel_rows(&mut self, context: WheelContext<'_>) -> Result<WheelWork, machine::Error>;
    fn helpers(
        &mut self,
        bodies: &mut [RigidBody],
        settings: PassSettings,
        constraints: &mut Vec<Constraint>,
        chassis: &mut TrackChassis,
        drive: &selected_drive::State,
    ) -> Result<Helpers, machine::Error>;
    /// None means positively established absence of eligible additional work.
    fn additional(
        &mut self,
        bodies: &mut [RigidBody],
        settings: PassSettings,
    ) -> Result<Option<PhaseInput>, machine::Error>;
    fn accept(
        &mut self,
        phase: OwnerPhase,
        bodies: &mut [RigidBody],
        input: &PhaseInput,
        report: &StepReport,
    ) -> Result<(), machine::Error>;
}

#[derive(Clone, Debug)]
pub struct SelectedDynamics<P> {
    pub settings: selected_drive::Settings,
    pub input: selected_drive::Input,
    pub drive: selected_drive::State,
    pub parent: P,
    motor_index: usize,
}

/// Production selected owner with both primary helpers and the final body.
pub type Concrete =
    SelectedDynamics<crate::selected_parent::State<crate::selected_additional::State>>;

impl Concrete {
    /// Join explicit effective settings/state. The final helper may never alias
    /// the motor: their integration and cache acceptance have different owners.
    pub fn selected(
        settings: selected_drive::Settings,
        input: selected_drive::Input,
        drive: selected_drive::State,
        parent: crate::selected_parent::State<crate::selected_additional::State>,
        motor_index: usize,
    ) -> Result<Self, machine::Error> {
        if parent.additional.helper_index() == motor_index {
            return Err(machine::Error::InvalidLayout);
        }
        Self::new(settings, input, drive, parent, motor_index)
    }
}

impl<P> SelectedDynamics<P> {
    pub fn new(
        settings: selected_drive::Settings,
        input: selected_drive::Input,
        drive: selected_drive::State,
        parent: P,
        motor_index: usize,
    ) -> Result<Self, machine::Error> {
        if motor_index <= WHEEL_COUNT {
            return Err(machine::Error::InvalidLayout);
        }
        Ok(Self {
            settings,
            input,
            drive,
            parent,
            motor_index,
        })
    }

    pub fn motor_index(&self) -> usize {
        self.motor_index
    }
}

impl<P: Parent> Dynamics for SelectedDynamics<P> {
    fn begin_primary(
        &mut self,
        mut context: PrimaryContext<'_>,
    ) -> Result<transmission::Plan, machine::Error> {
        if context.bodies.len() <= self.motor_index {
            return Err(machine::Error::InvalidLayout);
        }
        self.drive.publish_primary_input(
            &self.settings,
            self.input,
            &mut context.bodies[self.motor_index],
            context.settings.dt(),
        )?;
        self.parent
            .prepare(&mut context, &self.drive, &self.input)?;
        let (before, motor_and_after) = context.bodies.split_at_mut(self.motor_index);
        let plan = self.drive.begin_prepared(
            &self.settings,
            self.input,
            selected_drive::Primary {
                core: &before[machine::CORE_BODY],
                motor_body: &mut motor_and_after[0],
                motor_index: self.motor_index,
                ground_rotation_factor: context.helper_material.record.fields[9],
                settings: context.settings,
                rows: context.constraints,
            },
        )?;
        self.parent
            .after_motor(&mut context, &self.drive, &self.input)?;
        Ok(plan)
    }

    fn wheel_rows(&mut self, context: WheelContext<'_>) -> Result<WheelWork, machine::Error> {
        self.parent.wheel_rows(context)
    }

    fn finish_primary(
        &mut self,
        bodies: &mut [RigidBody],
        settings: PassSettings,
        constraints: &mut Vec<Constraint>,
        chassis: &mut TrackChassis,
    ) -> Result<Helpers, machine::Error> {
        self.parent
            .helpers(bodies, settings, constraints, chassis, &self.drive)
    }

    fn additional(
        &mut self,
        bodies: &mut [RigidBody],
        settings: PassSettings,
    ) -> Result<Option<PhaseInput>, machine::Error> {
        self.parent.additional(bodies, settings)
    }

    fn accept(
        &mut self,
        phase: OwnerPhase,
        bodies: &mut [RigidBody],
        input: &PhaseInput,
        report: &StepReport,
    ) -> Result<(), machine::Error> {
        // Publish parent/helper state before consuming the staged motor tail.
        self.parent.accept(phase, bodies, input, report)?;
        if matches!(phase, OwnerPhase::Primary { .. }) {
            let body = bodies
                .get_mut(self.motor_index)
                .ok_or(machine::Error::InvalidLayout)?;
            self.drive.accept_primary(body, report)?;
        }
        Ok(())
    }
}
