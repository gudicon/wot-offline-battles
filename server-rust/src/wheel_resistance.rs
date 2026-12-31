//! TrackChassis wheel-resistance tail at 0xf89bb7..0xf89dbd.
//! Selected resources, runtime globals and the existing lock-row choice are
//! explicit inputs. Lock-row construction belongs to transmission::lock_row.
use crate::{
    body::lifecycle::RigidBody,
    simulation::Constraint,
    solver::{Error, Limits},
};
use serde::Deserialize;

#[derive(Clone, Copy, Debug, Deserialize)]
pub struct Settings {
    /// Chassis +0x84 and selected chassis mode +0x60.
    pub rolling_friction: f32,
    pub mode_factor: f32,
    /// Runtime 0x2131b00/04/08/0c, not assumed PE-image defaults.
    pub slope_threshold: f32,
    pub slope_start: f32,
    pub slope_end: f32,
    pub slope_factor: f32,
}

#[derive(Clone, Copy, Debug, Deserialize)]
pub struct Input {
    pub contact: bool,
    /// Chassis +0x94 points to the current core frame: +0x14 is up-axis Y.
    pub core_up_y: f32,
    /// Side control +0 and +8. Any nonzero brake bypasses this tail.
    pub ratio: f32,
    pub brake: f32,
    pub axis: [f32; 3],
    /// Wheel +0x3e4: the stored contact normal in native orientation.
    pub contact_normal: [f32; 3],
    pub angular_velocity: [f32; 3],
    /// Value read through wheel +0x430, including the constant-cache case.
    pub normal_cache: f32,
    /// Chassis +0x14, the category factor which 0xf82145 stores with the
    /// shared ground. It is not a time step: 0xf89c5b multiplies by it alone.
    pub ground_factor: f32,
    /// Wheel +0x4a0 != -1: update that existing row instead of body torque.
    pub has_lock_row: bool,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Effect {
    Inactive,
    /// Delta for the physical wheel body's torque accumulator.
    Torque([f32; 3]),
    /// Replacement bounds for the existing wheel +0x4a0 constraint.
    Bounds([f32; 2]),
}

impl Effect {
    /// Apply to the current physical body or the already produced lock row.
    /// A missing/wrong row is contained instead of inventing a replacement.
    pub fn apply(
        self,
        body: &mut RigidBody,
        lock_row: Option<&mut Constraint>,
    ) -> Result<(), Error> {
        match self {
            Self::Inactive => Ok(()),
            Self::Torque(delta) => {
                if lock_row.is_some() {
                    return Err(Error::InvalidConstraint);
                }
                let next = std::array::from_fn::<_, 3, _>(|i| body.buffers.torque[i] + delta[i]);
                if !next.into_iter().all(f32::is_finite) {
                    return Err(Error::UndefinedResult);
                }
                body.buffers.torque = next;
                Ok(())
            }
            Self::Bounds([lower, upper]) => {
                if !lower.is_finite() || !upper.is_finite() || lower > upper {
                    return Err(Error::InvalidLimits);
                }
                match lock_row.ok_or(Error::InvalidConstraint)? {
                    Constraint::MixedSurface(row) => {
                        row.lower = lower;
                        row.upper = upper;
                    }
                    Constraint::Surface(row) => {
                        row.lower = lower;
                        row.upper = upper;
                    }
                    Constraint::MixedPair(row) if matches!(row.limits, Limits::Bounded { .. }) => {
                        row.limits = Limits::Bounded { lower, upper };
                    }
                    Constraint::Pair(row) if matches!(row.limits, Limits::Bounded { .. }) => {
                        row.limits = Limits::Bounded { lower, upper };
                    }
                    _ => return Err(Error::InvalidConstraint),
                }
                Ok(())
            }
        }
    }
}

impl Settings {
    pub fn evaluate(self, input: Input) -> Result<Effect, Error> {
        // These guards precede all resource and motion reads in the tail.
        if !input.contact {
            return Ok(Effect::Inactive);
        }
        if !input.brake.is_finite() {
            return Err(Error::NonFiniteInput);
        }
        if input.brake != 0. {
            return Ok(Effect::Inactive);
        }
        if ![
            input.core_up_y,
            self.rolling_friction,
            self.mode_factor,
            self.slope_threshold,
            input.ratio,
            input.normal_cache,
            input.ground_factor,
        ]
        .into_iter()
        .chain(input.axis)
        .chain(input.contact_normal)
        .all(f32::is_finite)
        {
            return Err(Error::NonFiniteInput);
        }
        let mut scale = 1.;
        if input.core_up_y < self.slope_threshold {
            if ![self.slope_start, self.slope_end, self.slope_factor]
                .into_iter()
                .all(f32::is_finite)
            {
                return Err(Error::NonFiniteInput);
            }
            let slope = (input.axis[2] * input.contact_normal[0])
                - (input.contact_normal[2] * input.axis[0]);
            let signed = if input.ratio < 0. { -slope } else { slope };
            let ramp = ((signed - self.slope_start) * (self.slope_factor - 1.))
                / (self.slope_end - self.slope_start);
            // MAXSS selects its second operand on unordered/equal inputs.
            // In particular the observed zero-span flat-ground 0/0 becomes
            // +0 here; rejecting the intermediate NaN faults a rolled tank.
            // Positive infinity still fails the finite output checks below.
            scale = if ramp > 0. { ramp } else { 0. } + 1.;
        }
        let amount =
            (input.normal_cache.abs() * self.rolling_friction) * (input.ground_factor * scale);
        let magnitude = self.mode_factor * if amount > 0. { amount } else { 0. };
        if !amount.is_finite() || !magnitude.is_finite() {
            return Err(Error::UndefinedResult);
        }
        if input.has_lock_row {
            if magnitude < 0. {
                return Err(Error::InvalidLimits);
            }
            return Ok(Effect::Bounds([-magnitude, magnitude]));
        }
        if !input.angular_velocity.into_iter().all(f32::is_finite) {
            return Err(Error::NonFiniteInput);
        }
        let speed = ((input.angular_velocity[1] * input.axis[1])
            + (input.axis[0] * input.angular_velocity[0]))
            + (input.angular_velocity[2] * input.axis[2]);
        if !speed.is_finite() {
            return Err(Error::UndefinedResult);
        }
        // The native stationary sign constant is NEGATIVE zero.
        let sign = if speed > 0. {
            -1.
        } else if speed < 0. {
            1.
        } else {
            -0.
        };
        let torque = input.axis.map(|value| value * (sign * magnitude));
        if !torque.into_iter().all(f32::is_finite) {
            return Err(Error::UndefinedResult);
        }
        Ok(Effect::Torque(torque))
    }
}
