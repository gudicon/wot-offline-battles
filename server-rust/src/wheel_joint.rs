//! Native sliding wheel joint producer, 0xf71360..0xf716c7.
//! Two split-position rows retain the wheel on its suspension line. A separate
//! unilateral ordinary row enforces a violated travel bound.
use crate::{
    simulation::Constraint,
    solver::{
        Error, Limits,
        passes::PassSettings,
        prepare::{Constraint as Pair, Correction},
    },
};

#[derive(Clone, Copy, Debug)]
pub struct SlidingJoint {
    pub body_a: usize,
    pub body_b: usize,
    pub mount: [f32; 3],
    pub wheel: [f32; 3],
    /// Native input +0x20, +0x2c and +0x38. Supplied axes are not normalized.
    pub slide_axis: [f32; 3],
    pub transverse_axes: [[f32; 3]; 2],
    pub lower_travel: f32,
    pub upper_travel: f32,
    pub correction_factor: f32,
    pub transverse_deadzone: f32,
    pub limit_deadzone: f32,
    /// Native input +0x5c/+0x60/+0x68; the last cache belongs to the active limit.
    pub caches: [f32; 3],
}

fn dot(a: [f32; 3], b: [f32; 3]) -> f32 {
    ((a[0] * b[0]) + (a[1] * b[1])) + (a[2] * b[2])
}

impl SlidingJoint {
    pub fn rows(self, settings: PassSettings) -> Result<Vec<Constraint>, Error> {
        if self.body_a == self.body_b {
            return Err(Error::SameBody);
        }
        if !self
            .mount
            .into_iter()
            .chain(self.wheel)
            .chain(self.slide_axis)
            .chain(self.transverse_axes.into_iter().flatten())
            .chain(self.caches)
            .chain([
                self.lower_travel,
                self.upper_travel,
                self.correction_factor,
                self.transverse_deadzone,
                self.limit_deadzone,
            ])
            .all(f32::is_finite)
        {
            return Err(Error::NonFiniteInput);
        }
        if self.lower_travel > self.upper_travel {
            return Err(Error::InvalidLimits);
        }
        let delta = std::array::from_fn(|i| self.wheel[i] - self.mount[i]);
        let travel = dot(delta, self.slide_axis);
        let anchor = std::array::from_fn(|i| self.mount[i] + (self.slide_axis[i] * travel));
        let residual = std::array::from_fn(|i| anchor[i] - self.wheel[i]);
        let make = |axis, error, deadzone, cache, limits| Pair {
            body_a: self.body_a,
            body_b: self.body_b,
            axis,
            anchor_a: anchor,
            anchor_b: self.wheel,
            inverse_dt: settings.inverse_dt(),
            softness: 0.,
            cached_impulse: cache,
            correction: Correction::Position {
                factor: self.correction_factor,
                deadzone,
                error,
            },
            limits,
        };
        let mut rows = Vec::with_capacity(3);
        for (axis, cache) in self.transverse_axes.into_iter().zip(self.caches) {
            rows.push(Constraint::SplitPair(make(
                axis,
                dot(axis, residual),
                self.transverse_deadzone,
                cache,
                Limits::Bounded {
                    lower: -f32::MAX,
                    upper: f32::MAX,
                },
            )));
        }
        let limit = if travel > self.upper_travel {
            Some((self.slide_axis.map(|v| -v), travel - self.upper_travel))
        } else if self.lower_travel > travel {
            Some((self.slide_axis, self.lower_travel - travel))
        } else {
            None
        };
        if let Some((axis, error)) = limit {
            rows.push(Constraint::Pair(make(
                axis,
                error,
                self.limit_deadzone,
                self.caches[2],
                Limits::Bounded {
                    lower: 0.,
                    upper: f32::MAX,
                },
            )));
        }
        if !travel.is_finite()
            || !anchor.into_iter().chain(residual).all(f32::is_finite)
            || rows.iter().any(|row| match row {
                Constraint::Pair(p) | Constraint::SplitPair(p) => match p.correction {
                    Correction::Position { error, .. } => !error.is_finite(),
                    _ => false,
                },
                _ => false,
            })
        {
            return Err(Error::UndefinedResult);
        }
        Ok(rows)
    }
}
