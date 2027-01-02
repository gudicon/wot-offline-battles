//! Tank side-control planner at 0xf8f6e0. Native mode fields and selected ground
//! values are explicit; the direction-reversal predicate at 0xf91270
//! is evaluated from current signals and velocity rather than supplied as a flag.
use crate::body::lifecycle::RigidBody;
use crate::{
    chassis::MovementSignals,
    motor::{MotorMode, MotorState},
    solver::Error,
    transmission::{Control, Plan},
};
use serde::Deserialize;

#[derive(Clone, Copy, Debug, PartialEq, Deserialize, serde::Serialize)]
pub struct Side {
    pub ratio: f32,
    pub torque_limit: f32,
    pub brake: f32,
    /// Existing record +0xc, supplied by the brake owner, not rewritten here.
    pub brake_flag: bool,
}

#[derive(Clone, Debug, PartialEq, Deserialize, serde::Serialize)]
pub struct State {
    pub gear: u32,
    pub throttle: f32,
    pub sides: [Side; 2],
    /// Chassis +0x11c and +0x120, changed by asymmetric-brake reset.
    pub brake_latched: [bool; 2],
    pub release_timers: [f32; 2],
}

#[derive(Clone, Copy, Debug, PartialEq, Deserialize)]
pub struct Mode {
    pub engine_ratio: f32,
    pub idle_target_speed: f32,
    pub idle_choker: f32,
    pub turning_choker: f32,
    pub moving_pivot_choker: f32,
    pub neutral_brake: f32,
    pub moving_pivot_brake: f32,
    pub brake_release_time: f32,
    pub counter_rotation: bool,
    pub pivot_speed_threshold: f32,
    pub reverse_speed_threshold: f32,
    pub turning_radius_factor: f32,
    pub wheel_radius: f32,
}

impl Mode {
    /// Join the planner's mode fields from their three native owners. Engine
    /// mode: +0x28 `smplEngJoinRatio`, +4 `idleRPM` speed, +0x1c `idleChoker`,
    /// +0x20 `rotationChoker`, +0x24 `rotationByLockChoker`. Chassis mode
    /// (reader 0xf822a0): +0x88 `brake`, +0x8c `rotationBrake`, +0x90
    /// `trackToBeLockedDelay`, +0x60 `wheelRadius`. Vehicle mode (reader
    /// 0xf846c0): +0x38 `isRotationAroundCenter`, +0x3c
    /// `centerRotationFwdSpeed`, +0x40 `movementRevertSpeed`, +0x4c
    /// `angVelocityFactor`. Every number is a plain float32 narrowing.
    pub fn read(
        mode: &serde_json::Value,
        engine: &crate::engine_settings::EngineScalars,
    ) -> Result<Self, Error> {
        use crate::engine_settings::scalar;
        let chassis = mode.get("chassis").ok_or(Error::MissingMaterial)?;
        Ok(Self {
            engine_ratio: engine.join_ratio,
            idle_target_speed: engine.idle_speed,
            idle_choker: engine.idle_choker,
            turning_choker: engine.rotation_choker,
            moving_pivot_choker: engine.lock_choker,
            neutral_brake: scalar(chassis, "brake")?,
            moving_pivot_brake: scalar(chassis, "rotationBrake")?,
            brake_release_time: scalar(chassis, "trackToBeLockedDelay")?,
            counter_rotation: mode
                .get("isRotationAroundCenter")
                .and_then(serde_json::Value::as_bool)
                .ok_or(Error::MissingMaterial)?,
            pivot_speed_threshold: scalar(mode, "centerRotationFwdSpeed")?,
            reverse_speed_threshold: scalar(mode, "movementRevertSpeed")?,
            turning_radius_factor: scalar(mode, "angVelocityFactor")?,
            wheel_radius: scalar(chassis, "wheelRadius")?,
        })
    }
}

