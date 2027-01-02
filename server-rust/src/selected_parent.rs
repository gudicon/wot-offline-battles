//! Selected Vehicle parent preparation and primary helper ownership.
use crate::{
    body::lifecycle::RigidBody,
    core_mass::CoreMass,
    machine::{self, Helpers, PrimaryContext, WHEEL_COUNT, WheelContext, WheelWork},
    selected_drive,
    selected_helpers::{self, Preparation},
    simulation::{Constraint, StepReport},
    solver::{
        callbacks::TrackChassis,
        owner::{OwnerPhase, PhaseInput},
        passes::PassSettings,
    },
    vehicle_preparation,
    wheel_mass::WheelMass,
};

#[derive(Clone, Debug)]
pub struct Settings {
    pub helpers: selected_helpers::Settings,
    pub core_mass: f32,
    pub wheel_mass: f32,
    pub aiming: crate::hull_aiming::Settings,
    pub hull_size: [f32; 3],
}

impl Settings {
    pub fn read(
        mode: &serde_json::Value,
        normal_mode: &serde_json::Value,
    ) -> Result<Self, crate::solver::Error> {
        Ok(Self {
            helpers: selected_helpers::Settings::read(mode, normal_mode)?,
            core_mass: CoreMass::from_mode(mode)?.mass,
            wheel_mass: WheelMass::from_mode(mode)?.mass,
            aiming: crate::hull_aiming::Settings::read(mode)?,
            hull_size: crate::engine_settings::triple(mode, "hullSize")?,
        })
    }
}

/// Live fields with independent native owners. In particular +0x1c/+0x20/
/// +0x24 are NOT cached ground +0x14 or selection factors +0x34..+0x3c.
#[derive(Clone, Copy, Debug, serde::Deserialize, serde::Serialize)]
pub struct Input {
    pub flag_610: bool,
    pub flag_730: bool,
    pub idle_predicate: bool,
    pub aiming: crate::hull_aiming::Input,
    pub hydro: crate::hydro_resistance::Parameters,
    pub category_factors: [f32; 3],
}

/// The final owner phase has a separate body and fresh registration/constraints.
/// Primary preparation may not replace missing additional work with None.
pub trait Additional: Clone {
    fn observe(
        &mut self,
        wheel: usize,
        plane: Option<crate::additional_rows::Plane>,
    ) -> Result<(), machine::Error>;
    fn prepare(
        &mut self,
        bodies: &mut [RigidBody],
        settings: PassSettings,
    ) -> Result<Option<PhaseInput>, machine::Error>;
    fn accept(
        &mut self,
        bodies: &mut [RigidBody],
        input: &PhaseInput,
        report: &StepReport,
    ) -> Result<(), machine::Error>;
}

#[derive(Clone, Debug)]
pub struct State<A> {
    pub settings: Settings,
    pub input: Input,
    pub helpers: selected_helpers::State,
    pub additional: A,
    pub contact_bits: [bool; 2],
    pub aiming: crate::hull_aiming::State,
    pending_motion: Option<PendingMotion>,
    current_contacts: [bool; 2],
    current_factors: [f32; WHEEL_COUNT],
    visited_wheels: u16,
    current_ground: Option<crate::material_settings::GroundRecord>,
}

#[derive(Clone, Copy, Debug)]
struct PendingMotion {
    angular_velocity: [f32; 3],
    dt: f32,
    center: [f32; 3],
}

impl<A> State<A> {
    pub fn new(
        settings: Settings,
        input: Input,
        helpers: selected_helpers::State,
        contact_bits: [bool; 2],
        additional: A,
        aiming: crate::hull_aiming::State,
    ) -> Self {
        Self {
            settings,
            input,
            helpers,
            additional,
            contact_bits,
            aiming,
            pending_motion: None,
            current_contacts: contact_bits,
            current_factors: [1.; WHEEL_COUNT],
            visited_wheels: 0,
            current_ground: None,
        }
    }
}

impl<A: Additional> crate::selected_dynamics::Parent for State<A> {
    fn prepare(
        &mut self,
        context: &mut PrimaryContext<'_>,
        _: &selected_drive::State,
        _: &selected_drive::Input,
    ) -> Result<(), machine::Error> {
        let wheels: &[RigidBody; WHEEL_COUNT] = context
            .bodies
            .get(1..=WHEEL_COUNT)
            .ok_or(machine::Error::InvalidLayout)?
            .try_into()
            .map_err(|_| machine::Error::InvalidLayout)?;
        let center = vehicle_preparation::center_of_mass(
            &context.bodies[0],
            self.settings.core_mass,
            wheels,
            [self.settings.wheel_mass; WHEEL_COUNT],
            self.settings.helpers.full_mass,
        )?;
        context.constraints.extend(crate::hydro_resistance::rows(
            0,
            &context.bodies[0],
            self.settings.hull_size,
            self.input.hydro,
            center,
            context.settings,
        )?);
        let category = context
            .previous_helper_material
            .category
            .checked_sub(1)
            .ok_or(machine::Error::InvalidLayout)? as usize;
        let factor = *self
            .input
            .category_factors
            .get(category)
            .ok_or(machine::Error::InvalidLayout)?;
        if self.pending_motion.is_some() {
            return Err(machine::Error::InvalidLayout);
        }
        let axis = self.aiming.advance(
            self.settings.aiming,
            self.input.aiming,
            crate::hull_aiming::Motion {
                basis: context.bodies[0].frame.basis,
                angular_velocity: context.bodies[0].angular_velocity,
                dt: context.settings.dt(),
                rotation_factor: context.previous_helper_material.record.fields[9],
                category_factor: factor,
            },
        )?;
        *context.spring_axes = [axis; WHEEL_COUNT];
        self.pending_motion = Some(PendingMotion {
            angular_velocity: context.bodies[0].angular_velocity,
            dt: context.settings.dt(),
            center,
        });
        Ok(())
    }

