//! Prepared friction rows: world+0x7c (one body), +0x88 (two bodies).
//! The phase owner freezes directional bounds once from published normal caches
//! at the first second-phase sweep; subsequent sweeps reuse those bounds.
use super::prepare::{BodyProperties, Constraint, Correction};
use super::surface::SurfaceConstraint;
use super::surface::SurfaceRow;
use super::{BodyAccumulator, Error, Limits, Row};

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FrictionLink {
    /// Index into the owner's original constraint-cache order, not body order.
    pub normal_constraint: usize,
    pub negative_coefficient: f32,
    pub positive_coefficient: f32,
}

impl FrictionLink {
    /// Original producers at 0x00f75280 and 0x00f75394 read constraint +0x4c,
    /// take its absolute value, multiply each supplied directional coefficient,
    /// and negate the lower product. They do not read the current row impulse.
    pub fn bounds(&self, published_impulses: &[f32]) -> Result<[f32; 2], Error> {
        let normal = *published_impulses
            .get(self.normal_constraint)
            .ok_or(Error::InvalidConstraint)?;
        if ![normal, self.negative_coefficient, self.positive_coefficient]
            .into_iter()
            .all(f32::is_finite)
        {
            return Err(Error::NonFiniteInput);
        }
        let magnitude = normal.abs();
        let lower = -(self.negative_coefficient * magnitude);
        let upper = self.positive_coefficient * magnitude;
        if !lower.is_finite() || !upper.is_finite() {
            return Err(Error::UndefinedResult);
        }
        if lower > upper {
            return Err(Error::InvalidLimits);
        }
        Ok([lower, upper])
    }
}

#[derive(Clone, Debug)]
pub struct SurfaceFrictionRow {
    pub row: SurfaceRow,
    pub link: FrictionLink,
}

impl SurfaceFrictionRow {
    /// Called exactly once by the second-phase owner, after the first-boundary
    /// callback. A failure preserves both previously stored bounds.
    pub fn freeze_limits(&mut self, published_impulses: &[f32]) -> Result<(), Error> {
        let [lower, upper] = self.link.bounds(published_impulses)?;
        self.row.lower = lower;
        self.row.upper = upper;
        Ok(())
    }

    /// Same eight-lane dot and MAXSS/MINSS sequence as SurfaceRow. This does
    /// not refresh bounds or perform registration/cached-impulse seeding.
    pub fn solve(&mut self, bodies: &mut [BodyAccumulator]) -> Result<f32, Error> {
        self.row.solve(bodies)
    }
}

#[derive(Clone, Debug)]
pub struct PairFrictionRow {
    pub row: Row,
    pub link: FrictionLink,
}

/// Supplied tangent axis and body anchor consumed by the native 0x00f73970
/// wrapper. This does not derive a tangent frame or choose material coefficients.
#[derive(Clone, Debug)]
pub struct SurfaceFrictionConstraint {
    pub body: usize,
    pub axis: [f32; 3],
    pub anchor: [f32; 3],
    pub inverse_dt: f32,
    pub link: FrictionLink,
}

impl SurfaceFrictionConstraint {
    /// The wrapper starts with no carried impulse or softness and finite MAX
    /// bounds. The phase owner resolves the normal-cache reference and freezes
    /// the actual friction bounds later. Failure publishes no accumulator edit.
    pub fn prepare(
        &self,
        properties: &[BodyProperties],
        accumulators: &mut [BodyAccumulator],
    ) -> Result<SurfaceFrictionRow, Error> {
        validate_coefficients(self.link)?;
        let row = SurfaceConstraint {
            body: self.body,
            axis: self.axis,
            anchor: self.anchor,
            inverse_dt: self.inverse_dt,
            softness: 0.,
            cached_impulse: 0.,
            correction: Correction::None,
            lower: -f32::MAX,
            upper: f32::MAX,
        }
        .prepare(properties, accumulators)?;
        Ok(SurfaceFrictionRow {
            row,
            link: self.link,
        })
    }
}

/// Two-body form of the same supplied-axis wrapper. Native preparation retains
/// its reviewed host RCPPS contract, separately from one-body scalar division.
#[derive(Clone, Debug)]
pub struct PairFrictionConstraint {
    pub body_a: usize,
    pub body_b: usize,
    pub axis: [f32; 3],
    pub anchor_a: [f32; 3],
    pub anchor_b: [f32; 3],
    pub inverse_dt: f32,
    pub link: FrictionLink,
}

