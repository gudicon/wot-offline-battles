//! Prepared one-body bounded row in world+0x40, native 0x00f73ca0.
//! Contact generation, preparation, warm seeding and world scheduling are external.
use super::{BodyAccumulator, Error};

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
