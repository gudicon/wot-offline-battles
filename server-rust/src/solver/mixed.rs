//! Native mixed linear/angular descriptors (0xf71af0 and 0xf723a0).
//! Motor/wheel coupling supplies independent linear and angular coefficients;
//! a point-anchor constraint cannot represent a pure angular transmission row.
use super::{
    BodyAccumulator, Error, Limits, Row, native_reciprocal,
    prepare::{BodyProperties, Correction, dot, inertia},
    surface::SurfaceRow,
};
use crate::orientation::transform_normal;

#[derive(Clone, Debug)]
pub struct MixedPairConstraint {
    pub body_a: usize,
    pub body_b: usize,
    /// Original descriptor +0..+0x2c: A linear/angular, then B linear/angular.
    /// Preparation negates all A coefficients and preserves all B coefficients.
    pub coefficients: [f32; 12],
    pub inverse_dt: f32,
    pub softness: f32,
    pub cached_impulse: f32,
    pub correction: Correction,
    pub limits: Limits,
}

fn validate(
    properties: &[&BodyProperties],
    coefficients: &[f32],
    accumulators: &[BodyAccumulator],
    inverse_dt: f32,
    softness: f32,
    cached_impulse: f32,
    correction: Correction,
) -> Result<(), Error> {
    let correction = match correction {
        Correction::None => [0.; 3],
        Correction::Position {
            factor,
            deadzone,
            error,
        } => [factor, deadzone, error],
    };
    if properties
        .iter()
        .flat_map(|p| {
            [p.inverse_mass]
                .into_iter()
                .chain(p.inverse_inertia.into_iter().flatten())
                .chain(p.free_motion)
        })
        .chain(coefficients.iter().copied())
        .chain(
            accumulators
                .iter()
                .flat_map(|a| a.linear.into_iter().chain(a.angular)),
        )
        .chain([inverse_dt, softness, cached_impulse])
        .chain(correction)
        .all(f32::is_finite)
    {
        Ok(())
    } else {
        Err(Error::NonFiniteInput)
    }
}

fn bias(forcing: f32, inverse_dt: f32, correction: Correction) -> f32 {
    match correction {
        Correction::Position {
            factor,
            deadzone,
            error,
        } if error.abs() > deadzone.abs() => {
            forcing + (((inverse_dt * inverse_dt) * factor) * error)
        }
        _ => forcing,
    }
}

fn limits(limits: Limits) -> Result<(), Error> {
    if let Limits::Bounded { lower, upper } = limits {
        if !lower.is_finite() || !upper.is_finite() || lower > upper {
            return Err(Error::InvalidLimits);
        }
    }
    Ok(())
}

impl MixedPairConstraint {
    pub fn prepare(
        &self,
        properties: &[BodyProperties],
        accumulators: &mut [BodyAccumulator],
    ) -> Result<Row, Error> {
        let a = properties.get(self.body_a).ok_or(Error::InvalidBody)?;
        let b = properties.get(self.body_b).ok_or(Error::InvalidBody)?;
        let old_a = *accumulators.get(self.body_a).ok_or(Error::InvalidBody)?;
        let old_b = *accumulators.get(self.body_b).ok_or(Error::InvalidBody)?;
        if self.body_a == self.body_b {
            return Err(Error::SameBody);
        }
        validate(
            &[a, b],
            &self.coefficients,
            &[old_a, old_b],
            self.inverse_dt,
            self.softness,
            self.cached_impulse,
            self.correction,
        )?;
        limits(self.limits)?;
        let jacobian = std::array::from_fn::<_, 12, _>(|i| {
            if i < 6 {
                -self.coefficients[i]
            } else {
                self.coefficients[i]
            }
        });
        let angular_a = inertia(a.inverse_inertia, jacobian[3..6].try_into().unwrap());
        let angular_b = inertia(b.inverse_inertia, jacobian[9..12].try_into().unwrap());
        let response = std::array::from_fn::<_, 12, _>(|i| match i {
            0..=2 => a.inverse_mass * jacobian[i],
            3..=5 => angular_a[i - 3],
            6..=8 => b.inverse_mass * jacobian[i],
            _ => angular_b[i - 9],
        });
        let free = std::array::from_fn(|i| {
            if i < 6 {
                a.free_motion[i]
            } else {
                b.free_motion[i - 6]
            }
        });
        let softened = self.softness * self.inverse_dt;
        let diagonal = dot(response, jacobian) + softened;
        let forcing = bias(-dot(free, jacobian), self.inverse_dt, self.correction);
        if !response
            .into_iter()
            .chain([diagonal, forcing])
            .all(f32::is_finite)
        {
            return Err(Error::UndefinedResult);
        }
        let inverse = if diagonal.abs() > 0.0001 {
            native_reciprocal(diagonal)?
        } else {
            0.
        };
        let row = Row {
            body_a: self.body_a,
            body_b: self.body_b,
            velocity_coefficients: jacobian.map(|v| -inverse * v),
            impulse_response: response,
            rhs: inverse * forcing,
            feedback: 1. - (inverse * softened),
            impulse: self.cached_impulse,
            limits: self.limits,
        };
        let old = std::array::from_fn::<_, 12, _>(|i| match i {
            0..=2 => old_a.linear[i],
            3..=5 => old_a.angular[i - 3],
            6..=8 => old_b.linear[i - 6],
            _ => old_b.angular[i - 9],
        });
        let next =
            std::array::from_fn::<_, 12, _>(|i| (response[i] * self.cached_impulse) + old[i]);
        if !row
            .velocity_coefficients
            .into_iter()
            .chain([row.rhs, row.feedback])
            .chain(next)
            .all(f32::is_finite)
        {
            return Err(Error::UndefinedResult);
        }
        accumulators[self.body_a] = BodyAccumulator {
            linear: next[0..3].try_into().unwrap(),
            angular: next[3..6].try_into().unwrap(),
        };
        accumulators[self.body_b] = BodyAccumulator {
            linear: next[6..9].try_into().unwrap(),
            angular: next[9..12].try_into().unwrap(),
        };
        Ok(row)
    }
}

