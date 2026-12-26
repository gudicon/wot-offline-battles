//! Selected primary motor/control composition. Parent force/helper scheduling
//! remains distinct from this complete motor phase owner.
use crate::{
    body::lifecycle::RigidBody,
    drive_control, drive_frame,
    engine_settings::EngineSettings,
    motor_limits, motor_phase,
    simulation::{Constraint, StepReport},
    solver::{Error, passes::PassSettings},
    transmission, vehicle_preparation,
};

#[derive(Clone, Debug)]
pub struct Settings {
    pub engine: EngineSettings,
    pub drive: drive_control::Mode,
    pub limits: motor_limits::Settings,
}

impl Settings {
    pub fn read(mode: &serde_json::Value) -> Result<Self, Error> {
        let engine = EngineSettings::read(&mode["engine"])?;
        let drive = drive_control::Mode::read(mode, &engine.scalars)?;
        let limits = motor_limits::Settings::read(mode, &engine.scalars)?;
        Ok(Self {
            engine,
            drive,
            limits,
        })
    }
}

#[derive(Clone, Copy, Debug, serde::Deserialize, serde::Serialize)]
pub struct Input {
    pub requested: u32,
    pub core_mode: u32,
    pub vehicle_state: u32,
    pub idle_only: bool,
    pub bounds: [[f32; 3]; 2],
    /// Chassis +0x18, distinct from GroundOwner.factor (+0x14).
    pub ground_factor: f32,
    pub require_both_contacts: bool,
    pub disabled_torque: [f32; 3],
}

#[derive(Clone, Debug)]
pub struct State {
    pub controller: drive_control::Controller,
    pub motor: motor_phase::State,
}

pub struct Primary<'a> {
    pub core: &'a RigidBody,
    pub motor_body: &'a mut RigidBody,
    pub motor_index: usize,
    /// Current selected f96860 record +0x24; cached ground may belong to an
    /// older mode after an unsuccessful point query.
    pub ground_rotation_factor: f32,
    pub settings: PassSettings,
    pub rows: &'a mut Vec<Constraint>,
}

impl State {
    /// Movement signals are published before Vehicle parent preparation. The
    /// parent's +0x16 branch then advances Vehicle +8 before helper dispatch.
    pub(crate) fn publish_primary_input(
        &mut self,
        selected: &Settings,
        input: Input,
        body: &mut RigidBody,
        dt: f32,
    ) -> Result<(), Error> {
        let mut controller = self.controller.clone();
        let mut motor = self.motor.motor.clone();
        let mut candidate = body.clone();
        controller.set_signals(
            input.requested,
            input.core_mode,
            &selected.engine.motor_mode(),
            &mut motor,
            &mut candidate,
        )?;
        if input.requested & 0xc != 0 {
            if !controller.turn_time.is_finite() || !dt.is_finite() {
                return Err(Error::NonFiniteInput);
            }
            let elapsed = controller.turn_time + dt;
            if !elapsed.is_finite() {
                return Err(Error::UndefinedResult);
            }
            controller.turn_time = elapsed;
        }
        self.controller = controller;
        self.motor.motor = motor;
        *body = candidate;
        Ok(())
    }

    /// Publish control, motor body and prefix rows together. No integration
    /// occurs here; accept consumes the caller's one completed solver phase.
    pub fn begin_primary(
        &mut self,
        selected: &Settings,
        input: Input,
        context: Primary<'_>,
    ) -> Result<transmission::Plan, Error> {
        let mut next = self.clone();
        let mut body = context.motor_body.clone();
        let mut rows = context.rows.clone();
        next.publish_primary_input(selected, input, &mut body, context.settings.dt())?;
        let plan = next.begin_prepared(
            selected,
            input,
            Primary {
                core: context.core,
                motor_body: &mut body,
                motor_index: context.motor_index,
                ground_rotation_factor: context.ground_rotation_factor,
                settings: context.settings,
                rows: &mut rows,
            },
        )?;
        *self = next;
        *context.motor_body = body;
        *context.rows = rows;
        Ok(plan)
    }

    /// Machine adapter has already published input before parent preparation.
    pub(crate) fn begin_prepared(
        &mut self,
        selected: &Settings,
        input: Input,
        context: Primary<'_>,
    ) -> Result<transmission::Plan, Error> {
        let Primary {
            core,
            motor_body,
            motor_index,
            ground_rotation_factor,
            settings,
            rows,
        } = context;
        let mut next = self.clone();
        let mut body = motor_body.clone();
        let mut prefix = Vec::new();
        let mode = selected.engine.motor_mode();
        let flags = drive_frame::Input {
            requested: input.requested,
            core_mode: input.core_mode,
            motor_enabled: next.motor.motor.enabled,
            side_brakes: next.controller.planner.sides.map(|side| side.brake_flag),
            reverse_speed_threshold: selected.drive.reverse_speed_threshold,
        }
        .flags(core)?;
        next.controller.planner.release_timers = vehicle_preparation::release_timers(
            next.controller.planner.release_timers,
            settings.dt(),
        )?;
        next.motor
            .begin(&mode, &body, next.controller.planner.gear)?;
        let v = core.linear_velocity;
        let axis = core.frame.basis[2];
        let forward_speed = ((v[1] * axis[1]) + (v[0] * axis[0])) + (v[2] * axis[2]);
        let motor_speed = body.angular_velocity[0];
        next.controller.planner.advance_motor(
            selected.drive,
            &mode,
            &mut next.motor.motor,
            &mut body,
            drive_control::Input {
                requested: input.requested,
                core_mode: input.core_mode,
                vehicle_state: input.vehicle_state,
                idle_only: input.idle_only,
                forward_speed,
                motor_speed,
                bounds: input.bounds,
                ground_factor: input.ground_factor,
                ground_value: ground_rotation_factor,
            },
        )?;
        // Prefix row indices must include any rows already owned by the caller.
        prefix.extend(rows.iter().cloned());
        next.motor.produce(
            &mut body,
            motor_phase::Preparation {
                body: motor_index,
                limits: selected.limits,
                input: motor_limits::Input {
                    additional: false,
                    gear: next.controller.planner.gear,
                    effective_signals: if input.core_mode > 0 {
                        input.requested & 0xc
                    } else {
                        input.requested
                    },
                    requested_forward: input.requested & 1 != 0,
                    requested_backward: input.requested & 2 != 0,
                    linear_velocity: v,
                    forward: axis,
                },
                minimum_speed: selected.engine.scalars.minimum_speed,
                disabled_torque: input.disabled_torque,
            },
            settings,
            &mut prefix,
        )?;
        let plan =
            next.controller
                .planner
                .transmission(motor_index, input.require_both_contacts, flags);
        *self = next;
        *motor_body = body;
        *rows = prefix;
        Ok(plan)
    }

    pub fn accept_primary(
        &mut self,
        body: &mut RigidBody,
        report: &StepReport,
    ) -> Result<(), Error> {
        self.motor.accept(body, report)
    }
}
