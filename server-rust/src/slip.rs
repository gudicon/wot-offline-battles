//! TrackChassis velocity-dependent grip scales, 0xf88e90 and 0xf967a0.
use crate::{
    body::lifecycle::RigidBody,
    solver::{Error, contact::Tangents},
};
use serde::Deserialize;

#[derive(Clone, Copy, Debug, Deserialize)]
pub struct Parameters {
    /// Actual 0xf899f0 choice: neither chassis +0x134 nor +0x136 is set.
    pub fixed: bool,
    /// Chassis +0x7c/+0x80.
    pub lateral_base: f32,
    pub longitudinal_base: f32,
    /// Selected mode +0x94, applied only to the velocity ellipse's lateral term.
    pub lateral_blend: f32,
    /// Chassis +0x88, admitted by both owner flags and both control +0xd flags.
    pub lateral_boost: f32,
    pub owner_boost_flags: [bool; 2],
    /// Control +0xd: any active wheel contact on each side in this phase.
    pub side_slip_flags: [bool; 2],
    /// Wheel +0x3b0 (longitudinal) / +0x3ac (lateral).
    pub material_scales: [f32; 2],
}

fn ellipse(lateral: f32, longitudinal: f32, base: [f32; 2]) -> [f32; 2] {
    // Immutable native threshold 0x14b2500, not a guessed zero-slip fallback.
    if lateral + longitudinal <= 0.01_f32 {
        return base;
    }
    let lateral_squared = base[0] * base[0];
    let longitudinal_squared = base[1] * base[1];
    if longitudinal > lateral {
        let ratio = lateral / longitudinal;
        let inverse = (ratio * ratio) / lateral_squared + 1. / longitudinal_squared;
        let dominant = 1. / inverse.sqrt();
        [dominant * ratio, dominant]
    } else {
        let ratio = longitudinal / lateral;
        let inverse = (ratio * ratio) / longitudinal_squared + 1. / lateral_squared;
        let dominant = 1. / inverse.sqrt();
        [dominant, dominant * ratio]
    }
}

impl Parameters {
    /// Return stored +0x394/+0x398 in longitudinal/lateral order. Current
    /// physical point velocity is used, before solver/free-motion corrections.
    pub fn scales(
        self,
        body: &RigidBody,
        point: [f32; 3],
        tangents: Tangents,
    ) -> Result<[f32; 2], Error> {
        if ![
            self.lateral_base,
            self.longitudinal_base,
            self.lateral_blend,
            self.lateral_boost,
        ]
        .into_iter()
        .chain(self.material_scales)
        .all(f32::is_finite)
        {
            return Err(Error::NonFiniteInput);
        }
        let (longitudinal, mut lateral) = if self.fixed {
            (self.longitudinal_base, self.lateral_base)
        } else {
            if !body
                .frame
                .center
                .into_iter()
                .chain(body.linear_velocity)
                .chain(body.angular_velocity)
                .chain(point)
                .chain(tangents.tangent_374)
                .chain(tangents.tangent_380)
                .all(f32::is_finite)
            {
                return Err(Error::NonFiniteInput);
            }
            let arm: [f32; 3] = std::array::from_fn(|i| point[i] - body.frame.center[i]);
            let w = body.angular_velocity;
            let v = body.linear_velocity;
            let velocity = [
                v[0] + ((w[1] * arm[2]) - (w[2] * arm[1])),
                v[1] + ((w[2] * arm[0]) - (w[0] * arm[2])),
                v[2] + ((w[0] * arm[1]) - (w[1] * arm[0])),
            ];
            let dot = |axis: [f32; 3]| {
                ((axis[0] * velocity[0]) + (axis[1] * velocity[1])) + (axis[2] * velocity[2])
            };
            let long_slip = dot(tangents.tangent_374).abs();
            let lateral_slip = dot(tangents.tangent_380).abs();
            let factors = ellipse(
                lateral_slip,
                long_slip,
                [self.lateral_base, self.longitudinal_base],
            );
            (
                factors[1],
                ((1. - self.lateral_blend) * factors[0]) + (self.lateral_base * self.lateral_blend),
            )
        };
        if self.owner_boost_flags.into_iter().all(|flag| flag)
            && self.side_slip_flags.into_iter().all(|flag| flag)
        {
            lateral += self.lateral_boost;
        }
        let result = [
            longitudinal * self.material_scales[0],
            lateral * self.material_scales[1],
        ];
        if !result.into_iter().all(f32::is_finite) {
            return Err(Error::UndefinedResult);
        }
        Ok(result)
    }
}