#[derive(Clone, Debug)]
pub struct MixedSurfaceConstraint {
    pub body: usize,
    /// Original descriptor's linear/angular lanes. All six negate on prepare.
    pub coefficients: [f32; 6],
    pub inverse_dt: f32,
    pub softness: f32,
    pub cached_impulse: f32,
    pub correction: Correction,
    pub lower: f32,
    pub upper: f32,
}

fn scalar_dot(a: [f32; 6], b: [f32; 6]) -> f32 {
    let mut sum = (a[1] * b[1]) + (a[0] * b[0]);
    for i in 2..6 {
        sum += a[i] * b[i];
    }
    sum
}

impl MixedSurfaceConstraint {
    pub fn prepare(
        &self,
        properties: &[BodyProperties],
        accumulators: &mut [BodyAccumulator],
    ) -> Result<SurfaceRow, Error> {
        let p = properties.get(self.body).ok_or(Error::InvalidBody)?;
        let old = *accumulators.get(self.body).ok_or(Error::InvalidBody)?;
        validate(
            &[p],
            &self.coefficients,
            &[old],
            self.inverse_dt,
            self.softness,
            self.cached_impulse,
            self.correction,
        )?;
        limits(Limits::Bounded {
            lower: self.lower,
            upper: self.upper,
        })?;
        let jacobian = self.coefficients.map(|v| -v);
        let angular = transform_normal(jacobian[3..6].try_into().unwrap(), p.inverse_inertia)?;
        let response = std::array::from_fn::<_, 6, _>(|i| {
            if i < 3 {
                p.inverse_mass * jacobian[i]
            } else {
                angular[i - 3]
            }
        });
        let softened = self.softness * self.inverse_dt;
        let diagonal = scalar_dot(response, jacobian) + softened;
        let forcing = bias(
            -scalar_dot(p.free_motion, jacobian),
            self.inverse_dt,
            self.correction,
        );
        if !response
            .into_iter()
            .chain([diagonal, forcing])
            .all(f32::is_finite)
        {
            return Err(Error::UndefinedResult);
        }
        let inverse = if diagonal.abs() > 0.0001 {
            1. / diagonal
        } else {
            0.
        };
        let row = SurfaceRow {
            body: self.body,
            velocity_coefficients: jacobian.map(|v| -inverse * v),
            impulse_response: response,
            rhs: inverse * forcing,
            feedback: 1. - (inverse * softened),
            impulse: self.cached_impulse,
            lower: self.lower,
            upper: self.upper,
        };
        let old = std::array::from_fn::<_, 6, _>(|i| {
            if i < 3 {
                old.linear[i]
            } else {
                old.angular[i - 3]
            }
        });
        let next = std::array::from_fn::<_, 6, _>(|i| (response[i] * self.cached_impulse) + old[i]);
        if !row
            .velocity_coefficients
            .into_iter()
            .chain([row.rhs, row.feedback])
            .chain(next)
            .all(f32::is_finite)
        {
            return Err(Error::UndefinedResult);
        }
        accumulators[self.body] = BodyAccumulator {
            linear: next[0..3].try_into().unwrap(),
            angular: next[3..6].try_into().unwrap(),
        };
        Ok(row)
    }
}