    fn after_motor(
        &mut self,
        context: &mut PrimaryContext<'_>,
        drive: &selected_drive::State,
        input: &selected_drive::Input,
    ) -> Result<(), machine::Error> {
        let center = self
            .pending_motion
            .ok_or(machine::Error::InvalidLayout)?
            .center;
        let category = context
            .previous_helper_material
            .category
            .checked_sub(1)
            .ok_or(machine::Error::InvalidLayout)? as usize;
        let factor = *self
            .input
            .category_factors
            .get(category)
            .ok_or(machine::Error::InvalidLayout)?;
        let friction: [[f32; 2]; WHEEL_COUNT] = context
            .chassis
            .tracks
            .iter()
            .map(|t| t.friction)
            .collect::<Vec<_>>()
            .try_into()
            .map_err(|_| machine::Error::InvalidLayout)?;
        self.helpers.prepare(
            &self.settings.helpers,
            selected_helpers::Control {
                requested: input.requested,
                core_mode: input.core_mode,
                motor_enabled: drive.motor.motor.enabled,
                motor_power_factor: drive.motor.motor.power_factor,
                any_brake: drive
                    .controller
                    .planner
                    .sides
                    .iter()
                    .any(|side| side.brake_flag),
                idle_predicate: self.input.idle_predicate,
                flag_610: self.input.flag_610,
                flag_730: self.input.flag_730,
                yaw_active: self.input.aiming.yaw_active,
                yaw: self.aiming.yaw_error,
                turn_time: drive.controller.turn_time,
            },
            Preparation {
                core: &context.bodies[0],
                center_of_mass: center,
                report_loads: context.previous_report_loads,
                track_factors: context.previous_profile_factors,
                track_friction: friction,
                contact_bits: self.contact_bits,
                ground: context.previous_helper_material.record,
                category_factor: factor,
                rail_blend: context.previous_helper_material.rail_blend,
            },
            context.settings,
            context.constraints,
        )?;
        self.visited_wheels = 0;
        self.current_ground = Some(context.helper_material.record);
        Ok(())
    }

    fn wheel_rows(&mut self, context: WheelContext<'_>) -> Result<WheelWork, machine::Error> {
        if context.wheel >= WHEEL_COUNT || self.visited_wheels & (1 << context.wheel) != 0 {
            return Err(machine::Error::InvalidLayout);
        }
        self.visited_wheels |= 1 << context.wheel;
        self.current_factors[context.wheel] = context.profile_factor;
        self.current_contacts = context.side_contacts;
        self.additional
            .observe(context.wheel, context.support_plane)?;
        // machine owns all reviewed wheel contacts, brakes/locks, resistance,
        // shared slope, sliding/axle/spring rows and later transmission links.
        Ok(WheelWork { rows: vec![] })
    }

    fn helpers(
        &mut self,
        _: &mut [RigidBody],
        _: PassSettings,
        _: &mut Vec<Constraint>,
        _: &mut TrackChassis,
        _: &selected_drive::State,
    ) -> Result<Helpers, machine::Error> {
        if self.visited_wheels != (1 << WHEEL_COUNT) - 1 {
            return Err(machine::Error::InvalidLayout);
        }
        Ok(self.helpers.callbacks(
            self.current_factors,
            self.current_contacts,
            self.current_ground.ok_or(machine::Error::InvalidLayout)?,
        )?)
    }

    fn additional(
        &mut self,
        bodies: &mut [RigidBody],
        settings: PassSettings,
    ) -> Result<Option<PhaseInput>, machine::Error> {
        // Vehicle f855dd -> f8569d clears +62c even when no extra body
        // is eligible. No additional consumer reads this acceleration.
        self.aiming.additional_dispatch();
        self.additional.prepare(bodies, settings)
    }

    fn accept(
        &mut self,
        phase: OwnerPhase,
        bodies: &mut [RigidBody],
        input: &PhaseInput,
        report: &StepReport,
    ) -> Result<(), machine::Error> {
        match phase {
            OwnerPhase::Primary { .. } => {
                let motion = self
                    .pending_motion
                    .take()
                    .ok_or(machine::Error::InvalidLayout)?;
                self.aiming.accept_primary(
                    motion.angular_velocity,
                    bodies[0].angular_velocity,
                    motion.dt,
                )?;
                self.helpers.accept(report)?;
                self.contact_bits = self.current_contacts;
            }
            OwnerPhase::Additional => self.additional.accept(bodies, input, report)?,
        }
        Ok(())
    }
}
