//! Reviewed type-0/type-1 two-body preparation within 0x00f71ed0.
//! Mass properties, free-motion terms, anchors and axes are supplied in the
//! native physics frame. body::StepBodies supplies registration arithmetic;
//! full vehicle mode composition remains external.
use super::{BodyAccumulator, Error, Limits, Row, native_reciprocal};

#[derive(Clone, Debug)]
pub struct BodyProperties {
    pub center: [f32; 3],
    pub inverse_mass: f32,
    /// Three native row-major lanes at +0x88, +0x98 and +0xa8.
    pub inverse_inertia: [[f32; 3]; 3],
    /// Native registration terms at +0x44..+0x58: velocity*inverse_dt plus
    /// force response. body::StepBodies assembles these; this is not velocity.
    pub free_motion: [f32; 6],
}

#[derive(Clone, Copy, Debug)]
pub enum Correction {
    None,
    /// Native type 1; type 2's split-position state is outside this API.
    Position {
        factor: f32,
        deadzone: f32,
        error: f32,
    },
}

#[derive(Clone, Debug)]
pub struct Constraint {
    pub body_a: usize,
    pub body_b: usize,
    pub axis: [f32; 3],
    pub anchor_a: [f32; 3],
    pub anchor_b: [f32; 3],
    pub inverse_dt: f32,
    pub softness: f32,
    pub cached_impulse: f32,
    pub correction: Correction,
    pub limits: Limits,
}

pub(super) fn dot(a: [f32; 12], b: [f32; 12]) -> f32 {
    let lanes: [f32; 4] =
        std::array::from_fn(|i| ((a[i + 8] * b[i + 8]) + (a[i] * b[i])) + (a[i + 4] * b[i + 4]));
    (lanes[3] + lanes[1]) + (lanes[2] + lanes[0])
}

fn cross(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}

pub(super) fn inertia(rows: [[f32; 3]; 3], angular: [f32; 3]) -> [f32; 3] {
    std::array::from_fn(|i| {
        ((angular[2] * rows[2][i]) + (angular[1] * rows[1][i])) + (angular[0] * rows[0][i])
    })
}

