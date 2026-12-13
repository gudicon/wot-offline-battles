//! Reviewed Gimlet intermediate callback, native 0x00f98100.
//! Field offsets identify the exact build's supplied state; descriptor/mode and
//! control producers remain external. No defaults or physical meanings are guessed.
use super::{Error, callbacks::LimitUpdate};

#[derive(Clone, Debug, PartialEq)]
pub struct Gimlet {
    pub constraint: Option<usize>,
    /// Native helper +0x18..+0x48, thirteen consecutive configured coefficients.
    pub coefficients: [f32; 13],
    /// Vehicle bytes +0x1c, +0x15, +0x16, +0x610, +0x730, in that order.
    pub vehicle_flags: [bool; 5],
    pub vehicle_word_04: u32,
    pub vehicle_scalar_08: f32,
    pub projection_vector: [f32; 3],
    pub projection_axis: [f32; 3],
    pub owner_mode_3c: f32,
    pub chassis_flag_111: bool,
    pub chassis_scalar_118: f32,
    pub chassis_mode_1cc: f32,
    pub chassis_mode_1bc: f32,
    /// Track +0x3b0 values, distinct from the report loads at +0x3a0.
    pub track_factors: Vec<f32>,
    /// Control-record byte +0xd; the native empty-list fold starts at true.
    pub control_bits: Vec<bool>,
}

fn finite(values: impl IntoIterator<Item = f32>) -> Result<(), Error> {
    if values.into_iter().all(f32::is_finite) {
        Ok(())
    } else {
        Err(Error::NonFiniteInput)
    }
}
fn result(value: f32) -> Result<f32, Error> {
    if value.is_finite() {
        Ok(value)
    } else {
        Err(Error::UndefinedResult)
    }
}
fn minss(a: f32, b: f32) -> f32 {
    if a < b { a } else { b }
}

/// Native 0x00f979a0, including descending intervals and the strict small-span
/// branch's PC53 x87 midpoint, narrowed by the callback's following FSTP.
fn interpolate(x: f32, start: f32, end: f32, first: f32, last: f32) -> Result<f32, Error> {
    finite([x, start, end, first, last])?;
    let span = result(end - start)?;
    if span.abs() < 1e-8_f32 {
        return result(((f64::from(first) + f64::from(last)) * 0.5) as f32);
    }
    let clamped = if end > start {
        if start > x { start } else { minss(x, end) }
    } else if end > x {
        end
    } else {
        minss(x, start)
    };
    result((((clamped - start) * (last - first)) / span) + first)
}

