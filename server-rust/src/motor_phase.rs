//! Engine prefix, Tank limit rows and accepted-motion tail in native order.
//! Control planning runs between begin and produce. Integration belongs to the
//! caller's reviewed body dispatcher; accept never advances the body again.
use crate::{
    body::lifecycle::RigidBody,
    motor::{MotorMode, MotorState, SpeedLimit},
    motor_limits,
    simulation::{Constraint, StepReport},
    solver::{Error, passes::PassSettings},
};

#[derive(Clone, Copy, Debug, PartialEq, serde::Deserialize, serde::Serialize)]
pub struct Caches {
    /// Engine +0x314 and +0x320 are distinct handle/cache owners.
    pub soft: f32,
    pub hard: f32,
}

#[derive(Clone, Debug, PartialEq)]
enum Pending {
    Refreshed(MotorMode),
    Produced {
        mode: MotorMode,
        before: f32,
        dt: f32,
        soft: Option<usize>,
        hard: Option<usize>,
    },
}

#[derive(Clone, Debug, PartialEq)]
pub struct State {
    pub motor: MotorState,
    pub caches: Caches,
    pending: Option<Pending>,
}

pub struct Preparation {
    pub body: usize,
    pub limits: motor_limits::Settings,
    pub input: motor_limits::Input,
    /// Selected Engine mode +0, distinct from its idle speed at +8.
    pub minimum_speed: f32,
    /// Explicit runtime vector at 0x21538b4, never an assumed image default.
    pub disabled_torque: [f32; 3],
}

impl State {
    /// Explicit between-phase engine transition, including native speed/history
    /// publication. Mode application deliberately leaves the engine disabled.
    pub fn set_enabled(
        &mut self,
        mode: &MotorMode,
        body: &mut RigidBody,
        enabled: bool,
    ) -> Result<(), Error> {
        if self.pending.is_some() {
            return Err(Error::InvalidConstraint);
        }
        let mut motor = self.motor.clone();
        let mut candidate = body.clone();
        motor.set_enabled(mode, &mut candidate, enabled)?;
        self.motor = motor;
        *body = candidate;
        Ok(())
    }

    pub fn new(motor: MotorState, caches: Caches) -> Self {
        Self {
            motor,
            caches,
            pending: None,
        }
    }

    /// 0xf91565..0xf91576 precedes the virtual control planner at 0xf91582.
    pub fn begin(
        &mut self,
        mode: &MotorMode,
        body: &RigidBody,
        gear_before: u32,
    ) -> Result<(), Error> {
        if self.pending.is_some() {
            return Err(Error::InvalidConstraint);
        }
        self.motor
            .refresh(mode, body.angular_velocity[0], gear_before == 3)?;
        self.pending = Some(Pending::Refreshed(mode.clone()));
        Ok(())
    }

    /// Called after control planning, before chassis/track constraints. Both
    /// body torque and row publication remain unchanged on a local failure.
    pub fn produce(
        &mut self,
        body: &mut RigidBody,
        preparation: Preparation,
        settings: PassSettings,
        constraints: &mut Vec<Constraint>,
    ) -> Result<(), Error> {
        let Some(Pending::Refreshed(mode)) = self.pending.as_ref() else {
            return Err(Error::InvalidConstraint);
        };
        let mut candidate = body.clone();
        self.motor.apply_torque(
            &mut candidate,
            preparation.input.gear != 0,
            preparation.disabled_torque,
        )?;
        let mut rows = Vec::new();
        let (mut soft, mut hard) = (None, None);
        for request in preparation.limits.requests(preparation.input)? {
            let cached_impulse = if request.hard {
                self.caches.hard
            } else {
                self.caches.soft
            };
            if let Some(row) = self.motor.speed_limit_row(
                preparation.body,
                SpeedLimit {
                    speed: candidate.angular_velocity[0],
                    target: request.target,
                    hard: request.hard,
                    extra_torque: request.extra_torque,
                    cached_impulse,
                },
                settings,
            )? {
                let index = constraints
                    .len()
                    .checked_add(rows.len())
                    .ok_or(Error::InvalidConstraint)?;
                if request.hard {
                    hard = Some(index);
                } else {
                    soft = Some(index);
                }
                rows.push(Constraint::MixedSurface(row));
            }
        }
        if !preparation.input.additional {
            rows.push(Constraint::MixedSurface(MotorState::minimum_speed_row(
                preparation.body,
                preparation.minimum_speed,
                settings,
            )?));
        }
        self.pending = Some(Pending::Produced {
            mode: mode.clone(),
            before: candidate.angular_velocity[0],
            dt: settings.dt(),
            soft,
            hard,
        });
        *body = candidate;
        constraints.extend(rows);
        Ok(())
    }

    /// 0xf7f040 tail after exactly the caller-owned body integration. Cache
    /// indices retain producer order even when other rows follow motor rows.
    pub fn accept(&mut self, body: &mut RigidBody, report: &StepReport) -> Result<(), Error> {
        let Some(Pending::Produced {
            mode,
            before,
            dt,
            soft,
            hard,
        }) = self.pending.as_ref()
        else {
            return Err(Error::InvalidConstraint);
        };
        let caches = Caches {
            soft: crate::solver::cache::publish(&report.rows, *soft)?,
            hard: crate::solver::cache::publish(&report.rows, *hard)?,
        };
        if ![caches.soft, caches.hard].into_iter().all(f32::is_finite) {
            return Err(Error::NonFiniteInput);
        }
        let mut motor = self.motor.clone();
        motor.accept_motion(mode, *before, body.angular_velocity[0], *dt, caches.hard)?;
        body.buffers.clear_forces_and_main();
        self.motor = motor;
        self.caches = caches;
        self.pending = None;
        Ok(())
    }
}
