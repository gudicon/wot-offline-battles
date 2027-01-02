//! #1513 Engine curve publication and motor-body torque application.
//! A motor is an angular rigid body; its torque is not a chassis traction force.
use crate::{
    body::lifecycle::RigidBody,
    orientation::{scaling_inverse, transform_normal},
    solver::{Error, mixed::MixedSurfaceConstraint, passes::PassSettings, prepare::Correction},
};

#[derive(Clone, Debug, PartialEq)]
pub struct PointCurve {
    /// Already constructed native PointCurve entries in their stored order.
    pub points: Vec<[f32; 2]>,
}

impl PointCurve {
    /// 0xf789b0: skip a point whose squared distance from the stored tail is
    /// below image word 0x322bcc77 at 0x14d6300; otherwise append in call order.
    /// The native peak pair at +0x10/+0x14 is not represented here.
    pub fn append(&mut self, point: [f32; 2]) {
        if let Some(last) = self.points.last() {
            let dx = point[0] - last[0];
            let dy = point[1] - last[1];
            if f32::from_bits(0x322bcc77) > (dx * dx) + (dy * dy) {
                return;
            }
        }
        self.points.push(point);
    }

    /// 0xf78b50: first/last endpoint clamping and float32 interpolation.
    pub fn sample(&self, value: f32) -> Result<f32, Error> {
        if !value.is_finite() || !self.points.iter().flatten().all(|v| v.is_finite()) {
            return Err(Error::NonFiniteInput);
        }
        let Some(first) = self.points.first() else {
            return Ok(0.);
        };
        if first[0] > value || self.points.len() == 1 {
            return Ok(first[1]);
        }
        for pair in self.points.windows(2) {
            if pair[1][0] >= value {
                let ratio = (value - pair[0][0]) / (pair[1][0] - pair[0][0]);
                let result = (ratio * (pair[1][1] - pair[0][1])) + pair[0][1];
                return result
                    .is_finite()
                    .then_some(result)
                    .ok_or(Error::UndefinedResult);
            }
        }
        Ok(self.points.last().unwrap()[1])
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct MotorMode {
    /// EngineTorqueCurve +4; already converted/narrowed by native settings.
    pub power: f32,
    /// Selected engine mode +8, angular units rather than display RPM.
    pub idle_speed: f32,
    /// Engine mode +0x18, consumed by post-integration compensation.
    pub inertia: f32,
    pub losses: PointCurve,
    /// Exact minimum speed at 0x174d678. Supplied by the resource owner.
    pub curve_speed_minimum: f32,
}

#[derive(Clone, Copy, Debug)]
pub struct SpeedLimit {
    pub speed: f32,
    pub target: f32,
    pub hard: bool,
    pub extra_torque: f32,
    pub cached_impulse: f32,
}

#[derive(Clone, Debug, PartialEq, serde::Deserialize, serde::Serialize)]
pub struct MotorState {
    pub enabled: bool,
    /// Motor +0x30c: planner output, not inferred from a keyboard bit here.
    pub throttle: f32,
    /// Motor +0x310: effective engine power factor.
    pub power_factor: f32,
    pub total_torque: f32,
    pub losses: f32,
    pub compensation: f32,
    pub previous_speed: f32,
    pub earlier_speed: f32,
    pub previous_dt: f32,
}

fn finite(values: impl IntoIterator<Item = f32>) -> Result<(), Error> {
    if values.into_iter().all(f32::is_finite) {
        Ok(())
    } else {
        Err(Error::NonFiniteInput)
    }
}

fn curve_torque(mode: &MotorMode, speed: f32) -> Result<f32, Error> {
    // EngineTorqueCurve::operator() uses an x87 divide and its caller narrows.
    let result = (f64::from(mode.power) / f64::from(speed)) as f32;
    result
        .is_finite()
        .then_some(result)
        .ok_or(Error::UndefinedResult)
}

impl MotorState {
    /// 0xf560d0 also rewrites all recorded angular speeds. It does not reset
    /// previous_speed/earlier_speed or overwrite the body's recorded poses.
    pub fn set_speed(&mut self, body: &mut RigidBody, speed: f32) -> Result<(), Error> {
        body.set_angular_velocity_with_history([speed, 0., 0.])?;
        self.compensation = 0.;
        Ok(())
    }

    /// 0xf7ea60: apply the selected mode to the motor body. An enabled motor
    /// is disabled and stopped through 0xf560d0; mass and inverse mass become
    /// one; the local inverse inertia is the D3DX inverse of a uniform scaling
    /// by mode +0x18. Native then refreshes the world tensor from the stored
    /// transposed basis, which `FrameState` derives on demand. A rejected
    /// inertia publishes nothing.
    pub fn apply_mode(&mut self, mode: &MotorMode, body: &mut RigidBody) -> Result<(), Error> {
        let inverse_inertia = scaling_inverse([mode.inertia; 3])?;
        if self.enabled {
            self.set_speed(body, 0.)?;
            self.enabled = false;
        }
        body.inverse_mass = 1.;
        body.frame.local_inverse_inertia = inverse_inertia;
        Ok(())
    }

    /// 0xf7f1c0: enable/disable transitions, including idle-speed restart.
    pub fn set_enabled(
        &mut self,
        mode: &MotorMode,
        body: &mut RigidBody,
        enabled: bool,
    ) -> Result<(), Error> {
        if self.enabled == enabled {
            return Ok(());
        }
        if enabled {
            finite([mode.idle_speed, body.angular_velocity[0]])?;
            if mode.idle_speed > body.angular_velocity[0] {
                self.set_speed(body, mode.idle_speed)?;
            }
        } else {
            self.set_speed(body, 0.)?;
        }
        self.enabled = enabled;
        Ok(())
    }
    /// 0xf7e6e0: the motor's one-sided minimum-speed constraint. The native
    /// producer starts with no cache and a position bias of dt*selected speed.
    pub fn minimum_speed_row(
        body: usize,
        minimum_speed: f32,
        settings: PassSettings,
    ) -> Result<MixedSurfaceConstraint, Error> {
        finite([minimum_speed])?;
        let error = minimum_speed * settings.dt();
        if !error.is_finite() {
            return Err(Error::UndefinedResult);
        }
        Ok(MixedSurfaceConstraint {
            body,
            coefficients: [0., 0., 0., -1., 0., 0.],
            inverse_dt: settings.inverse_dt(),
            softness: 0.,
            cached_impulse: 0.,
            correction: Correction::Position {
                factor: 1.,
                deadzone: 0.02,
                error,
            },
            lower: 0.,
            upper: f32::MAX,
        })
    }

    /// 0xf7e7e0: add the selected hard/soft motor speed limiter only once its
    /// 0.9*target trigger is reached. The caller retains each limit's own cache.
    pub fn speed_limit_row(
        &self,
        body: usize,
        limit: SpeedLimit,
        settings: PassSettings,
    ) -> Result<Option<MixedSurfaceConstraint>, Error> {
        let SpeedLimit {
            speed,
            target,
            hard,
            extra_torque,
            cached_impulse,
        } = limit;
        finite([
            speed,
            target,
            extra_torque,
            cached_impulse,
            self.total_torque,
            self.losses,
        ])?;
        if target * 0.9_f32 > speed {
            return Ok(None);
        }
        let torque = if hard {
            f32::MAX
        } else {
            (self.total_torque - self.losses) + extra_torque
        };
        let error = settings.dt() * target;
        if !torque.is_finite() || !error.is_finite() {
            return Err(Error::UndefinedResult);
        }
        if torque < 0. {
            return Err(Error::InvalidLimits);
        }
        Ok(Some(MixedSurfaceConstraint {
            body,
            coefficients: [0., 0., 0., -1., 0., 0.],
            inverse_dt: settings.inverse_dt(),
            softness: 0.,
            cached_impulse,
            correction: Correction::Position {
                factor: 1.,
                deadzone: 0.02,
                error,
            },
            lower: -torque,
            upper: 0.,
        }))
    }

    /// 0xf7ec00: evaluate losses at current angular speed; evaluate the torque
    /// curve at max(speed, reviewed minimum), optionally including idle torque.
    pub fn refresh(
        &mut self,
        mode: &MotorMode,
        speed: f32,
        include_idle: bool,
    ) -> Result<(), Error> {
        finite([
            mode.power,
            mode.idle_speed,
            mode.curve_speed_minimum,
            speed,
            self.power_factor,
        ])?;
        let losses = mode.losses.sample(speed)?;
        let selected_speed = if speed > mode.curve_speed_minimum {
            speed
        } else {
            mode.curve_speed_minimum
        };
        let mut torque = curve_torque(mode, selected_speed)?;
        if include_idle {
            let idle_torque = curve_torque(mode, mode.idle_speed)?;
            torque = if idle_torque > torque {
                idle_torque
            } else {
                torque
            };
        }
        let total_torque = (self.power_factor * torque) + losses;
        if !total_torque.is_finite() {
            return Err(Error::UndefinedResult);
        }
        self.losses = losses;
        self.total_torque = total_torque;
        Ok(())
    }

    /// 0xf7e940: transformed motor torque accumulates in BODY TORQUE, not
    /// linear force. The disabled branch receives the exact runtime global
    /// vector at 0x21538b4 explicitly; its initial zero image is not guessed.
    pub fn apply_torque(
        &self,
        body: &mut RigidBody,
        include_compensation: bool,
        disabled_torque: [f32; 3],
    ) -> Result<(), Error> {
        finite(
            [
                self.total_torque,
                self.losses,
                self.throttle,
                self.compensation,
            ]
            .into_iter()
            .chain(disabled_torque)
            .chain(body.buffers.torque),
        )?;
        let local = if self.enabled {
            let compensation = if self.throttle > 0. && include_compensation {
                self.compensation
            } else {
                0.
            };
            [
                ((self.total_torque * self.throttle) + compensation) - self.losses,
                0.,
                0.,
            ]
        } else {
            disabled_torque
        };
        let torque = transform_normal(local, body.frame.basis)?;
        let next = std::array::from_fn::<_, 3, _>(|i| body.buffers.torque[i] + torque[i]);
        if !next.into_iter().all(f32::is_finite) {
            return Err(Error::UndefinedResult);
        }
        body.buffers.torque = next;
        Ok(())
    }

    /// 0xf7f040: integrate the motor body once, retain prior speed samples,
    /// clear force/main buffers, and publish the reviewed deceleration term.
    /// The caller supplies the actual motor-brake cache at +0x320.
    pub fn advance(
        &mut self,
        mode: &MotorMode,
        body: &mut RigidBody,
        dt: f32,
        brake_cache: f32,
    ) -> Result<(), Error> {
        let mut candidate = body.clone();
        let before = candidate.angular_velocity[0];
        candidate.advance(dt)?;
        candidate.buffers.clear_forces_and_main();
        let after = candidate.angular_velocity[0];
        self.accept_motion(mode, before, after, dt, brake_cache)?;
        *body = candidate;
        Ok(())
    }

    /// Publish the native post-integration tail after an external phase owner
    /// has integrated the motor. Does not advance the body a second time.
    /// The owner supplies the speed captured immediately before integration.
    pub fn accept_motion(
        &mut self,
        mode: &MotorMode,
        before: f32,
        after: f32,
        dt: f32,
        brake_cache: f32,
    ) -> Result<(), Error> {
        finite([
            mode.inertia,
            mode.idle_speed,
            brake_cache,
            self.previous_speed,
            before,
            after,
            dt,
        ])?;
        if dt <= 0. {
            return Err(Error::InvalidTimeStep);
        }
        let inverse_dt = 1. / dt;
        let mut acceleration = (after - before) * inverse_dt;
        if acceleration < 0. {
            let clipped_after = if after > mode.idle_speed {
                after
            } else {
                mode.idle_speed
            };
            let clipped_before = if before > mode.idle_speed {
                before
            } else {
                mode.idle_speed
            };
            acceleration = (clipped_after - clipped_before) * inverse_dt;
        }
        let compensation = if brake_cache != 0. {
            0.
        } else {
            mode.inertia * acceleration
        };
        if !compensation.is_finite() {
            return Err(Error::UndefinedResult);
        }
        self.earlier_speed = self.previous_speed;
        self.previous_speed = before;
        self.previous_dt = dt;
        self.compensation = compensation;
        Ok(())
    }
}
