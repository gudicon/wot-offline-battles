//! Isolated #1513 spring arithmetic, not a contact or rigid-body solver.
//!
//! Inputs are native float32 fields in the physics frame. Mass is in tonnes
//! after the Python boundary's WEIGHT_SCALE conversion. These kernels do not
//! assemble vehicle settings or interpret probe fractions as compression.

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

fn finite(values: impl IntoIterator<Item = f32>) -> Result<(), Error> {
    if values.into_iter().all(f32::is_finite) {
        Ok(())
    } else {
        Err(Error::NonFiniteInput)
    }
}

fn result(value: f32) -> Result<f32, Error> {
    value
        .is_finite()
        .then_some(value)
        .ok_or(Error::UndefinedResult)
}

/// 0x00f8554c..0x00f85591: carrying load in native tonne-based units.
/// Inputs are already narrowed mode settings, not bare descriptor kilograms.
pub fn load_scale(
    full_mass_tonnes: f32,
    gravity: f32,
    chassis_mass_fraction: f32,
) -> Result<f32, Error> {
    finite([full_mass_tonnes, gravity, chassis_mass_fraction])?;
    result(((1.0 - chassis_mass_fraction) * full_mass_tonnes) * gravity)
}

/// 0x00f837f0 and the setup blocks at 0x00f87f95/0x00f87ff8. Native order
/// sums five weights, doubles the sum, takes its reciprocal, then multiplies.
/// Each returned share belongs to ONE wheel, with the same share on both sides.
pub fn load_shares(weights: [f32; 5]) -> Result<[f32; 5], Error> {
    finite(weights)?;
    let sum = weights.into_iter().fold(0.0_f32, |a, b| a + b);
    result(sum)?;
    let inverse = 1.0 / (sum + sum);
    result(sum + sum)?;
    let shares = weights.map(|weight| weight * inverse);
    if shares.iter().all(|value| value.is_finite()) && inverse.is_finite() {
        Ok(shares)
    } else {
        Err(Error::UndefinedResult)
    }
}

/// 0x00f8802e..0x00f8805e: ten equal native wheel masses. chassisMass is
/// composed separately in Python and narrowed; do not recompute it by
/// multiplying already-narrowed fullMass and chassisMassFraction.
pub fn wheel_mass(chassis_mass_tonnes: f32) -> Result<f32, Error> {
    finite([chassis_mass_tonnes])?;
    result(chassis_mass_tonnes / 10.0)
}

/// Raw inputs consumed after native anchor transformation. All vectors must
/// already share the native physics frame; no YPR or contact interpretation
/// is supplied here. Field correspondence is recorded in the compatibility doc.
#[derive(Clone, Copy, Debug)]
pub struct CompressionGeometry {
    pub mount_axis: f32,
    pub reference_axis: f32,
    pub axis_factor: f32,
    pub penetration: f32,
    pub clearance: f32,
    pub radius: f32,
    pub rest_compression: f32,
    pub anchor: [f32; 3],
    pub wheel_point: [f32; 3],
    pub axis: [f32; 3],
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Compression {
    pub offset: f32,
    pub residual: f32,
}

impl CompressionGeometry {
    /// 0x00f87c1f..0x00f87cf1: spring offset and projected residual, before
    /// the nonlinear stiffness branch. Does not normalize or flip the axis.
    pub fn compression(self) -> Result<Compression, Error> {
        finite(
            [
                self.mount_axis,
                self.reference_axis,
                self.axis_factor,
                self.penetration,
                self.clearance,
                self.radius,
                self.rest_compression,
            ]
            .into_iter()
            .chain(self.anchor)
            .chain(self.wheel_point)
            .chain(self.axis),
        )?;
        let geometry = (self.penetration + self.clearance) - self.radius;
        let aiming = (self.mount_axis - self.reference_axis) * self.axis_factor;
        let offset = (aiming + geometry) + self.rest_compression;
        let delta = std::array::from_fn::<_, 3, _>(|i| self.anchor[i] - self.wheel_point[i]);
        // The native instructions add component 1's product to component 0's
        // product, then add component 2. Retain that order and float32 rounding.
        let projected =
            ((self.axis[1] * delta[1]) + (self.axis[0] * delta[0])) + (self.axis[2] * delta[2]);
        let residual = result(offset - projected)?;
        result(offset)?;
        Ok(Compression { offset, residual })
    }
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
    /// `load_scale` is the caller's field at this+0x64, computed by load_scale().
    /// Do not substitute bare descriptor mass or an unscaled SI weight.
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
    fn native_load_and_wheel_share_outputs_match_exact_bits() {
        assert_eq!(
            load_scale(
                f32::from_bits(0x42c3265d),
                f32::from_bits(0x417c2892),
                f32::from_bits(0x3df5802d)
            )
            .unwrap()
            .to_bits(),
            1151938016
        );
        assert_eq!(
            wheel_mass(f32::from_bits(0x4217f038)).unwrap().to_bits(),
            1081285107
        );
        let weights =
            [0x40023876, 0x3fa40aca, 0x407f3aac, 0x40528156, 0x3f4474c0].map(f32::from_bits);
        assert_eq!(
            load_shares(weights).unwrap().map(f32::to_bits),
            [1035429255, 1030162308, 1043577339, 1041513375, 1024087805]
        );
    }