#[derive(Clone, Copy, Debug, Deserialize)]
pub struct Input {
    pub requested: u32,
    pub core_mode: u32,
    pub vehicle_state: u32,
    pub idle_only: bool,
    /// Native float32 projection of core velocity onto its forward row.
    pub forward_speed: f32,
    pub motor_speed: f32,
    /// Already selected bounds; native inverted boxes contribute zero width.
    pub bounds: [[f32; 3]; 2],
    /// Selected chassis +0x18 factor and ground-record +0x24, separately.
    pub ground_factor: f32,
    pub ground_value: f32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct MotorAction {
    /// The consumer must use MotorState::set_enabled(false), including history.
    pub disable: bool,
}

#[derive(Clone, Debug, PartialEq, serde::Deserialize, serde::Serialize)]
pub struct Controller {
    pub planner: State,
    pub requested: u32,
    pub turn_time: f32,
}

impl Controller {
    /// Vehicle movementSignals publication precedes phase planning. A changed
    /// request may restart the motor's speed/history even if decoded booleans
    /// are identical; an unchanged request must not restart it on every poll.
    pub fn set_signals(
        &mut self,
        requested: u32,
        core_mode: u32,
        mode: &MotorMode,
        motor: &mut MotorState,
        body: &mut RigidBody,
    ) -> Result<MovementSignals, Error> {
        let transition = MovementSignals::transition(
            self.requested,
            requested,
            core_mode,
            self.turn_time,
            body.angular_velocity[0],
            mode.idle_speed,
        )?;
        let mut candidate_motor = motor.clone();
        let mut candidate_body = body.clone();
        if let Some(speed) = transition.restart_motor_at {
            candidate_motor.set_speed(&mut candidate_body, speed)?;
        }
        self.requested = requested;
        self.turn_time = transition.turn_time;
        *motor = candidate_motor;
        *body = candidate_body;
        Ok(transition.signals)
    }
}

impl State {
    /// Apply the planner's motor effects with the native speed/history setter.
    /// Control state, motor state and body commit together after validation.
    pub fn advance_motor(
        &mut self,
        mode: Mode,
        motor_mode: &MotorMode,
        motor: &mut MotorState,
        body: &mut RigidBody,
        mut input: Input,
    ) -> Result<MotorAction, Error> {
        let mut next = self.clone();
        let mut next_motor = motor.clone();
        let mut next_body = body.clone();
        input.motor_speed = next_body.angular_velocity[0];
        let action = next.advance(mode, motor_mode, &next_motor, input)?;
        if action.disable {
            next_motor.set_enabled(motor_mode, &mut next_body, false)?;
        }
        next_motor.throttle = next.throttle;
        *self = next;
        *motor = next_motor;
        *body = next_body;
        Ok(action)
    }
    fn side(&mut self, index: usize, brake: f32, torque_limit: f32, ratio: f32) {
        self.sides[index].brake = brake;
        self.sides[index].torque_limit = torque_limit;
        self.sides[index].ratio = ratio;
    }
    fn both(&mut self, brake: f32, torque_limit: f32, ratio: f32) {
        self.side(0, brake, torque_limit, ratio);
        self.side(1, brake, torque_limit, ratio);
    }
    fn reset(&mut self, mode: Mode) {
        if self.sides[0].brake_flag == self.sides[1].brake_flag {
            self.both(f32::MAX, 0., 0.);
        } else {
            let braked = usize::from(!self.sides[0].brake_flag);
            let other = braked ^ 1;
            self.side(braked, f32::MAX, 0., 0.);
            self.side(other, 0., 0., 0.);
            if !self.brake_latched[braked] {
                self.brake_latched[braked] = true;
                self.release_timers[other] = mode.brake_release_time;
            } else if self.release_timers[other] == 0. {
                self.side(other, mode.neutral_brake, 0., 0.);
            }
        }
    }
    fn idle(
        &mut self,
        mode: Mode,
        motor_mode: &MotorMode,
        motor: &MotorState,
        speed: f32,
    ) -> Result<(), Error> {
        self.throttle = if speed > mode.idle_target_speed * 1.01_f32 {
            mode.idle_choker
        } else {
            // Original PointCurve returns through x87; FDIV then FSTP narrows.
            (f64::from(motor_mode.losses.sample(mode.idle_target_speed)?)
                / f64::from(motor.total_torque)) as f32
        };
        Ok(())
    }

