//! Prepared one-body bounded row in world+0x40, native 0x00f73ca0.
//! Preparation covers type 0/1 at 0x00f72770; contact generation, registration,
//! cross-frame cache ownership and world scheduling remain external.
use super::prepare::{BodyProperties, Correction};
use super::{BodyAccumulator, Error};
use crate::orientation::transform_normal;

#[derive(Clone, Debug)]
pub struct SurfaceConstraint {
    pub body: usize,
    pub axis: [f32; 3],
    pub anchor: [f32; 3],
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

impl SurfaceConstraint {
    /// Prepare a native type-0/type-1 bounded row and seed its cached impulse.
    /// Inputs use the native physics frame; free_motion is the registered
    /// velocity*inverse_dt plus force response, not ordinary body velocity.
    /// Uses the reviewed D3DX transform profile without loading a DLL. Unlike
    /// two-body preparation, the diagonal uses scalar summation and division.
    /// The caller registers/resets accumulators and prepares each row once.
    /// All failures leave caller-owned accumulators unchanged.
    pub fn prepare(
        &self,
        properties: &[BodyProperties],
        accumulators: &mut [BodyAccumulator],
    ) -> Result<SurfaceRow, Error> {
        let p = properties.get(self.body).ok_or(Error::InvalidBody)?;
        let old = *accumulators.get(self.body).ok_or(Error::InvalidBody)?;
        let correction = match self.correction {
            Correction::None => [0.; 3],
            Correction::Position {
                factor,
                deadzone,
                error,
            } => [factor, deadzone, error],
        };
        if !p
            .center
            .into_iter()
            .chain([p.inverse_mass])
            .chain(p.inverse_inertia.into_iter().flatten())
            .chain(p.free_motion)
            .chain(self.axis)
            .chain(self.anchor)
            .chain([self.inverse_dt, self.softness, self.cached_impulse])
            .chain(correction)
            .chain(old.linear)
            .chain(old.angular)
            .all(f32::is_finite)
        {
            return Err(Error::NonFiniteInput);
        }
        if !self.lower.is_finite() || !self.upper.is_finite() || self.lower > self.upper {
            return Err(Error::InvalidLimits);
        }
        let arm: [f32; 3] = std::array::from_fn(|i| self.anchor[i] - p.center[i]);
        let angular = [
            self.axis[1] * arm[2] - self.axis[2] * arm[1],
            arm[0] * self.axis[2] - arm[2] * self.axis[0],
            self.axis[0] * arm[1] - arm[0] * self.axis[1],
        ];
        if !arm.into_iter().chain(angular).all(f32::is_finite) {
            return Err(Error::UndefinedResult);
        }
        let angular_response = transform_normal(angular, p.inverse_inertia)?;
        let jacobian: [f32; 6] =
            std::array::from_fn(|i| if i < 3 { -self.axis[i] } else { angular[i - 3] });
        let response: [f32; 6] = std::array::from_fn(|i| {
            if i < 3 {
                p.inverse_mass * jacobian[i]
            } else {
                angular_response[i - 3]
            }
        });
        let softened = self.softness * self.inverse_dt;
        let diagonal = scalar_dot(jacobian, response) + softened;
        let mut forcing = -scalar_dot(jacobian, p.free_motion);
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
        if !response
            .into_iter()
            .chain([diagonal, forcing])
            .all(f32::is_finite)
        {
            return Err(Error::UndefinedResult);
        }
        let inverse = if diagonal.abs() > 0.0001_f32 {
            1. / diagonal
        } else {
            0.
        };
        let row = SurfaceRow {
            body: self.body,
            velocity_coefficients: jacobian.map(|v| -inverse * v),
            impulse_response: response,
            feedback: 1. - (inverse * softened),
            rhs: forcing * inverse,
            impulse: self.cached_impulse,
            lower: self.lower,
            upper: self.upper,
        };
        let next: [f32; 6] = std::array::from_fn(|i| {
            let value = if i < 3 {
                old.linear[i]
            } else {
                old.angular[i - 3]
            };
            (response[i] * self.cached_impulse) + value
        });
        if !row
            .velocity_coefficients
            .into_iter()
            .chain([row.feedback, row.rhs])
            .chain(next)
            .all(f32::is_finite)
        {
            return Err(Error::UndefinedResult);
        }
        accumulators[self.body] = BodyAccumulator {
            linear: next[..3].try_into().unwrap(),
            angular: next[3..].try_into().unwrap(),
        };
        Ok(row)
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct SurfaceRow {
    pub body: usize,
    pub velocity_coefficients: [f32; 6],
    pub impulse_response: [f32; 6],
    pub feedback: f32,
    pub rhs: f32,
    pub impulse: f32,
    pub lower: f32,
    pub upper: f32,
}

impl SurfaceRow {
    /// Update one registered body's main corrections and this row's cache.
    /// The native eight-lane dot includes feedback*impulse and rhs*1, so it
    /// cannot use the two-body row's separate RHS/feedback addition order.
    /// Failure leaves all caller-owned state unchanged.
    pub fn solve(&mut self, bodies: &mut [BodyAccumulator]) -> Result<f32, Error> {
        let body = *bodies.get(self.body).ok_or(Error::InvalidBody)?;
        let velocity = [
            body.linear[0],
            body.linear[1],
            body.linear[2],
            body.angular[0],
            body.angular[1],
            body.angular[2],
            1.,
            self.impulse,
        ];
        if !velocity
            .into_iter()
            .chain(self.velocity_coefficients)
            .chain(self.impulse_response)
            .chain([self.feedback, self.rhs])
            .all(f32::is_finite)
        {
            return Err(Error::NonFiniteInput);
        }
        if !self.lower.is_finite() || !self.upper.is_finite() || self.lower > self.upper {
            return Err(Error::InvalidLimits);
        }
        let coefficients = [
            self.velocity_coefficients[0],
            self.velocity_coefficients[1],
            self.velocity_coefficients[2],
            self.velocity_coefficients[3],
            self.velocity_coefficients[4],
            self.velocity_coefficients[5],
            self.rhs,
            self.feedback,
        ];
        let lanes: [f32; 4] = std::array::from_fn(|i| {
            (coefficients[i + 4] * velocity[i + 4]) + (coefficients[i] * velocity[i])
        });
        let candidate = (lanes[3] + lanes[1]) + (lanes[2] + lanes[0]);
        if !candidate.is_finite() {
            return Err(Error::UndefinedResult);
        }
        // MAXSS then MINSS choose operand 2 on equality, including signed zero.
        let low = if candidate > self.lower {
            candidate
        } else {
            self.lower
        };
        let impulse = if low < self.upper { low } else { self.upper };
        let delta = impulse - self.impulse;
        let next: [f32; 6] =
            std::array::from_fn(|i| (delta * self.impulse_response[i]) + velocity[i]);
        if !delta.is_finite() || !next.into_iter().all(f32::is_finite) {
            return Err(Error::UndefinedResult);
        }
        bodies[self.body] = BodyAccumulator {
            linear: next[..3].try_into().unwrap(),
            angular: next[3..].try_into().unwrap(),
        };
        self.impulse = impulse;
        Ok(delta)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn properties() -> [BodyProperties; 2] {
        std::array::from_fn(|_| BodyProperties {
            center: [0.; 3],
            inverse_mass: 3.,
            inverse_inertia: [[1., 0., 0.], [0., 1., 0.], [0., 0., 1.]],
            free_motion: [0., 2., 0., 0., 0., 0.],
        })
    }
    fn constraint() -> SurfaceConstraint {
        SurfaceConstraint {
            body: 1,
            axis: [0., 1., 0.],
            anchor: [0.; 3],
            inverse_dt: 30.,
            softness: 0.,
            cached_impulse: 0.5,
            correction: Correction::None,
            lower: -10.,
            upper: 10.,
        }
    }
    fn zero() -> [BodyAccumulator; 2] {
        [BodyAccumulator {
            linear: [0.; 3],
            angular: [0.; 3],
        }; 2]
    }
    #[test]
    fn preparation_uses_scalar_division_and_seeds_only_the_selected_body() {
        let mut bodies = zero();
        let mut row = constraint().prepare(&properties(), &mut bodies).unwrap();
        assert_eq!(
            row.velocity_coefficients[1].to_bits(),
            (1.0f32 / 3.).to_bits()
        );
        assert_eq!(row.rhs.to_bits(), (2.0f32 / 3.).to_bits());
        assert_eq!(bodies[0], zero()[0]);
        assert_eq!(bodies[1].linear, [0., -1.5, 0.]);
        row.solve(&mut bodies).unwrap();
        assert!((2. + bodies[1].linear[1]).abs() < 0.000001);
        let previous = bodies;
        row.solve(&mut bodies).unwrap();
        assert_eq!(bodies, previous);
    }
    #[test]
    fn preparation_deadzone_is_strict_and_preserves_negative_position_bias() {
        let mut c = constraint();
        c.correction = Correction::Position {
            factor: 0.5,
            deadzone: -1.,
            error: -1.,
        };
        let baseline = constraint().prepare(&properties(), &mut zero()).unwrap();
        assert_eq!(c.prepare(&properties(), &mut zero()).unwrap(), baseline);
        c.correction = Correction::Position {
            factor: 0.5,
            deadzone: -1.,
            error: -2.,
        };
        assert!(c.prepare(&properties(), &mut zero()).unwrap().rhs < 0.);
    }
    #[test]
    fn threshold_disables_the_row_but_does_not_discard_cached_seeding() {
        let c = constraint();
        let mut p = properties();
        p[1].inverse_mass = 0.0001;
        let mut bodies = zero();
        let row = c.prepare(&p, &mut bodies).unwrap();
        assert!(row.velocity_coefficients.into_iter().all(|v| v == 0.));
        assert_eq!(row.rhs, 0.);
        assert_eq!(row.feedback, 1.);
        assert_eq!(row.impulse, 0.5);
        assert_eq!(bodies[1].linear[1], -0.00005);
        p[1].inverse_mass = f32::from_bits(0.0001f32.to_bits() + 1);
        assert!(c.prepare(&p, &mut zero()).unwrap().velocity_coefficients[1] > 0.);
    }
    #[test]
    fn preparation_failures_never_publish_a_partial_seed() {
        for variant in 0..7 {
            let mut p = properties();
            let mut c = constraint();
            let expected = match variant {
                0 => {
                    c.body = 2;
                    Error::InvalidBody
                }
                1 => {
                    p[1].free_motion[5] = f32::NAN;
                    Error::NonFiniteInput
                }
                2 => {
                    c.lower = 11.;
                    Error::InvalidLimits
                }
                3 => {
                    c.cached_impulse = f32::MAX;
                    Error::UndefinedResult
                }
                4 => {
                    c.anchor[0] = f32::MAX;
                    p[1].center[0] = -f32::MAX;
                    Error::UndefinedResult
                }
                5 => {
                    c.inverse_dt = f32::MAX;
                    c.softness = 2.;
                    Error::UndefinedResult
                }
                _ => {
                    p[1].inverse_inertia = [[f32::MAX; 3]; 3];
                    c.anchor = [2., 0., -2.];
                    Error::UndefinedResult
                }
            };
            let mut bodies = zero();
            assert_eq!(c.prepare(&p, &mut bodies).unwrap_err(), expected);
            assert_eq!(bodies, zero());
        }
    }
    fn row() -> SurfaceRow {
        SurfaceRow {
            body: 0,
            velocity_coefficients: [0.; 6],
            impulse_response: [1.; 6],
            feedback: 1.,
            rhs: 2.,
            impulse: 0.,
            lower: -10.,
            upper: 10.,
        }
    }
    #[test]
    fn only_selected_body_changes_and_cached_impulse_is_not_applied_twice() {
        let untouched = BodyAccumulator {
            linear: [3.; 3],
            angular: [4.; 3],
        };
        let mut bodies = [
            BodyAccumulator {
                linear: [0.; 3],
                angular: [0.; 3],
            },
            untouched,
        ];
        let mut r = row();
        r.feedback = 0.;
        assert_eq!(r.solve(&mut bodies), Ok(2.));
        assert_eq!(r.solve(&mut bodies), Ok(0.));
        assert_eq!(bodies[0].linear, [2.; 3]);
        assert_eq!(bodies[0].angular, [2.; 3]);
        assert_eq!(bodies[1], untouched);
    }
    #[test]
    fn invalid_body_limits_and_overflow_do_not_commit() {
        let original = [BodyAccumulator {
            linear: [0.; 3],
            angular: [0.; 3],
        }];
        for variant in 0..5 {
            let mut r = row();
            let expected = match variant {
                0 => {
                    r.body = 1;
                    Error::InvalidBody
                }
                1 => {
                    r.lower = 11.;
                    Error::InvalidLimits
                }
                2 => {
                    r.feedback = f32::NAN;
                    Error::NonFiniteInput
                }
                3 => {
                    r.impulse_response[5] = f32::MAX;
                    Error::UndefinedResult
                }
                _ => {
                    r.rhs = f32::MAX;
                    r.impulse = f32::MAX;
                    Error::UndefinedResult
                }
            };
            let old_impulse = r.impulse;
            let mut bodies = original;
            assert_eq!(r.solve(&mut bodies), Err(expected));
            assert_eq!(bodies, original);
            assert_eq!(r.impulse, old_impulse);
        }
    }
    #[test]
    fn upper_signed_zero_wins_the_native_clamp() {
        let mut r = row();
        r.rhs = 0.;
        r.lower = 0.;
        r.upper = -0.;
        let mut bodies = [BodyAccumulator {
            linear: [0.; 3],
            angular: [0.; 3],
        }];
        r.solve(&mut bodies).unwrap();
        assert_eq!(r.impulse.to_bits(), (-0.0f32).to_bits());
    }
}
