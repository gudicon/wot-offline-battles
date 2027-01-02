//! Port of the working adapter's GunState.scatter two-sigma cone. This is its
//! reviewed development law, not a verified #1513 server distribution.
use crate::geometry::Vec3;
use std::hash::{BuildHasher, Hasher};

/// One explicit sample: a standard normal, the uniform fraction used when the
/// normal leaves the cone, and the azimuth as a fraction of a full turn.
#[derive(Clone, Copy, Debug)]
pub struct Sample {
    pub normal: f64,
    pub redistributed: f64,
    pub azimuth: f64,
    /// Shell penetration and damage rolls, as fractions of their means.
    pub penetration: f64,
    pub damage: f64,
    /// Starts this shell's own stream of module and crew rolls.
    pub critical: u64,
}

/// Process-local SplitMix64 stream. Shots need independence, not secrecy.
#[derive(Clone, Debug)]
pub struct Random(u64);

impl Default for Random {
    fn default() -> Self {
        let state = std::collections::hash_map::RandomState::new();
        Self(state.build_hasher().finish())
    }
}

impl Random {
    pub fn seeded(seed: u64) -> Self {
        Self(seed)
    }

    /// Next raw output; it also seeds an independent stream.
    fn split(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        z ^ (z >> 31)
    }

    pub(crate) fn uniform(&mut self) -> f64 {
        (self.split() >> 11) as f64 / (1u64 << 53) as f64
    }

    fn normal(&mut self) -> f64 {
        let radius = (-2. * (1. - self.uniform()).ln()).sqrt();
        radius * (std::f64::consts::TAU * self.uniform()).cos()
    }

    /// combat_rules.sample_shell_value of a unit mean: three sigma within
    /// plus or minus 25 percent, resampling the rare outliers.
    pub(crate) fn shell_roll(&mut self) -> f64 {
        loop {
            let value = 1. + 0.25 / 3. * self.normal();
            if (0.75..=1.25).contains(&value) {
                return value;
            }
        }
    }

    /// bot_gunnery.engagement_error with process-local randomness.
    pub fn aim_error(&mut self, lead_error: f64) -> crate::gunnery::AimError {
        let mut radius = (0.5 * self.normal()).abs();
        if radius > 1. {
            radius = self.uniform();
        }
        crate::gunnery::AimError {
            radius,
            azimuth: std::f64::consts::TAU * self.uniform(),
            lead_scale: 1. + (2. * self.uniform() - 1.) * lead_error,
        }
    }

    pub fn sample(&mut self) -> Sample {
        Sample {
            normal: self.normal(),
            redistributed: self.uniform(),
            azimuth: self.uniform(),
            penetration: self.shell_roll(),
            damage: self.shell_roll(),
            critical: self.split(),
        }
    }
}

/// Return a unit direction no further than `angle` radians from the barrel.
pub fn scatter(direction: Vec3, angle: f64, sample: Sample) -> Result<Vec3, &'static str> {
    let length = direction.length();
    if !direction.finite() || !length.is_finite() || length <= 1e-12 {
        return Err("invalid_shot_direction");
    }
    if !angle.is_finite() || !(0. ..=std::f64::consts::PI).contains(&angle) {
        return Err("invalid_shot_dispersion");
    }
    let barrel = direction * (1. / length);
    if angle == 0. {
        return Ok(barrel);
    }
    let mut radius = (angle / 2. * sample.normal).abs();
    if radius > angle {
        radius = angle * sample.redistributed;
    }
    // The least-aligned world axis keeps the basis stable at every pitch/yaw.
    let [x, y, z] = barrel.0.map(f64::abs);
    let axis = if x <= y && x <= z {
        Vec3([1., 0., 0.])
    } else if y <= z {
        Vec3([0., 1., 0.])
    } else {
        Vec3([0., 0., 1.])
    };
    let tangent = barrel.cross(axis);
    let tangent = tangent * (1. / tangent.length());
    let (sine, cosine) = (std::f64::consts::TAU * sample.azimuth).sin_cos();
    let side = tangent * cosine + barrel.cross(tangent) * sine;
    let result = barrel * radius.cos() + side * radius.sin();
    Ok(result * (1. / result.length()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn random_samples_stay_inside_the_cone_and_fill_it() {
        let mut random = Random(7);
        let barrel = Vec3([0.3, -0.1, 0.9]);
        let unit = barrel * (1. / barrel.length());
        let (mut widest, mut inner) = (0f64, 0);
        for _ in 0..20_000 {
            let shot = scatter(barrel, 0.02, random.sample()).unwrap();
            let offset = unit.cross(shot).length().asin();
            assert!(offset <= 0.02 + 1e-12);
            widest = widest.max(offset);
            inner += u32::from(offset <= 0.01);
        }
        assert!(widest > 0.0195);
        // One sigma, plus half of the redistributed tail: about 70.5 percent.
        assert!((13_700..14_500).contains(&inner), "{inner}");
    }
}