    #[test]
    fn native_anchor_projection_outputs_match_exact_bits() {
        let geometry = CompressionGeometry {
            mount_axis: f32::from_bits(0xc01c65b4),
            reference_axis: f32::from_bits(0x3e556b43),
            axis_factor: f32::from_bits(0xbed6ff9c),
            penetration: f32::from_bits(0x3dba35c9),
            clearance: f32::from_bits(0x3ec8a0d5),
            radius: f32::from_bits(0x3e234b50),
            rest_compression: f32::from_bits(0x3f0c37db),
            anchor: [0x42b0dd99, 0x42437f5b, 0xc1a15090].map(f32::from_bits),
            wheel_point: [0xc21f3dfe, 0x41fd63c7, 0x42994f9f].map(f32::from_bits),
            axis: [0xbd85db10, 0xbe4d985e, 0xbe92095b].map(f32::from_bits),
        };
        let actual = geometry.compression().unwrap();
        assert_eq!(
            [actual.offset.to_bits(), actual.residual.to_bits()],
            [1073613582, 3244079824]
        );
        // No axis normalization, frame conversion or positive-residual clamp.
        assert!(actual.residual < 0.);
    }

    #[test]
    fn shares_are_per_wheel_and_chassis_mass_is_separately_supplied() {
        assert_eq!(load_shares([1.; 5]).unwrap(), [0.1; 5]);
        assert_eq!(
            load_shares([0., 1., 1., 1., 1.]).unwrap(),
            [0., 0.125, 0.125, 0.125, 0.125]
        );
        assert_eq!(wheel_mass(3.).unwrap(), 0.3);
        assert_eq!(load_scale(10., 10., 0.25).unwrap(), 75.);
        assert_eq!(load_scale(10., 10., 1.).unwrap(), 0.);
    }

    #[test]
    fn malformed_loads_and_geometry_fail_without_inventing_a_result() {
        assert_eq!(load_shares([0.; 5]), Err(Error::UndefinedResult));
        assert_eq!(load_shares([f32::MAX; 5]), Err(Error::UndefinedResult));
        assert_eq!(
            load_scale(10., f32::INFINITY, 0.3),
            Err(Error::NonFiniteInput)
        );
        assert_eq!(wheel_mass(f32::NAN), Err(Error::NonFiniteInput));
        let geometry = CompressionGeometry {
            mount_axis: 0.,
            reference_axis: 0.,
            axis_factor: 0.,
            penetration: 0.,
            clearance: 0.5,
            radius: 0.1,
            rest_compression: 0.2,
            anchor: [0.; 3],
            wheel_point: [0.; 3],
            axis: [0., 0., 1.],
        };
        assert_eq!(
            CompressionGeometry {
                anchor: [f32::NAN; 3],
                ..geometry
            }
            .compression(),
            Err(Error::NonFiniteInput)
        );
        assert_eq!(
            CompressionGeometry {
                clearance: f32::MAX,
                penetration: f32::MAX,
                ..geometry
            }
            .compression(),
            Err(Error::UndefinedResult)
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
