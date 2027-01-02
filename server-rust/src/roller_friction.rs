//! Chassis f86d00 contact-class bound scaling, before initial grip and rows.
use crate::{material_settings::ContactKind, orientation, solver::Error};

/// Effective wg_setupPhysicsParam globals, not PE-loader or package defaults.
#[derive(Clone, Copy, Debug)]
pub struct Settings {
    /// 0x1a5b9f0, ROLLER_FRICTION_GAIN_MIN.
    pub gain_min: f32,
    /// 0x1a5b9f4, ROLLER_FRICTION_GAIN_MAX.
    pub gain_max: f32,
    /// 0x1a5b9f8, ROLLER_FRICTION_ANGLE_MIN (degrees, converted at use).
    pub angle_min_degrees: f32,
    /// 0x1a5b9fc, ROLLER_FRICTION_ANGLE_MAX.
    pub angle_max_degrees: f32,
}

impl Settings {
    pub fn validate(self) -> Result<(), Error> {
        if [
            self.gain_min,
            self.gain_max,
            self.angle_min_degrees,
            self.angle_max_degrees,
        ]
        .into_iter()
        .all(f32::is_finite)
        {
            Ok(())
        } else {
            Err(Error::NonFiniteInput)
        }
    }

    /// Only active accepted physical normals enter f83830. Retained classes,
    /// proximity-only provider planes and dynamic contacts do not enter sums.
    pub fn scale(
        self,
        contacts: impl IntoIterator<Item = (ContactKind, [f32; 3])>,
        core_up: [f32; 3],
    ) -> Result<f32, Error> {
        self.validate()?;
        let mut sums = [[0.; 3]; 2];
        let mut found = [false; 2];
        for (kind, normal) in contacts {
            let group = match kind {
                ContactKind::Terrain => 0,
                ContactKind::StaticObject => 1,
                ContactKind::DynamicObject => continue,
            };
            if !normal.into_iter().all(f32::is_finite) {
                return Err(Error::NonFiniteInput);
            }
            found[group] = true;
            for (sum, value) in sums[group].iter_mut().zip(normal) {
                *sum += value;
            }
        }
        for group in 0..2 {
            if !found[group] {
                return Ok(1.);
            }
            sums[group] = orientation::normalize(sums[group])?;
            let [x, y, z] = sums[group];
            if (((y * y + x * x) + z * z) - 1.).abs() > f32::from_bits(0x3dcccccd) {
                return Ok(1.);
            }
        }
        // 11bb100 normalizes the already normalized terrain sum again.
        let [x, y, z] = orientation::normalize(sums[0])?;
        let [ux, uy, uz] = orientation::normalize(core_up)?;
        let dot = ((x * ux) + (y * uy)) + (z * uz);
        // #1513 uses __libm_sse2_acosf. Double-acos/narrowing has a measured
        // one-ULP difference on some captured inputs. Composite corpora qualify
        // the result separately; this is not an exact CRT algorithm port.
        let angle = (f64::from(dot.clamp(-1., 1.)).acos() as f32).abs();
        self.scale_at_angle(angle)
    }

    fn scale_at_angle(self, angle: f32) -> Result<f32, Error> {
        let minimum = (self.angle_min_degrees * f32::from_bits(0x3bb60b61)) * std::f32::consts::PI;
        let maximum = (self.angle_max_degrees * f32::from_bits(0x3bb60b61)) * std::f32::consts::PI;
        if angle < minimum {
            return Ok(1.);
        }
        let raw = (((self.gain_max - self.gain_min) * (maximum - angle)) / (maximum - minimum))
            + self.gain_min;
        // MAXSS returns its second operand on unordered/equal inputs. In
        // particular an equal-angle zero span yields gain_min, not an error.
        let result = if raw > self.gain_min {
            raw
        } else {
            self.gain_min
        };
        if result.is_finite() {
            Ok(result)
        } else {
            Err(Error::UndefinedResult)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn settings() -> Settings {
        Settings {
            gain_min: 0.05,
            gain_max: 0.25,
            angle_min_degrees: 20.,
            angle_max_degrees: 45.,
        }
    }
    #[test]
    fn current_classes_and_cancelled_support_gate_scaling() {
        let terrain = (ContactKind::Terrain, [1., 0., 0.]);
        let object = (ContactKind::StaticObject, [0., 1., 0.]);
        let s = settings();
        assert_eq!(
            s.scale([terrain, object], [0., 1., 0.]).unwrap(),
            s.gain_min
        );
        assert_eq!(s.scale([terrain], [0., 1., 0.]).unwrap(), 1.);
        assert_eq!(s.scale([object], [0., 1., 0.]).unwrap(), 1.);
        assert_eq!(
            s.scale(
                [terrain, (ContactKind::Terrain, [-1., 0., 0.]), object],
                [0., 1., 0.]
            )
            .unwrap(),
            1.
        );
        assert_eq!(
            s.scale(
                [terrain, (ContactKind::DynamicObject, object.1)],
                [0., 1., 0.]
            )
            .unwrap(),
            1.
        );
    }
}
