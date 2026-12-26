//! Tank f91560 -> Chassis f89de0/f86e00: relative aim and wheel correction.
use crate::{
    engine_settings::scalar,
    orientation::{self, Mat3},
    solver::Error,
};
use serde_json::Value;

#[derive(Clone, Copy, Debug)]
pub struct Settings {
    pub reference_axis: f32,
    pub speed: f32,
    pub minimum: f32,
    pub maximum: f32,
    pub stiffness: f32,
    pub damping: f32,
    pub scale: f32,
    /// Selected Vehicle mode +0x8c, independent of normal-mode helper fields.
    pub yaw_push: f32,
}

impl Settings {
    pub fn read(mode: &Value) -> Result<Self, Error> {
        let pitch = &mode["chassis"]["hullAiming"]["pitch"];
        Ok(Self {
            reference_axis: scalar(pitch, "correctionCenterZ")?,
            speed: scalar(pitch, "correctionSpeed")?,
            minimum: scalar(pitch, "pitchMin")?,
            maximum: scalar(pitch, "pitchMax")?,
            stiffness: scalar(pitch, "correctionStiffness")?,
            damping: scalar(pitch, "correctionDamping")?,
            scale: scalar(pitch, "correctionScale")?,
            yaw_push: scalar(&mode["gimlet"], "wPushedRot")?,
        })
    }
}

/// Explicit current aim command/eligibility; target is Chassis +0xd0.
#[derive(Clone, Copy, Debug, serde::Deserialize, serde::Serialize)]
pub struct Input {
    pub pitch_active: bool,
    pub yaw_active: bool,
    pub correction_enabled: bool,
    pub target: Mat3,
}

pub struct Motion {
    pub basis: Mat3,
    pub angular_velocity: [f32; 3],
    pub dt: f32,
    pub rotation_factor: f32,
    pub category_factor: f32,
}

#[derive(Clone, Copy, Debug, PartialEq, serde::Deserialize, serde::Serialize)]
pub struct State {
    pub pitch_error: f32,
    pub yaw_error: f32,
    pub correction: f32,
    /// Vehicle +0x62c: prior accepted physical angular acceleration.
    pub angular_acceleration: [f32; 3],
}

fn finite(values: impl IntoIterator<Item = f32>) -> Result<(), Error> {
    if values.into_iter().all(f32::is_finite) {
        Ok(())
    } else {
        Err(Error::NonFiniteInput)
    }
}
fn minss(a: f32, b: f32) -> f32 {
    if a < b { a } else { b }
}
fn sign(value: f32) -> f32 {
    if value > 0. {
        1.
    } else if value < 0. {
        -1.
    } else {
        0.
    }
}

impl State {
    pub fn validate(self) -> Result<(), Error> {
        finite(
            [self.pitch_error, self.yaw_error, self.correction]
                .into_iter()
                .chain(self.angular_acceleration),
        )
    }
    /// f86a9e..f86af3 and f8ac92..f8aca6 constructor publications only.
    /// Resume/reconfiguration must retain actual state rather than call this.
    pub const fn native_initial() -> Self {
        Self {
            pitch_error: 0.,
            yaw_error: 0.,
            correction: 0.,
            angular_acceleration: [0.; 3],
        }
    }

    /// Whole update is staged; inactive branches do not read unused settings.
    pub fn advance(
        &mut self,
        settings: Settings,
        input: Input,
        motion: Motion,
    ) -> Result<f32, Error> {
        let Motion {
            basis,
            angular_velocity,
            dt,
            rotation_factor,
            category_factor,
        } = motion;
        let mut next = *self;
        if input.pitch_active || input.yaw_active {
            let relative = orientation::multiply(input.target, orientation::transpose(basis))?;
            let forward = orientation::normalize(relative[2])?;
            next.yaw_error = orientation::atan2_profile(forward[0], forward[2])?;
            let forward = orientation::normalize(relative[2])?;
            // Imported SSE2 asinf profile is qualified separately by captures.
            next.pitch_error = -(f64::from(forward[1].clamp(-1., 1.)).asin() as f32);
        }
        if input.pitch_active {
            if input.correction_enabled && next.pitch_error.abs() > f32::from_bits(0x38d1b717) {
                finite(
                    [
                        next.pitch_error,
                        next.yaw_error,
                        next.correction,
                        settings.speed,
                        settings.minimum,
                        settings.maximum,
                        settings.stiffness,
                        settings.damping,
                        settings.scale,
                        settings.yaw_push,
                        dt,
                        rotation_factor,
                        category_factor,
                    ]
                    .into_iter()
                    .chain(next.angular_acceleration)
                    .chain(angular_velocity)
                    .chain(basis[0]),
                )?;
                let [x, y, z] = basis[0];
                let [ax, ay, az] = next.angular_acceleration;
                let [wx, wy, wz] = angular_velocity;
                let acceleration = ((ay * y) + (ax * x)) + (az * z);
                let velocity = ((wy * y) + (wx * x)) + (wz * z);
                let response = (((acceleration / settings.stiffness) - next.pitch_error)
                    + (velocity * settings.damping))
                    * settings.scale;
                let yaw_capacity = settings.yaw_push * (rotation_factor * category_factor);
                let mut speed = settings.speed;
                if yaw_capacity > f32::from_bits(0x3c23d70a) {
                    let time = next.yaw_error.abs() / yaw_capacity;
                    if time > f32::from_bits(0x3c23d70a) {
                        speed = minss(next.pitch_error.abs() / time, speed);
                    }
                }
                let proposal =
                    next.correction + (minss(response.abs(), speed * dt) * sign(response));
                next.correction = if settings.minimum > proposal {
                    settings.minimum
                } else {
                    minss(settings.maximum, proposal)
                };
            }
        } else {
            finite([next.correction])?;
            if next.correction.abs() > f32::from_bits(0x358637bd) {
                finite([settings.speed, dt])?;
                next.correction -=
                    minss(settings.speed * dt, next.correction.abs()) * sign(next.correction);
            } else {
                next.correction = 0.;
            }
        }
        finite([next.pitch_error, next.yaw_error, next.correction])?;
        // f872b5 -> __libm_sse2_tanf -> wheel +0x3bc, repeated for all wheels.
        let axis_factor = f64::from(next.correction).tan() as f32;
        if !axis_factor.is_finite() {
            return Err(Error::UndefinedResult);
        }
        *self = next;
        Ok(axis_factor)
    }

    /// f8560b..f85669, after physical core integration. Split pose terms do
    /// not enter the finite difference. Additional dispatch publishes +0.
    pub fn accept_primary(
        &mut self,
        before: [f32; 3],
        after: [f32; 3],
        dt: f32,
    ) -> Result<(), Error> {
        finite(before.into_iter().chain(after).chain([dt]))?;
        let acceleration = std::array::from_fn(|i| (after[i] - before[i]) / dt);
        if !acceleration.into_iter().all(f32::is_finite) {
            return Err(Error::UndefinedResult);
        }
        self.angular_acceleration = acceleration;
        Ok(())
    }
    pub fn additional_dispatch(&mut self) {
        self.angular_acceleration = [0.; 3];
    }
}