impl Gimlet {
    fn coefficient(&self, index: usize) -> Result<f32, Error> {
        let value = self.coefficients[index];
        finite([value])?;
        Ok(value)
    }
    fn variable_coefficient(&self) -> Result<f32, Error> {
        let c = &self.coefficients;
        finite(
            c[3..]
                .iter()
                .copied()
                .chain([self.vehicle_scalar_08, self.owner_mode_3c])
                .chain(self.projection_vector)
                .chain(self.projection_axis),
        )?;
        // These first two interpolations are independent. Their results become
        // the last and first ordinates, respectively, of the projection blend.
        let last = interpolate(
            self.vehicle_scalar_08,
            c[5],
            result(c[5] + c[6])?,
            c[9],
            c[10],
        )?;
        let first = interpolate(
            self.vehicle_scalar_08,
            c[3],
            result(c[3] + c[4])?,
            c[7],
            c[8],
        )?;
        // Native 0x00f97940 sums Y, X, Z products at the reviewed PC53 width,
        // then the caller narrows to float32 before abs and interpolation.
        let projected = (((f64::from(self.projection_vector[1])
            * f64::from(self.projection_axis[1]))
            + (f64::from(self.projection_vector[0]) * f64::from(self.projection_axis[0])))
            + (f64::from(self.projection_vector[2]) * f64::from(self.projection_axis[2])))
            as f32;
        interpolate(
            result(projected)?.abs(),
            result(c[11] * self.owner_mode_3c)?,
            result(c[12] * self.owner_mode_3c)?,
            first,
            last,
        )
    }
    pub fn evaluate(&self, track_loads: &[f32]) -> Result<Option<LimitUpdate>, Error> {
        let Some(constraint) = self.constraint else {
            return Ok(None);
        };
        let mut sides = [0_f32; 2];
        for pair in track_loads.chunks_exact(2) {
            finite(pair.iter().copied())?;
            sides[0] += pair[0];
            sides[1] += pair[1];
        }
        let load = result(sides[0] + sides[1])?;
        let [flag_1c, flag_15, flag_16, flag_610, flag_730] = self.vehicle_flags;
        if self.chassis_flag_111 {
            finite([self.chassis_mode_1cc, self.chassis_scalar_118])?;
            if self.chassis_mode_1cc > self.chassis_scalar_118.abs() && !flag_730 {
                finite([self.chassis_mode_1bc])?;
                let bound = result(self.chassis_mode_1bc * load)?;
                if bound < 0. {
                    return Err(Error::InvalidLimits);
                }
                return Ok(Some(LimitUpdate {
                    constraint,
                    lower: -bound,
                    upper: bound,
                }));
            }
        }
        let scaled = if flag_610 && !flag_16 {
            0.
        } else {
            let coefficient = if flag_610 {
                self.coefficient(0)?
            } else if !flag_16 {
                self.coefficient(2)?
            } else if self.vehicle_word_04 != 0 {
                self.coefficient(1)?
            } else {
                self.variable_coefficient()?
            };
            result(coefficient * load)?
        };
        if self.track_factors.len() != track_loads.len() {
            return Err(Error::InvalidBody);
        }
        finite(self.track_factors.iter().copied())?;
        let average = result(
            self.track_factors
                .iter()
                .copied()
                .fold(0_f32, |sum, v| sum + v)
                / self.track_factors.len() as f32,
        )?;
        let force = result(average * scaled)?;
        let bound = if self.control_bits.iter().all(|&value| value) {
            force
        } else {
            0.
        };
        if bound < 0. {
            return Err(Error::InvalidLimits);
        }
        let (lower, upper) = if !flag_16 {
            (-bound, bound)
        } else if flag_1c == flag_15 {
            (0., bound)
        } else {
            (-bound, 0.)
        };
        Ok(Some(LimitUpdate {
            constraint,
            lower,
            upper,
        }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn helper() -> Gimlet {
        Gimlet {
            constraint: Some(0),
            coefficients: [1.; 13],
            vehicle_flags: [false; 5],
            vehicle_word_04: 0,
            vehicle_scalar_08: 2.,
            projection_vector: [0.25, 0., 0.],
            projection_axis: [1., 0., 0.],
            owner_mode_3c: 1.,
            chassis_flag_111: false,
            chassis_scalar_118: 0.,
            chassis_mode_1cc: 1.,
            chassis_mode_1bc: 2.,
            track_factors: vec![1., 1.],
            control_bits: vec![true, true],
        }
    }
    #[test]
    fn an_unbound_helper_does_not_read_numeric_state() {
        let mut h = helper();
        h.constraint = None;
        h.coefficients = [f32::NAN; 13];
        h.track_factors.clear();
        assert_eq!(h.evaluate(&[f32::NAN]), Ok(None));
    }
    #[test]
    fn the_locked_branch_bypasses_profiles_and_track_factor_averaging() {
        let mut h = helper();
        h.chassis_flag_111 = true;
        h.coefficients = [f32::NAN; 13];
        h.track_factors.clear();
        assert_eq!(
            h.evaluate(&[1., 2.]).unwrap(),
            Some(LimitUpdate {
                constraint: 0,
                lower: -6.,
                upper: 6.
            })
        );
    }
    #[test]
    fn independent_profiles_feed_the_projected_velocity_blend() {
        let mut h = helper();
        h.vehicle_flags[2] = true;
        h.coefficients = [1., 1., 1., 1., 1., 1., 1., 7., 9., 3., 5., 0., 1.];
        assert_eq!(
            h.evaluate(&[1., 1.]).unwrap(),
            Some(LimitUpdate {
                constraint: 0,
                lower: 0.,
                upper: 16.
            })
        );
        h.vehicle_flags[0] = true;
        assert_eq!(
            h.evaluate(&[1., 1.]).unwrap(),
            Some(LimitUpdate {
                constraint: 0,
                lower: -16.,
                upper: 0.
            })
        );
        h.control_bits[0] = false;
        let limits = h.evaluate(&[1., 1.]).unwrap().unwrap();
        assert_eq!(limits.lower.to_bits(), (-0.0f32).to_bits());
        assert_eq!(limits.upper.to_bits(), 0.0f32.to_bits());
    }
    #[test]
    fn interpolation_preserves_descending_intervals_and_wide_midpoints() {
        assert_eq!(interpolate(0.25, 1., 0., 3., 7.), Ok(6.));
        assert_eq!(interpolate(0., 1., 1., f32::MAX, f32::MAX), Ok(f32::MAX));
        assert_eq!(interpolate(2., 0., 1., 3., 7.), Ok(7.));
    }
    #[test]
    fn invalid_used_state_is_an_explicit_failure() {
        let mut h = helper();
        h.track_factors.clear();
        assert_eq!(h.evaluate(&[1., 1.]), Err(Error::InvalidBody));
        h.track_factors = vec![1., f32::NAN];
        assert_eq!(h.evaluate(&[1., 1.]), Err(Error::NonFiniteInput));
        h.track_factors.clear();
        assert_eq!(h.evaluate(&[]), Err(Error::UndefinedResult));
    }
}