    /// Publish all side/gear/throttle changes together. The returned disable
    /// action is mandatory for the motor/body owner; errors leave self intact.
    pub fn advance(
        &mut self,
        mode: Mode,
        motor_mode: &MotorMode,
        motor: &MotorState,
        input: Input,
    ) -> Result<MotorAction, Error> {
        let values = [
            mode.engine_ratio,
            mode.idle_target_speed,
            mode.idle_choker,
            mode.turning_choker,
            mode.moving_pivot_choker,
            mode.neutral_brake,
            mode.moving_pivot_brake,
            mode.brake_release_time,
            mode.pivot_speed_threshold,
            mode.reverse_speed_threshold,
            mode.turning_radius_factor,
            mode.wheel_radius,
            input.forward_speed,
            input.motor_speed,
            input.ground_factor,
            input.ground_value,
            motor.power_factor,
            motor.total_torque,
            motor.losses,
            self.throttle,
        ];
        if !values
            .into_iter()
            .chain(input.bounds.into_iter().flatten())
            .chain(self.release_timers)
            .chain(
                self.sides
                    .iter()
                    .flat_map(|s| [s.ratio, s.torque_limit, s.brake]),
            )
            .all(f32::is_finite)
        {
            return Err(Error::NonFiniteInput);
        }
        let mut next = self.clone();
        let action = next.produce(mode, motor_mode, motor, input)?;
        if ![next.throttle]
            .into_iter()
            .chain(next.release_timers)
            .chain(
                next.sides
                    .iter()
                    .flat_map(|s| [s.ratio, s.torque_limit, s.brake]),
            )
            .all(f32::is_finite)
        {
            return Err(Error::UndefinedResult);
        }
        *self = next;
        Ok(action)
    }