impl PairFrictionConstraint {
    /// Same wrapper constants as the surface form, preserving two-body row
    /// preparation arithmetic. Reference/cache ownership remains with the owner.
    pub fn prepare(
        &self,
        properties: &[BodyProperties],
        accumulators: &mut [BodyAccumulator],
    ) -> Result<PairFrictionRow, Error> {
        validate_coefficients(self.link)?;
        let row = Constraint {
            body_a: self.body_a,
            body_b: self.body_b,
            axis: self.axis,
            anchor_a: self.anchor_a,
            anchor_b: self.anchor_b,
            inverse_dt: self.inverse_dt,
            softness: 0.,
            cached_impulse: 0.,
            correction: Correction::None,
            limits: Limits::Bounded {
                lower: -f32::MAX,
                upper: f32::MAX,
            },
        }
        .prepare(properties, accumulators)?;
        Ok(PairFrictionRow {
            row,
            link: self.link,
        })
    }
}

fn validate_coefficients(link: FrictionLink) -> Result<(), Error> {
    if [link.negative_coefficient, link.positive_coefficient]
        .into_iter()
        .all(f32::is_finite)
    {
        Ok(())
    } else {
        Err(Error::NonFiniteInput)
    }
}

impl PairFrictionRow {
    /// Called once from the published cache snapshot. No cache or body changes
    /// occur here, and a failed bound producer preserves the old limits.
    pub fn freeze_limits(&mut self, published_impulses: &[f32]) -> Result<(), Error> {
        let [lower, upper] = self.link.bounds(published_impulses)?;
        self.row.limits = Limits::Bounded { lower, upper };
        Ok(())
    }

