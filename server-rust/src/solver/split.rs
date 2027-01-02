//! Type-2 prepared rows in world+0x4c/+0x64 of native 0x00f73c20.
//! Main and split correction channels share coefficients and response, but
//! have separate RHS/cache state. Contact generation and scheduling are external.
use super::native_reciprocal;
use super::prepare::{BodyProperties, Constraint, Correction};
use super::surface::SurfaceConstraint;
use super::{BodyAccumulator, Error, Limits, Row, surface::SurfaceRow};

fn split_rhs(correction: Correction, inverse_dt: f32, inverse: f32) -> Result<f32, Error> {
    let value = match correction {
        Correction::None => 0.,
        Correction::Position {
            factor,
            deadzone,
            error,
        } => {
            if ![factor, deadzone, error].into_iter().all(f32::is_finite) {
                return Err(Error::NonFiniteInput);
            }
            if error.abs() > deadzone.abs() {
                (((inverse_dt * inverse_dt) * factor) * error) * inverse
            } else {
                0.
            }
        }
    };
    if value.is_finite() {
        Ok(value)
    } else {
        Err(Error::UndefinedResult)
    }
}

fn jacobian(axis: [f32; 3], anchor: [f32; 3], center: [f32; 3]) -> [f32; 6] {
    let arm: [f32; 3] = std::array::from_fn(|i| anchor[i] - center[i]);
    [
        -axis[0],
        -axis[1],
        -axis[2],
        axis[1] * arm[2] - axis[2] * arm[1],
        arm[0] * axis[2] - arm[2] * axis[0],
        axis[0] * arm[1] - arm[0] * axis[1],
    ]
}

#[derive(Clone, Debug, PartialEq)]
pub struct SplitSurfaceRow {
    pub main: SurfaceRow,
    pub rhs: f32,
    pub feedback: f32,
    pub impulse: f32,
}

impl SplitSurfaceRow {
    /// Prepare native type 2. The supplied correction becomes split-position
    /// bias; the main channel receives only the free-motion projection.
    /// Cached impulse seeds main corrections once; split cache starts at zero.
    /// All seeding is committed only after both channels have valid coefficients.
    pub fn prepare(
        constraint: &SurfaceConstraint,
        properties: &[BodyProperties],
        accumulators: &mut [BodyAccumulator],
    ) -> Result<Self, Error> {
        let index = constraint.body;
        let properties = [properties.get(index).ok_or(Error::InvalidBody)?.clone()];
        let mut candidate = [*accumulators.get(index).ok_or(Error::InvalidBody)?];
        let mut base = constraint.clone();
        base.body = 0;
        base.correction = Correction::None;
        let mut main = base.prepare(&properties, &mut candidate)?;
        let jacobian = jacobian(base.axis, base.anchor, properties[0].center);
        let response = main.impulse_response;
        let mut diagonal = (jacobian[1] * response[1]) + (jacobian[0] * response[0]);
        for i in 2..6 {
            diagonal += jacobian[i] * response[i];
        }
        diagonal += base.softness * base.inverse_dt;
        let inverse = if diagonal.abs() > 0.0001 {
            1. / diagonal
        } else {
            0.
        };
        let rhs = split_rhs(constraint.correction, base.inverse_dt, inverse)?;
        main.body = index;
        let result = Self {
            feedback: main.feedback,
            main,
            rhs,
            impulse: 0.,
        };
        accumulators[index] = candidate[0];
        Ok(result)
    }

    /// Solve both correction channels without publishing a partial row.
    pub fn solve(
        &mut self,
        accumulators: &mut [BodyAccumulator],
        split_accumulators: &mut [BodyAccumulator],
    ) -> Result<(f32, f32), Error> {
        let index = self.main.body;
        let mut main = [*accumulators.get(index).ok_or(Error::InvalidBody)?];
        let mut split = [*split_accumulators.get(index).ok_or(Error::InvalidBody)?];
        let mut main_row = self.main.clone();
        main_row.body = 0;
        let mut split_row = SurfaceRow {
            body: 0,
            rhs: self.rhs,
            feedback: self.feedback,
            impulse: self.impulse,
            ..main_row.clone()
        };
        let main_delta = main_row.solve(&mut main)?;
        let split_delta = split_row.solve(&mut split)?;
        accumulators[index] = main[0];
        split_accumulators[index] = split[0];
        self.main.impulse = main_row.impulse;
        self.impulse = split_row.impulse;
        Ok((main_delta, split_delta))
    }
}

