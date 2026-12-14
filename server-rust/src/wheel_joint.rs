//! Native sliding wheel joint producer, 0xf71360..0xf716c7.
//! Two unbounded ordinary rows retain the wheel on its suspension line. A separate
//! unilateral ordinary row enforces a violated travel bound.
use crate::{
    orientation::FrameState,
    simulation::Constraint,
    solver::{
        Error, Limits,
        mixed::MixedPairConstraint,
        passes::PassSettings,
        prepare::{Constraint as Pair, Correction},
    },
};

/// Angular axle restraints at 0xf877d4..0xf87994. These are ordinary
/// unbounded mixed rows; descriptor +0x5c=2 is an unbounded-storage flag,
/// not the correction-kind field that selects split-position solving.
pub fn axle_rows(
    core: usize,
    wheel: usize,
    core_frame: &FrameState,
    wheel_frame: &FrameState,
    caches: [f32; 2],
    settings: PassSettings,
) -> Result<[Constraint; 2], Error> {
    if core == wheel {
        return Err(Error::SameBody);
    }
    if !core_frame
        .basis
        .into_iter()
        .flatten()
        .chain(wheel_frame.basis[0])
        .chain(caches)
        .all(f32::is_finite)
    {
        return Err(Error::NonFiniteInput);
    }
    let axis = wheel_frame.basis[0];
    let denominator = dot(axis, core_frame.basis[0]);
    let forward = dot(axis, core_frame.basis[2]);
    let up = dot(axis, core_frame.basis[1]);
    if ![denominator, forward, up].into_iter().all(f32::is_finite) {
        return Err(Error::UndefinedResult);
    }
    // FPATAN consumes already-rounded float32 projections, then narrows its
    // angle to float32. No normalized-axis or asin substitute is equivalent.
    let errors = [
        (forward as f64).atan2(denominator as f64) as f32,
        -((up as f64).atan2(denominator as f64) as f32),
    ];
    Ok(std::array::from_fn(|i| {
        let axis = core_frame.basis[i + 1];
        let mut coefficients = [0.; 12];
        coefficients[3..6].copy_from_slice(&axis);
        coefficients[9..12].copy_from_slice(&axis);
        Constraint::MixedPair(MixedPairConstraint {
            body_a: core,
            body_b: wheel,
            coefficients,
            inverse_dt: settings.inverse_dt(),
            softness: 0.,
            cached_impulse: caches[i],
            correction: Correction::Position {
                factor: 0.9,
                deadzone: 0.,
                error: errors[i],
            },
            limits: Limits::Unbounded,
        })
    }))
}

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
            rows.push(Constraint::Pair(make(
                axis,
                dot(axis, residual),
                self.transverse_deadzone,
                cache,
                Limits::Unbounded,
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
