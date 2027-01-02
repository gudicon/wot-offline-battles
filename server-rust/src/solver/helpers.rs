//! Reviewed Vehicle helper callbacks; inputs are explicit native state.
use super::{Error, callbacks::LimitUpdate};

#[derive(Clone, Debug, PartialEq)]
pub struct Anchor {
    pub active: bool,
    pub constraint: Option<usize>,
    pub factor: f32,
    pub gain: f32,
    pub offset: f32,
    pub cap: f32,
}

impl Anchor {
    /// Native 0x00f98060. Track loads are the first-boundary values already
    /// copied by TrackChassis, not current row impulses or physical forces.
    /// f82de0 sums each side separately in float32; an unmatched last track is
    /// outside both side sums. Disabled/unbound helpers read no numeric state.
    pub fn evaluate(&self, track_loads: &[f32]) -> Result<Option<LimitUpdate>, Error> {
        if !self.active {
            return Ok(None);
        }
        let Some(constraint) = self.constraint else {
            return Ok(None);
        };
        if ![self.factor, self.gain, self.offset, self.cap]
            .into_iter()
            .all(f32::is_finite)
        {
            return Err(Error::NonFiniteInput);
        }
        let mut left = 0_f32;
        let mut right = 0_f32;
        for pair in track_loads.chunks_exact(2) {
            if !pair.iter().copied().all(f32::is_finite) {
                return Err(Error::NonFiniteInput);
            }
            left += pair[0];
            right += pair[1];
        }
        let candidate = (self.factor * self.gain) + self.offset;
        let scale = if self.cap > candidate {
            candidate
        } else {
            self.cap
        };
        let bound = scale * (left + right);
        if ![left, right, candidate, bound]
            .into_iter()
            .all(f32::is_finite)
        {
            return Err(Error::UndefinedResult);
        }
        if bound < 0. {
            return Err(Error::InvalidLimits);
        }
        Ok(Some(LimitUpdate {
            constraint,
            lower: -bound,
            upper: bound,
        }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn anchor() -> Anchor {
        Anchor {
            active: true,
            constraint: Some(4),
            factor: 2.,
            gain: 3.,
            offset: 1.,
            cap: 5.,
        }
    }
    #[test]
    fn anchor_uses_side_sums_and_ignores_the_unpaired_track() {
        assert_eq!(
            anchor().evaluate(&[1., 2., 3., 4., f32::NAN]).unwrap(),
            Some(LimitUpdate {
                constraint: 4,
                lower: -50.,
                upper: 50.
            })
        );
    }
    #[test]
    fn disabled_and_unbound_anchors_do_not_read_uninitialized_numeric_state() {
        let mut a = anchor();
        a.factor = f32::NAN;
        a.active = false;
        assert_eq!(a.evaluate(&[f32::NAN; 2]), Ok(None));
        a.active = true;
        a.constraint = None;
        assert_eq!(a.evaluate(&[f32::NAN; 2]), Ok(None));
    }
}