    fn produce(
        &mut self,
        mode: Mode,
        motor_mode: &MotorMode,
        motor: &MotorState,
        input: Input,
    ) -> Result<MotorAction, Error> {
        let mut action = MotorAction { disable: false };
        if input.idle_only {
            if motor.enabled {
                self.idle(mode, motor_mode, motor, input.motor_speed)?;
            } else {
                self.throttle = 0.;
            }
            return Ok(action);
        }
        let powered = motor.power_factor >= 0.001_f32;
        if !powered || !motor.enabled || self.sides.iter().any(|s| s.brake_flag) {
            action.disable = motor.enabled;
            if !powered {
                self.gear = 0;
            }
            self.reset(mode);
            self.throttle = 0.;
            return Ok(action);
        }
        if input.vehicle_state == 1 || input.vehicle_state == 3 {
            self.gear = 0;
            self.reset(mode);
            self.throttle = 0.;
            return Ok(action);
        }
        let signals = MovementSignals::transition(
            input.requested,
            input.requested,
            input.core_mode,
            0.,
            input.motor_speed,
            motor_mode.idle_speed,
        )?
        .signals;
        let effective = if input.core_mode > 0 {
            input.requested & 0xc
        } else {
            input.requested
        };
        let select_gear = || {
            if signals.turning_without_effective_move {
                if input.forward_speed.abs() <= mode.pivot_speed_threshold {
                    3
                } else {
                    1
                }
            } else if signals.forward {
                1
            } else {
                2
            }
        };
        if effective == 0 {
            self.gear = if signals.requested_move {
                select_gear()
            } else {
                0
            };
            self.both(mode.neutral_brake, 0., 0.);
            if !signals.requested_move {
                self.idle(mode, motor_mode, motor, input.motor_speed)?;
            }
            return Ok(action);
        }
        let effective_direction = if signals.moving {
            if signals.backward { -1. } else { 1. }
        } else {
            0.
        };
        let requested_direction = if signals.requested_move {
            if signals.requested_backward { -1. } else { 1. }
        } else {
            0.
        };
        let reversal_direction = if signals.moving {
            effective_direction
        } else if signals.requested_move {
            requested_direction
        } else {
            f32::from(u8::from(
                signals.turning && !(input.core_mode == 0 && mode.counter_rotation),
            ))
        };
        if reversal_direction * input.forward_speed < 0.
            && input.forward_speed.abs() > mode.reverse_speed_threshold
        {
            self.gear = 0;
            self.throttle = 1.;
            self.both(mode.neutral_brake, 0., 0.);
            return Ok(action);
        }
        self.gear = select_gear();
        let moving_pivot = signals.turning_without_effective_move
            && input.forward_speed.abs() > mode.pivot_speed_threshold;
        let choker = if moving_pivot {
            mode.moving_pivot_choker
        } else if signals.turning && signals.moving {
            mode.turning_choker
        } else {
            1.
        };
        self.throttle =
            (((motor.total_torque - motor.losses) * choker) + motor.losses) / motor.total_torque;
        if self.gear == 0 {
            self.both(0., 0., 0.);
            return Ok(action);
        }
        let ground = (f64::from(input.ground_value) * f64::from(input.ground_factor)) as f32;
        let mut ratio = if self.gear == 3 {
            ((f64::from(input.ground_value) * f64::from(input.ground_factor))
                * f64::from(mode.engine_ratio)) as f32
        } else {
            mode.engine_ratio
        };
        let counter = input.core_mode == 0 && mode.counter_rotation;
        if signals.turning_without_effective_move && counter && !moving_pivot {
            ratio *= 0.5;
        }
        let direction = if signals.moving {
            if signals.backward { -1. } else { 1. }
        } else {
            0.
        };
        let requested_direction = if signals.requested_move {
            if signals.requested_backward { -1. } else { 1. }
        } else {
            0.
        };
        if !signals.turning {
            self.both(0., f32::MAX, direction * ratio);
            return Ok(action);
        }
        let outer = usize::from(signals.turn_bit_2);
        let inner = outer ^ 1;
        if signals.moving {
            let valid_box = (0..3).all(|i| input.bounds[0][i] <= input.bounds[1][i]);
            let half_width = if valid_box {
                (input.bounds[1][0] - input.bounds[0][0]) * 0.5
            } else {
                0.
            };
            let speed = (input.motor_speed * ratio) * mode.wheel_radius;
            let radius = (speed.abs() / (mode.turning_radius_factor * ground)).max(half_width);
            let inner_factor = ((radius - half_width) / (radius + half_width)).max(0.2_f32);
            self.side(
                inner,
                0.,
                f32::MAX,
                (requested_direction * inner_factor) * ratio,
            );
            self.side(outer, 0., f32::MAX, requested_direction * ratio);
        } else {
            if input.core_mode > 0 && requested_direction < 0. {
                ratio = -ratio;
            }
            if moving_pivot {
                self.side(
                    inner,
                    if input.core_mode == 0 {
                        mode.moving_pivot_brake
                    } else {
                        f32::MAX
                    },
                    0.,
                    0.,
                );
            } else if counter {
                self.side(inner, 0., f32::MAX, -ratio);
            } else {
                self.side(inner, f32::MAX, 0., 0.);
            }
            self.side(outer, 0., f32::MAX, ratio);
        }
        Ok(action)
    }

    pub fn transmission(
        &self,
        motor_body: usize,
        require_both_contacts: bool,
        frame: crate::drive_frame::Flags,
    ) -> Plan {
        Plan {
            motor_body,
            frame,
            require_both_contacts,
            controls: self
                .sides
                .iter()
                .map(|s| Control {
                    ratio: s.ratio,
                    torque_limit: s.torque_limit,
                    brake: s.brake,
                    brake_flag: s.brake_flag,
                })
                .collect(),
        }
    }
}