#[derive(Clone, Debug)]
pub struct SplitRow {
    pub main: Row,
    pub rhs: f32,
    pub impulse: f32,
}

impl SplitRow {
    /// Prepare native type 2 using the two-body RCPPS profile. The correction
    /// becomes split bias, main RHS has no position bias, and split cache is zero.
    /// The native prepared split-feedback value is not consumed by this executor.
    pub fn prepare(
        constraint: &Constraint,
        properties: &[BodyProperties],
        accumulators: &mut [BodyAccumulator],
    ) -> Result<Self, Error> {
        let a = constraint.body_a;
        let b = constraint.body_b;
        if a == b {
            return Err(Error::SameBody);
        }
        if !matches!(constraint.limits, Limits::Bounded { .. }) {
            return Err(Error::InvalidLimits);
        }
        let properties = [
            properties.get(a).ok_or(Error::InvalidBody)?.clone(),
            properties.get(b).ok_or(Error::InvalidBody)?.clone(),
        ];
        let mut candidate = [
            *accumulators.get(a).ok_or(Error::InvalidBody)?,
            *accumulators.get(b).ok_or(Error::InvalidBody)?,
        ];
        let mut base = constraint.clone();
        base.body_a = 0;
        base.body_b = 1;
        base.correction = Correction::None;
        let mut main = base.prepare(&properties, &mut candidate)?;
        let a_jacobian = jacobian(base.axis, base.anchor_a, properties[0].center);
        let arm_b: [f32; 3] = std::array::from_fn(|i| base.anchor_b[i] - properties[1].center[i]);
        let b_jacobian = [
            base.axis[0],
            base.axis[1],
            base.axis[2],
            arm_b[1] * base.axis[2] - arm_b[2] * base.axis[1],
            arm_b[2] * base.axis[0] - arm_b[0] * base.axis[2],
            arm_b[0] * base.axis[1] - arm_b[1] * base.axis[0],
        ];
        let jacobian: [f32; 12] = std::array::from_fn(|i| {
            if i < 6 {
                a_jacobian[i]
            } else {
                b_jacobian[i - 6]
            }
        });
        let response = main.impulse_response;
        let lanes: [f32; 4] = std::array::from_fn(|i| {
            ((response[i + 8] * jacobian[i + 8]) + (response[i] * jacobian[i]))
                + (response[i + 4] * jacobian[i + 4])
        });
        let diagonal =
            ((lanes[3] + lanes[1]) + (lanes[2] + lanes[0])) + (base.softness * base.inverse_dt);
        let inverse = if diagonal.abs() > 0.0001 {
            native_reciprocal(diagonal)?
        } else {
            0.
        };
        let rhs = split_rhs(constraint.correction, base.inverse_dt, inverse)?;
        main.body_a = a;
        main.body_b = b;
        let result = Self {
            main,
            rhs,
            impulse: 0.,
        };
        accumulators[a] = candidate[0];
        accumulators[b] = candidate[1];
        Ok(result)
    }

