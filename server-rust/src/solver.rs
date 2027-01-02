//! #1513 prepared-row impulse sweeps, not a complete world solver.
//!
//! The prepare module covers reviewed type-0/type-1 row construction. Body
//! registration arithmetic is in body. Full warm-start lifecycle, split-position
//! passes and pose integration remain separate contracts.
//! All vectors and coefficients must already be in the native physics frame.
//! Surface rows have a separate one-body kernel; pass scheduling is two-body only.
pub mod cache;
pub mod callbacks;
pub mod contact;
pub mod friction;
pub mod gimlet;
pub mod helpers;
pub mod mixed;
pub mod owner;
pub mod passes;
pub mod prepare;
pub mod rail;
pub mod split;
pub mod surface;

/// Native linear/angular acceleration corrections. The body motion arithmetic
/// multiplies these by dt; these are not world velocities or poses.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BodyAccumulator {
    pub linear: [f32; 3],
    pub angular: [f32; 3],
}

#[cfg(test)]
mod tests {
    use super::*;
    fn velocity(y: f32) -> BodyAccumulator {
        BodyAccumulator {
            linear: [0., y, 0.],
            angular: [0.; 3],
        }
    }
    fn row(a: usize, b: usize) -> Row {
        let mut velocity_coefficients = [0.; 12];
        velocity_coefficients[1] = 0.5;
        velocity_coefficients[7] = -0.5;
        let mut impulse_response = [0.; 12];
        impulse_response[1] = -1.;
        impulse_response[7] = 1.;
        Row {
            body_a: a,
            body_b: b,
            velocity_coefficients,
            impulse_response,
            rhs: 0.,
            feedback: 1.,
            impulse: 0.,
            limits: Limits::Unbounded,
        }
    }

    #[test]
    fn a_centered_two_body_row_preserves_momentum_and_converges_without_double_applying() {
        let mut bodies = [velocity(2.), velocity(0.)];
        let mut r = row(0, 1);
        assert_eq!(r.solve(&mut bodies), Ok(1.));
        assert_eq!(bodies, [velocity(1.), velocity(1.)]);
        assert_eq!(r.solve(&mut bodies), Ok(0.));
        assert_eq!(bodies, [velocity(1.), velocity(1.)]);
        assert_eq!(r.impulse, 1.);
    }

    #[test]
    fn bounds_limit_accumulated_impulse_and_apply_only_its_delta() {
        let mut bodies = [velocity(2.), velocity(0.)];
        let mut r = row(0, 1);
        r.limits = Limits::Bounded {
            lower: 0.,
            upper: 0.25,
        };
        assert_eq!(r.solve(&mut bodies), Ok(0.25));
        assert_eq!(bodies, [velocity(1.75), velocity(0.25)]);
        assert_eq!(r.solve(&mut bodies), Ok(0.));
        assert_eq!(bodies, [velocity(1.75), velocity(0.25)]);
    }

    #[test]
    fn sequential_rows_share_updated_body_velocities() {
        let mut bodies = [velocity(3.), velocity(0.), velocity(0.)];
        row(0, 1).solve(&mut bodies).unwrap();
        row(1, 2).solve(&mut bodies).unwrap();
        assert_eq!(bodies, [velocity(1.5), velocity(0.75), velocity(0.75)]);
        let mut reversed = [velocity(3.), velocity(0.), velocity(0.)];
        row(1, 2).solve(&mut reversed).unwrap();
        row(0, 1).solve(&mut reversed).unwrap();
        assert_eq!(reversed, [velocity(1.5), velocity(1.5), velocity(0.)]);
    }

    #[test]
    fn invalid_rows_leave_bodies_and_cached_impulse_unchanged() {
        let initial = [velocity(2.), velocity(0.)];
        let mut invalid = [row(0, 2), row(0, 0), row(0, 1), row(0, 1), row(0, 1)];
        invalid[2].limits = Limits::Bounded {
            lower: 2.,
            upper: 1.,
        };
        invalid[3].rhs = f32::NAN;
        invalid[4].impulse_response[1] = f32::MAX;
        invalid[4].rhs = f32::MAX;
        for (mut r, expected) in invalid.into_iter().zip([
            Error::InvalidBody,
            Error::SameBody,
            Error::InvalidLimits,
            Error::NonFiniteInput,
            Error::UndefinedResult,
        ]) {
            let mut bodies = initial;
            let impulse = r.impulse.to_bits();
            assert_eq!(r.solve(&mut bodies), Err(expected));
            assert_eq!(r.impulse.to_bits(), impulse);
            assert_eq!(bodies, initial);
            // A subsequent valid row is still usable after the local failure.
            assert_eq!(row(0, 1).solve(&mut bodies), Ok(1.));
        }
    }
}

#[derive(Clone, Copy, Debug)]
pub enum Limits {
    Unbounded,
    Bounded { lower: f32, upper: f32 },
}

