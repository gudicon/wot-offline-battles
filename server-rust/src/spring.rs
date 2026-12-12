//! Isolated #1513 spring arithmetic, not a contact or rigid-body solver.
//!
//! Inputs are the native float32 fields/residuals, with no inferred conversion
//! from kilograms, probe fractions or gravity. See COMPATIBILITY_REVIEW.md.

#[derive(Clone, Copy, Debug)]
pub struct Spring {
    pub stiffness0: f32,
    pub stiffness1: f32,
    pub factor: f32,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ConstraintTerms {
    pub inverse: f32,
    pub bias: f32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Error {
    NonFiniteInput,
    UndefinedResult,
}

impl Spring {
    fn validate(self, extra: &[f32]) -> Result<(), Error> {
        if [self.stiffness0, self.stiffness1, self.factor]
            .iter()
            .chain(extra)
            .all(|v| v.is_finite())
        {
            Ok(())
        } else {
            Err(Error::NonFiniteInput)
        }
    }

    /// 0x00f82200: native static compression, narrowed to float32 on return.
    /// `load_scale` is the caller's field at this+0x64; its physical units and
    /// producer are unresolved. Do not substitute vehicle mass or weight.
    pub fn static_compression(self, load_scale: f32, load_share: f32) -> Result<f32, Error> {
        self.validate(&[load_scale, load_share])?;
        let load = load_scale * load_share;
        let linear = self.stiffness0 * self.factor;
        let quadratic = self.stiffness1 * self.factor;
        let value = if self.stiffness1 > 0.01_f32 {
            // Preserve SSE order and cancellation, rather than rationalizing
            // the quadratic root or fusing its multiply/add instructions.
            let discriminant = ((quadratic * 4.) * load) + (linear * linear);
            let scale = 0.5 / quadratic;
            (discriminant.sqrt() - linear) * scale
        } else {
            // Original x87 FDIV uses float32 operands, then caller FSTP narrows.
            (f64::from(load) / f64::from(linear)) as f32
        };
        if value.is_finite() {
            Ok(value)
        } else {
            Err(Error::UndefinedResult)
        }
    }

    /// 0x00f87cf1..0x00f87dc0: implicit spring row coefficients. Compression
    /// is the caller's already-computed residual, not a chassis probe fraction.
    /// The returned values are solver coefficients, not an applied force.
    pub fn constraint_terms(
        self,
        damping: f32,
        compression: f32,
        dt: f32,
    ) -> Result<ConstraintTerms, Error> {
        self.validate(&[damping, compression, dt])?;
        let base = if compression > 0. {
            (self.stiffness1 * compression) + self.stiffness0
        } else {
            self.stiffness0
        };
        let effective = base * self.factor;
        let timed = dt * effective;
        let inverse = 1. / (damping + timed);
        let bias = timed * inverse;
        if inverse.is_finite() && bias.is_finite() {
            Ok(ConstraintTerms { inverse, bias })
        } else {
            Err(Error::UndefinedResult)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn spring() -> Spring {
        Spring {
            stiffness0: 1.,
            stiffness1: 1.,
            factor: 1.,
        }
    }

    #[test]
    fn selected_original_x86_outputs_match_exact_bits() {
        // Captured from the original image through the bounded audit tool.
        let s = Spring {
            stiffness0: f32::from_bits(0x419224c5),
            stiffness1: f32::from_bits(0x40805ce5),
            factor: f32::from_bits(0x3f048952),
        };
        assert_eq!(
            s.static_compression(f32::from_bits(0x420202be), f32::from_bits(0x41071fab))
                .unwrap()
                .to_bits(),
            1092032117
        );
        let s = Spring {
            stiffness0: f32::from_bits(0x3fb5920b),
            stiffness1: f32::from_bits(0x3e46992e),
            factor: f32::from_bits(0x3fd3a526),
        };
        let terms = s
            .constraint_terms(
                f32::from_bits(0x3fd41121),
                f32::from_bits(0x3fb1da57),
                f32::from_bits(0x3d7202d1),
            )
            .unwrap();
        assert_eq!(
            [terms.inverse.to_bits(), terms.bias.to_bits()],
            [1057785738, 1035560364]
        );
    }

    #[test]
    fn threshold_tests_raw_stiffness_before_factor() {
        let threshold = 0.01_f32;
        let mut s = Spring {
            stiffness1: threshold,
            factor: 100.,
            ..spring()
        };
        assert_eq!(s.static_compression(100., 1.).unwrap(), 1.);
        s.stiffness1 = f32::from_bits(threshold.to_bits() + 1);
        assert!(s.static_compression(100., 1.).unwrap() < 1.);
    }

    #[test]
    fn native_root_keeps_small_load_cancellation() {
        assert_eq!(spring().static_compression(1., 1e-9).unwrap().to_bits(), 0);
    }

    #[test]
    fn nonpositive_compression_uses_base_stiffness_and_zero_step_is_defined() {
        let s = spring();
        assert_eq!(
            s.constraint_terms(0.2, -1., 1. / 30.),
            s.constraint_terms(0.2, 0., 1. / 30.)
        );
        assert_eq!(
            s.constraint_terms(0.2, 1., 0.).unwrap(),
            ConstraintTerms {
                inverse: 5.,
                bias: 0.
            }
        );
        assert!(
            s.constraint_terms(0.2, 1., 1. / 30.).unwrap().bias
                > s.constraint_terms(0.2, 0., 1. / 30.).unwrap().bias
        );
    }

    #[test]
    fn invalid_arithmetic_returns_an_error_without_a_fallback() {
        let s = spring();
        assert_eq!(
            s.static_compression(f32::NAN, 1.),
            Err(Error::NonFiniteInput)
        );
        assert_eq!(s.constraint_terms(0., 0., 0.), Err(Error::UndefinedResult));
        assert_eq!(
            s.static_compression(f32::MAX, f32::MAX),
            Err(Error::UndefinedResult)
        );
        let zero = Spring {
            stiffness0: 0.,
            stiffness1: 0.,
            ..s
        };
        assert_eq!(zero.static_compression(1., 1.), Err(Error::UndefinedResult));
    }
}