    /// Two-body split projection deliberately has no feedback parameter.
    /// Native MOVSS at 0x00f7424a zeros the upper lanes before SHUFPS 0x55,
    /// so the old split impulse is multiplied by positive zero, not row+0x74.
    /// Preserve that multiplication (including signed zero) through Row::solve.
    /// Failure in either channel changes neither channel nor either cache.
    pub fn solve(
        &mut self,
        accumulators: &mut [BodyAccumulator],
        split_accumulators: &mut [BodyAccumulator],
    ) -> Result<(f32, f32), Error> {
        let a = self.main.body_a;
        let b = self.main.body_b;
        if a == b {
            return Err(Error::SameBody);
        }
        if !matches!(self.main.limits, Limits::Bounded { .. }) {
            return Err(Error::InvalidLimits);
        }
        let mut main = [
            *accumulators.get(a).ok_or(Error::InvalidBody)?,
            *accumulators.get(b).ok_or(Error::InvalidBody)?,
        ];
        let mut split = [
            *split_accumulators.get(a).ok_or(Error::InvalidBody)?,
            *split_accumulators.get(b).ok_or(Error::InvalidBody)?,
        ];
        let mut main_row = self.main.clone();
        main_row.body_a = 0;
        main_row.body_b = 1;
        let mut split_row = Row {
            rhs: self.rhs,
            feedback: 0.,
            impulse: self.impulse,
            ..main_row.clone()
        };
        let main_delta = main_row.solve(&mut main)?;
        let split_delta = split_row.solve(&mut split)?;
        accumulators[a] = main[0];
        accumulators[b] = main[1];
        split_accumulators[a] = split[0];
        split_accumulators[b] = split[1];
        self.main.impulse = main_row.impulse;
        self.impulse = split_row.impulse;
        Ok((main_delta, split_delta))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn properties() -> [BodyProperties; 2] {
        std::array::from_fn(|i| BodyProperties {
            center: [0.; 3],
            inverse_mass: 1.,
            inverse_inertia: [[1., 0., 0.], [0., 1., 0.], [0., 0., 1.]],
            free_motion: if i == 0 {
                [0., 2., 0., 0., 0., 0.]
            } else {
                [0.; 6]
            },
        })
    }
    fn surface_constraint() -> SurfaceConstraint {
        SurfaceConstraint {
            body: 0,
            axis: [0., 1., 0.],
            anchor: [0.; 3],
            inverse_dt: 30.,
            softness: 0.,
            cached_impulse: 0.5,
            lower: -10.,
            upper: 10.,
            correction: Correction::Position {
                factor: 0.5,
                deadzone: 0.,
                error: 2.,
            },
        }
    }
    #[test]
    fn type_two_preparation_separates_position_bias_from_physical_free_motion() {
        let mut accumulators = [correction(0.); 2];
        let row = SplitSurfaceRow::prepare(&surface_constraint(), &properties(), &mut accumulators)
            .unwrap();
        assert_eq!(row.main.rhs, 2.);
        assert_eq!(row.rhs, 900.);
        assert_eq!(row.impulse.to_bits(), 0);
        assert_eq!(row.feedback, row.main.feedback);
        assert_eq!(accumulators[0].linear, [0., -0.5, 0.]);
        assert_eq!(accumulators[1], correction(0.));
        let c = surface_constraint();
        let pair = Constraint {
            body_a: 0,
            body_b: 1,
            axis: c.axis,
            anchor_a: c.anchor,
            anchor_b: c.anchor,
            inverse_dt: c.inverse_dt,
            softness: c.softness,
            cached_impulse: c.cached_impulse,
            correction: c.correction,
            limits: Limits::Bounded {
                lower: c.lower,
                upper: c.upper,
            },
        };
        let row = SplitRow::prepare(&pair, &properties(), &mut [correction(0.); 2]).unwrap();
        let inverse = native_reciprocal(2.).unwrap();
        assert_eq!(row.main.rhs, 2. * inverse);
        assert_eq!(row.rhs, 900. * inverse);
        assert_eq!(row.impulse.to_bits(), 0);
    }
    #[test]
    fn failed_type_two_bias_never_publishes_the_main_warm_start() {
        for correction in [
            Correction::Position {
                factor: f32::NAN,
                deadzone: 0.,
                error: 2.,
            },
            Correction::Position {
                factor: f32::MAX,
                deadzone: 0.,
                error: 2.,
            },
        ] {
            let mut c = surface_constraint();
            c.correction = correction;
            let mut accumulators = [correction_zero(); 2];
            assert!(SplitSurfaceRow::prepare(&c, &properties(), &mut accumulators).is_err());
            assert_eq!(accumulators, [correction_zero(); 2]);
            let pair = Constraint {
                body_a: 0,
                body_b: 1,
                axis: c.axis,
                anchor_a: c.anchor,
                anchor_b: c.anchor,
                inverse_dt: c.inverse_dt,
                softness: c.softness,
                cached_impulse: c.cached_impulse,
                correction: c.correction,
                limits: Limits::Bounded {
                    lower: c.lower,
                    upper: c.upper,
                },
            };
            assert!(SplitRow::prepare(&pair, &properties(), &mut accumulators).is_err());
            assert_eq!(accumulators, [correction_zero(); 2]);
        }
    }
    fn correction_zero() -> BodyAccumulator {
        correction(0.)
    }
    fn correction(x: f32) -> BodyAccumulator {
        BodyAccumulator {
            linear: [x, 0., 0.],
            angular: [0.; 3],
        }
    }
    fn row() -> SplitRow {
        SplitRow {
            main: Row {
                body_a: 0,
                body_b: 1,
                velocity_coefficients: [-1., 0., 0., 0., 0., 0., 0., 0., 0., 0., 0., 0.],
                impulse_response: [1., 0., 0., 0., 0., 0., 0., 0., 0., 0., 0., 0.],
                rhs: 0.,
                feedback: 1.,
                impulse: 0.,
                limits: Limits::Bounded {
                    lower: -100.,
                    upper: 100.,
                },
            },
            rhs: 2.,
            impulse: 1.5,
        }
    }
    #[test]
    fn two_body_split_keeps_native_zero_feedback_and_channels_separate() {
        let mut row = row();
        let mut main = [correction(0.); 2];
        let mut split = [correction(1.), correction(0.)];
        assert_eq!(row.solve(&mut main, &mut split), Ok((0., -0.5)));
        assert_eq!(row.impulse, 1.);
        assert_eq!(main, [correction(0.); 2]);
        assert_eq!(split, [correction(0.5), correction(0.)]);
    }
    #[test]
    fn a_split_failure_rolls_back_the_successful_main_sweep_and_caches() {
        let mut row = row();
        row.main.rhs = 1.;
        row.rhs = f32::INFINITY;
        let original_row = row.clone();
        let mut main = [correction(0.); 2];
        let mut split = [correction(1.), correction(0.)];
        assert_eq!(row.solve(&mut main, &mut split), Err(Error::NonFiniteInput));
        assert_eq!(row.main.impulse, original_row.main.impulse);
        assert_eq!(row.impulse, original_row.impulse);
        assert_eq!(main, [correction(0.); 2]);
        assert_eq!(split, [correction(1.), correction(0.)]);
    }
    #[test]
    fn one_body_split_uses_its_feedback_without_changing_unrelated_bodies() {
        let mut row = SplitSurfaceRow {
            main: SurfaceRow {
                body: 1,
                velocity_coefficients: [0.; 6],
                impulse_response: [1., 0., 0., 0., 0., 0.],
                rhs: 0.,
                feedback: 1.,
                impulse: 0.,
                lower: -10.,
                upper: 10.,
            },
            rhs: 2.,
            feedback: 0.5,
            impulse: 1.,
        };
        let mut main = [correction(7.), correction(0.)];
        let mut split = [correction(9.), correction(0.)];
        assert_eq!(row.solve(&mut main, &mut split), Ok((0., 1.5)));
        assert_eq!(row.impulse, 2.5);
        assert_eq!(main, [correction(7.), correction(0.)]);
        assert_eq!(split, [correction(9.), correction(1.5)]);
        row.rhs = f32::MAX;
        row.feedback = f32::MAX;
        let before_main = main;
        let before_split = split;
        assert_eq!(
            row.solve(&mut main, &mut split),
            Err(Error::UndefinedResult)
        );
        assert_eq!(main, before_main);
        assert_eq!(split, before_split);
    }
}