/// Coefficients are packed as A.linear, A.angular, B.linear, B.angular.
/// These are the already-prepared native row arrays, not raw Jacobians.
/// Supplied velocities and cached impulse must already have a coherent
/// warm-start state; solving a row does not initialize that state.
#[derive(Clone, Debug)]
pub struct Row {
    pub body_a: usize,
    pub body_b: usize,
    pub velocity_coefficients: [f32; 12],
    pub impulse_response: [f32; 12],
    pub rhs: f32,
    pub feedback: f32,
    pub impulse: f32,
    pub limits: Limits,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Error {
    InvalidBody,
    InvalidConstraint,
    MissingMaterial,
    SameBody,
    InvalidLimits,
    NonFiniteInput,
    UndefinedResult,
    UnsupportedArchitecture,
    InvalidTimeStep,
    NativeMotionLimit,
    UnsupportedFpuState,
    InvalidIterations,
    WorkBudgetExceeded,
}

/// Execute the host's RCPPS approximation, including native special values.
/// There is deliberately no ordinary-division fallback on other architectures.
pub fn native_reciprocal(value: f32) -> Result<f32, Error> {
    #[cfg(target_arch = "x86_64")]
    {
        use std::arch::x86_64::{_mm_cvtss_f32, _mm_rcp_ps, _mm_set1_ps};
        // SAFETY: SSE is guaranteed on x86_64; no pointers or memory operands.
        Ok(unsafe { _mm_cvtss_f32(_mm_rcp_ps(_mm_set1_ps(value))) })
    }
    #[cfg(not(target_arch = "x86_64"))]
    {
        let _ = value;
        Err(Error::UnsupportedArchitecture)
    }
}

impl Row {
    /// One unbounded (0x00f73ea0) or bounded (0x00f73d70) row update.
    /// Later rows see these updated corrections, preserving sequential coupling.
    /// A failed row leaves both bodies and its cached impulse unchanged.
    pub fn solve(&mut self, bodies: &mut [BodyAccumulator]) -> Result<f32, Error> {
        let a = *bodies.get(self.body_a).ok_or(Error::InvalidBody)?;
        let b = *bodies.get(self.body_b).ok_or(Error::InvalidBody)?;
        if self.body_a == self.body_b {
            return Err(Error::SameBody);
        }
        let velocity: [f32; 12] = std::array::from_fn(|i| match i {
            0..=2 => a.linear[i],
            3..=5 => a.angular[i - 3],
            6..=8 => b.linear[i - 6],
            _ => b.angular[i - 9],
        });
        if !velocity
            .into_iter()
            .chain(self.velocity_coefficients)
            .chain(self.impulse_response)
            .chain([self.rhs, self.feedback, self.impulse])
            .all(f32::is_finite)
        {
            return Err(Error::NonFiniteInput);
        }
        if let Limits::Bounded { lower, upper } = self.limits {
            if !lower.is_finite() || !upper.is_finite() || lower > upper {
                return Err(Error::InvalidLimits);
            }
        }
        // SSE multiplies three four-lane groups, adds group 2 to group 0,
        // then group 1. SHUFPS 0x4e/0xb1 fixes the horizontal reduction order.
        let lanes: [f32; 4] = std::array::from_fn(|i| {
            let first = self.velocity_coefficients[i] * velocity[i];
            let last = self.velocity_coefficients[i + 8] * velocity[i + 8];
            let middle = self.velocity_coefficients[i + 4] * velocity[i + 4];
            (last + first) + middle
        });
        let projected = (lanes[3] + lanes[1]) + (lanes[2] + lanes[0]);
        let candidate = (self.rhs + (self.impulse * self.feedback)) + projected;
        if !candidate.is_finite() {
            return Err(Error::UndefinedResult);
        }
        let impulse = match self.limits {
            Limits::Unbounded => candidate,
            Limits::Bounded { lower, upper } => {
                // MINSS then MAXSS return operand 2 on equal values, including
                // opposite signed zero. Rust min/max do not promise that rule.
                let high = if candidate < upper { candidate } else { upper };
                if high > lower { high } else { lower }
            }
        };
        let delta = impulse - self.impulse;
        let next: [f32; 12] =
            std::array::from_fn(|i| (delta * self.impulse_response[i]) + velocity[i]);
        if !delta.is_finite() || !next.into_iter().all(f32::is_finite) {
            return Err(Error::UndefinedResult);
        }
        bodies[self.body_a] = BodyAccumulator {
            linear: next[0..3].try_into().unwrap(),
            angular: next[3..6].try_into().unwrap(),
        };
        bodies[self.body_b] = BodyAccumulator {
            linear: next[6..9].try_into().unwrap(),
            angular: next[9..12].try_into().unwrap(),
        };
        self.impulse = impulse;
        Ok(delta)
    }
}
