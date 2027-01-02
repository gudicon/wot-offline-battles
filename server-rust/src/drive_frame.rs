//! Tank pre-step flags at 0xf910e2 and chassis flag stores at 0xf895f3.
//! Inputs belong to the pre-planner snapshot, not the later rewritten controls.
use crate::{body::lifecycle::RigidBody, solver::Error};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Flags {
    pub paired_mode: bool,
    pub special_mode: bool,
    pub turn_response: bool,
    pub turning: bool,
    pub moving: bool,
    pub low_forward_speed: bool,
}

impl Flags {
    pub fn fixed_slip(self) -> bool {
        !self.paired_mode && !self.turn_response
    }

    pub fn boost_flags(self) -> [bool; 2] {
        [self.special_mode, self.moving]
    }
}

#[derive(Clone, Copy, Debug, serde::Deserialize)]
pub struct Input {
    pub requested: u32,
    pub core_mode: u32,
    pub motor_enabled: bool,
    pub side_brakes: [bool; 2],
    /// Selected vehicle mode +0x40, before float32 doubling.
    pub reverse_speed_threshold: f32,
}

impl Input {
    pub fn flags(self, core: &RigidBody) -> Result<Flags, Error> {
        self.from_motion(
            core.angular_velocity,
            core.frame.basis[1],
            core.linear_velocity,
            core.frame.basis[2],
        )
    }

    pub fn from_motion(
        self,
        angular_velocity: [f32; 3],
        up: [f32; 3],
        linear_velocity: [f32; 3],
        forward: [f32; 3],
    ) -> Result<Flags, Error> {
        if !angular_velocity
            .into_iter()
            .chain(up)
            .chain(linear_velocity)
            .chain(forward)
            .chain([self.reverse_speed_threshold])
            .all(f32::is_finite)
        {
            return Err(Error::NonFiniteInput);
        }
        let special_mode = self.core_mode != 0;
        let effective = if special_mode {
            self.requested & 0xc
        } else {
            self.requested
        };
        let turning = self.requested & 0xc != 0;
        // The original compares the masked numeric values 2 and 8. Boolean
        // XOR changes the reverse+right case, where both masks are nonzero.
        let direction = if !turning {
            0.
        } else if self.requested & 2 != self.requested & 8 {
            1.
        } else {
            -1.
        };
        let yaw = ((angular_velocity[1] * up[1]) + (angular_velocity[0] * up[0]))
            + (angular_velocity[2] * up[2]);
        let speed = ((linear_velocity[1] * forward[1]) + (linear_velocity[0] * forward[0]))
            + (linear_velocity[2] * forward[2]);
        let turn_product = yaw * direction;
        let threshold = self.reverse_speed_threshold + self.reverse_speed_threshold;
        if ![yaw, speed, turn_product, threshold]
            .into_iter()
            .all(f32::is_finite)
        {
            return Err(Error::UndefinedResult);
        }
        Ok(Flags {
            paired_mode: !(self.motor_enabled
                && effective != 0
                && !self.side_brakes.into_iter().any(|brake| brake)),
            special_mode,
            turn_response: turn_product > 0.,
            turning,
            moving: self.requested & 3 != 0,
            low_forward_speed: threshold > speed.abs(),
        })
    }
}