    /// Same twelve-lane projection and MINSS/MAXSS sequence as a bounded Row.
    pub fn solve(&mut self, bodies: &mut [BodyAccumulator]) -> Result<f32, Error> {
        self.row.solve(bodies)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn link() -> FrictionLink {
        FrictionLink {
            normal_constraint: 1,
            negative_coefficient: 0.5,
            positive_coefficient: 0.25,
        }
    }
    fn surface() -> SurfaceFrictionRow {
        SurfaceFrictionRow {
            row: SurfaceRow {
                body: 0,
                velocity_coefficients: [0.; 6],
                impulse_response: [1.; 6],
                rhs: 10.,
                feedback: 0.,
                impulse: 0.,
                lower: -100.,
                upper: 100.,
            },
            link: link(),
        }
    }
    fn pair() -> PairFrictionRow {
        PairFrictionRow {
            row: Row {
                body_a: 0,
                body_b: 1,
                velocity_coefficients: [0.; 12],
                impulse_response: [1.; 12],
                rhs: 10.,
                feedback: 0.,
                impulse: 0.,
                limits: Limits::Bounded {
                    lower: -100.,
                    upper: 100.,
                },
            },
            link: link(),
        }
    }
    fn zero() -> BodyAccumulator {
        BodyAccumulator {
            linear: [0.; 3],
            angular: [0.; 3],
        }
    }

    fn properties() -> [BodyProperties; 2] {
        std::array::from_fn(|_| BodyProperties {
            center: [0.; 3],
            inverse_mass: 1.,
            inverse_inertia: [[1., 0., 0.], [0., 1., 0.], [0., 0., 1.]],
            free_motion: [0., 2., 0., 0., 0., 0.],
        })
    }

    #[test]
    fn wrapper_preparation_fixes_native_type_zero_cache_softness_and_provisional_bounds() {
        let surface = SurfaceFrictionConstraint {
            body: 1,
            axis: [0., 1., 0.],
            anchor: [0.; 3],
            inverse_dt: 30.,
            link: link(),
        };
        let pair = PairFrictionConstraint {
            body_a: 0,
            body_b: 1,
            axis: surface.axis,
            anchor_a: [0.; 3],
            anchor_b: [0.; 3],
            inverse_dt: 30.,
            link: link(),
        };
        let initial = [BodyAccumulator {
            linear: [3.; 3],
            angular: [4.; 3],
        }; 2];
        let mut bodies = initial;
        let s = surface.prepare(&properties(), &mut bodies).unwrap();
        assert_eq!(bodies, initial);
        assert_eq!(s.link, link());
        assert_eq!(s.row.impulse.to_bits(), 0.0f32.to_bits());
        assert_eq!(s.row.feedback, 1.);
        assert_eq!([s.row.lower, s.row.upper], [-f32::MAX, f32::MAX]);
        let p = pair.prepare(&properties(), &mut bodies).unwrap();
        assert_eq!(bodies, initial);
        assert_eq!(p.link, link());
        assert_eq!(p.row.impulse.to_bits(), 0.0f32.to_bits());
        assert_eq!(p.row.feedback, 1.);
        assert!(
            matches!(p.row.limits, Limits::Bounded { lower, upper } if lower == -f32::MAX && upper == f32::MAX)
        );
    }

    #[test]
    fn invalid_wrapper_coefficients_and_body_properties_do_not_publish_a_partial_preparation() {
        let mut s = SurfaceFrictionConstraint {
            body: 1,
            axis: [0., 1., 0.],
            anchor: [0.; 3],
            inverse_dt: 30.,
            link: link(),
        };
        let mut p = PairFrictionConstraint {
            body_a: 0,
            body_b: 1,
            axis: s.axis,
            anchor_a: [0.; 3],
            anchor_b: [0.; 3],
            inverse_dt: 30.,
            link: link(),
        };
        let initial = [zero(); 2];
        let mut bodies = initial;
        s.link.negative_coefficient = f32::INFINITY;
        p.link.positive_coefficient = f32::NAN;
        assert_eq!(
            s.prepare(&properties(), &mut bodies).unwrap_err(),
            Error::NonFiniteInput
        );
        assert_eq!(
            p.prepare(&properties(), &mut bodies).unwrap_err(),
            Error::NonFiniteInput
        );
        assert_eq!(bodies, initial);
        s.link = link();
        p.link = link();
        let mut properties = properties();
        properties[1].free_motion[5] = f32::NAN;
        assert_eq!(
            s.prepare(&properties, &mut bodies).unwrap_err(),
            Error::NonFiniteInput
        );
        assert_eq!(
            p.prepare(&properties, &mut bodies).unwrap_err(),
            Error::NonFiniteInput
        );
        assert_eq!(bodies, initial);
    }

    #[test]
    fn directional_bounds_use_absolute_published_normal_cache_and_preserve_zero_signs() {
        assert_eq!(link().bounds(&[99., -4.]), Ok([-2., 1.]));
        let mut l = link();
        l.negative_coefficient = -0.;
        l.positive_coefficient = -0.;
        let [lower, upper] = l.bounds(&[99., -0.]).unwrap();
        assert_eq!(lower.to_bits(), 0.0f32.to_bits());
        assert_eq!(upper.to_bits(), (-0.0f32).to_bits());
    }

    #[test]
    fn frozen_bounds_survive_later_cache_changes_and_both_body_widths_reuse_them() {
        let mut s = surface();
        let mut p = pair();
        let mut caches = [99., -4.];
        s.freeze_limits(&caches).unwrap();
        p.freeze_limits(&caches).unwrap();
        caches[1] = 1000.;
        assert_eq!(caches[1], 1000.);
        let mut surface_bodies = [zero()];
        let mut pair_bodies = [zero(); 2];
        for _ in 0..4 {
            s.solve(&mut surface_bodies).unwrap();
            p.solve(&mut pair_bodies).unwrap();
        }
        assert_eq!(s.row.impulse, 1.);
        assert_eq!(p.row.impulse, 1.);
        assert_eq!(surface_bodies[0].linear, [1.; 3]);
        assert_eq!(pair_bodies[0].linear, [1.; 3]);
        assert_eq!(pair_bodies[1].linear, [1.; 3]);
    }

    #[test]
    fn invalid_links_and_products_preserve_old_bounds_and_row_state() {
        for variant in 0..4 {
            let mut s = surface();
            let mut p = pair();
            let caches = match variant {
                0 => vec![0.],
                1 => vec![0., f32::INFINITY],
                _ => vec![0., 4.],
            };
            let expected = match variant {
                0 => Error::InvalidConstraint,
                1 => Error::NonFiniteInput,
                2 => {
                    s.link.negative_coefficient = f32::MAX;
                    p.link.negative_coefficient = f32::MAX;
                    Error::UndefinedResult
                }
                _ => {
                    s.link.negative_coefficient = -1.;
                    p.link.negative_coefficient = -1.;
                    Error::InvalidLimits
                }
            };
            assert_eq!(s.freeze_limits(&caches), Err(expected));
            assert_eq!(p.freeze_limits(&caches), Err(expected));
            assert_eq!([s.row.lower, s.row.upper], [-100., 100.]);
            assert!(matches!(
                p.row.limits,
                Limits::Bounded {
                    lower: -100.,
                    upper: 100.
                }
            ));
            assert_eq!(s.row.impulse, 0.);
            assert_eq!(p.row.impulse, 0.);
        }
    }

    #[test]
    fn failed_sweeps_do_not_publish_partial_body_or_impulse_updates() {
        let mut s = surface();
        let mut p = pair();
        s.freeze_limits(&[0., 4.]).unwrap();
        p.freeze_limits(&[0., 4.]).unwrap();
        s.row.body = 9;
        p.row.body_b = 9;
        let mut bodies = [zero(); 2];
        assert_eq!(s.solve(&mut bodies), Err(Error::InvalidBody));
        assert_eq!(p.solve(&mut bodies), Err(Error::InvalidBody));
        assert_eq!(bodies, [zero(); 2]);
        assert_eq!(s.row.impulse, 0.);
        assert_eq!(p.row.impulse, 0.);
    }
}