impl Constraint {
    /// Construct a prepared row and seed its cached-impulse contribution into
    /// the supplied registered accumulators. Failure commits no accumulator
    /// update. The caller owns registration/reset and seeds each row once.
    pub fn prepare(
        &self,
        properties: &[BodyProperties],
        accumulators: &mut [BodyAccumulator],
    ) -> Result<Row, Error> {
        let a = properties.get(self.body_a).ok_or(Error::InvalidBody)?;
        let b = properties.get(self.body_b).ok_or(Error::InvalidBody)?;
        let acc_a = *accumulators.get(self.body_a).ok_or(Error::InvalidBody)?;
        let acc_b = *accumulators.get(self.body_b).ok_or(Error::InvalidBody)?;
        if self.body_a == self.body_b {
            return Err(Error::SameBody);
        }
        let correction = match self.correction {
            Correction::None => [0.; 3],
            Correction::Position {
                factor,
                deadzone,
                error,
            } => [factor, deadzone, error],
        };
        if ![a, b]
            .into_iter()
            .flat_map(|body| {
                body.center
                    .into_iter()
                    .chain([body.inverse_mass])
                    .chain(body.inverse_inertia.into_iter().flatten())
                    .chain(body.free_motion)
            })
            .chain(self.axis)
            .chain(self.anchor_a)
            .chain(self.anchor_b)
            .chain([self.inverse_dt, self.softness, self.cached_impulse])
            .chain(correction)
            .chain(acc_a.linear)
            .chain(acc_a.angular)
            .chain(acc_b.linear)
            .chain(acc_b.angular)
            .all(f32::is_finite)
        {
            return Err(Error::NonFiniteInput);
        }
        if let Limits::Bounded { lower, upper } = self.limits {
            if !lower.is_finite() || !upper.is_finite() || lower > upper {
                return Err(Error::InvalidLimits);
            }
        }
        let arm_a = std::array::from_fn(|i| self.anchor_a[i] - a.center[i]);
        let arm_b = std::array::from_fn(|i| self.anchor_b[i] - b.center[i]);
        let angular_a = cross(self.axis, arm_a);
        let angular_b = cross(arm_b, self.axis);
        let linear_a = self.axis.map(|v| -v);
        let jacobian: [f32; 12] = std::array::from_fn(|i| match i {
            0..=2 => linear_a[i],
            3..=5 => angular_a[i - 3],
            6..=8 => self.axis[i - 6],
            _ => angular_b[i - 9],
        });
        let response_a = inertia(a.inverse_inertia, angular_a);
        let response_b = inertia(b.inverse_inertia, angular_b);
        let response: [f32; 12] = std::array::from_fn(|i| match i {
            0..=2 => a.inverse_mass * linear_a[i],
            3..=5 => response_a[i - 3],
            6..=8 => b.inverse_mass * self.axis[i - 6],
            _ => response_b[i - 9],
        });
        let free: [f32; 12] = std::array::from_fn(|i| {
            if i < 6 {
                a.free_motion[i]
            } else {
                b.free_motion[i - 6]
            }
        });
        let softened = self.softness * self.inverse_dt;
        let diagonal = dot(response, jacobian) + softened;
        let mut forcing = -dot(free, jacobian);
        if let Correction::Position {
            factor,
            deadzone,
            error,
        } = self.correction
        {
            if error.abs() > deadzone.abs() {
                forcing += ((self.inverse_dt * self.inverse_dt) * factor) * error;
            }
        }
        if !diagonal.is_finite()
            || !forcing.is_finite()
            || !response.into_iter().all(f32::is_finite)
        {
            return Err(Error::UndefinedResult);
        }
        let inverse = if diagonal.abs() > 0.0001_f32 {
            native_reciprocal(diagonal)?
        } else {
            0.
        };
        let row = Row {
            body_a: self.body_a,
            body_b: self.body_b,
            velocity_coefficients: jacobian.map(|j| -inverse * j),
            impulse_response: response,
            rhs: inverse * forcing,
            feedback: 1. - (inverse * softened),
            impulse: self.cached_impulse,
            limits: self.limits,
        };
        let old: [f32; 12] = std::array::from_fn(|i| match i {
            0..=2 => acc_a.linear[i],
            3..=5 => acc_a.angular[i - 3],
            6..=8 => acc_b.linear[i - 6],
            _ => acc_b.angular[i - 9],
        });
        let next: [f32; 12] = std::array::from_fn(|i| (response[i] * self.cached_impulse) + old[i]);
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

#[cfg(test)]
mod tests {
    use super::*;
    fn properties() -> [BodyProperties; 2] {
        std::array::from_fn(|_| BodyProperties {
            center: [0.; 3],
            inverse_mass: 1.,
            inverse_inertia: [[1., 0., 0.], [0., 1., 0.], [0., 0., 1.]],
            free_motion: [0.; 6],
        })
    }
    fn zero() -> [BodyAccumulator; 2] {
        [BodyAccumulator {
            linear: [0.; 3],
            angular: [0.; 3],
        }; 2]
    }
    fn constraint() -> Constraint {
        Constraint {
            body_a: 0,
            body_b: 1,
            axis: [0., 1., 0.],
            anchor_a: [0.; 3],
            anchor_b: [0.; 3],
            inverse_dt: 30.,
            softness: 0.,
            cached_impulse: 0.,
            correction: Correction::None,
            limits: Limits::Unbounded,
        }
    }

    #[test]
    #[cfg(target_arch = "x86_64")]
    fn prepared_rows_reduce_the_constraint_error_and_preserve_equal_mass_correction_sum() {
        let mut properties = properties();
        properties[0].free_motion[1] = 2.;
        let mut accumulators = zero();
        let mut row = constraint()
            .prepare(&properties, &mut accumulators)
            .unwrap();
        row.solve(&mut accumulators).unwrap();
        assert!(accumulators[0].linear[1] < 0. && accumulators[1].linear[1] > 0.);
        assert_eq!(accumulators[0].linear[1] + accumulators[1].linear[1], 0.);
        let first_error = ((2. + accumulators[0].linear[1]) - accumulators[1].linear[1]).abs();
        row.solve(&mut accumulators).unwrap();
        let second_error = ((2. + accumulators[0].linear[1]) - accumulators[1].linear[1]).abs();
        assert!(second_error <= first_error && first_error < 2.);
        assert_eq!(accumulators[0].angular, [0.; 3]);
        assert_eq!(accumulators[1].angular, [0.; 3]);
    }

    #[test]
    #[cfg(target_arch = "x86_64")]
    fn cached_impulse_seeds_the_registered_accumulators_and_deadzone_is_strict() {
        let mut c = constraint();
        c.cached_impulse = 0.5;
        let mut accumulators = zero();
        let row = c.prepare(&properties(), &mut accumulators).unwrap();
        assert_eq!(row.impulse, 0.5);
        assert_eq!(accumulators[0].linear[1], -0.5);
        assert_eq!(accumulators[1].linear[1], 0.5);
        c.correction = Correction::Position {
            factor: 1.,
            deadzone: -1.,
            error: -1.,
        };
        assert_eq!(c.prepare(&properties(), &mut zero()).unwrap().rhs, 0.);
        c.correction = Correction::Position {
            factor: 1.,
            deadzone: -1.,
            error: -2.,
        };
        assert!(c.prepare(&properties(), &mut zero()).unwrap().rhs < 0.);
    }

    #[test]
    fn a_zero_diagonal_produces_a_disabled_row_without_a_synthetic_inverse() {
        let c = Constraint {
            axis: [0.; 3],
            ..constraint()
        };
        let row = c.prepare(&properties(), &mut zero()).unwrap();
        assert!(row.velocity_coefficients.iter().all(|v| *v == 0.));
        assert_eq!(row.rhs, 0.);
        assert_eq!(row.feedback, 1.);
    }

    #[test]
    fn invalid_preparation_does_not_seed_a_partial_warm_start() {
        let mut c = constraint();
        c.cached_impulse = 0.5;
        let initial = zero();
        let mut accumulators = initial;
        let mut properties = properties();
        properties[1].free_motion[0] = f32::NAN;
        assert_eq!(
            c.prepare(&properties, &mut accumulators).unwrap_err(),
            Error::NonFiniteInput
        );
        assert_eq!(accumulators, initial);
        c.body_b = 3;
        assert_eq!(
            c.prepare(&properties, &mut accumulators).unwrap_err(),
            Error::InvalidBody
        );
        assert_eq!(accumulators, initial);
    }
}
