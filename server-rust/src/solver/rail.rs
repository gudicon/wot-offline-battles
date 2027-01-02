//! Reviewed Rail callback, native 0x00f983e0, with explicit runtime inputs.
//! Resource/global producers and contact generation remain external.
use super::{Error, callbacks::LimitUpdate};

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RailMaterial {
    pub start: f32,
    pub first: f32,
    pub end: f32,
    pub last: f32,
    pub fixed: f32,
}

/// Native 0x00f96860 after material-ID mapping: invalid mapped indices select
/// the configured record zero. Category 3 uses +0, 2 uses +0x28, all others
/// use +0x50. An absent record zero is an explicit failure, never synthetic data.
pub fn select_material(
    records: &[[RailMaterial; 3]],
    mapped_index: i32,
    category: u32,
) -> Result<RailMaterial, Error> {
    let index = if mapped_index >= 0 && (mapped_index as usize) < records.len() {
        mapped_index as usize
    } else {
        0
    };
    let record = records.get(index).ok_or(Error::MissingMaterial)?;
    Ok(record[match category {
        3 => 0,
        2 => 1,
        _ => 2,
    }])
}

#[derive(Clone, Debug, PartialEq)]
pub struct Rail {
    pub constraint: usize,
    /// Explicit values read at native globals 0x01a5ba38 / 0x02131b10.
    pub blend_start: f32,
    pub blend_end: f32,
    pub vehicle_scalar_31c: f32,
    pub vehicle_word_04: u32,
    pub vehicle_flag_20: bool,
    pub vehicle_flag_610: bool,
    pub projection_vector: [f32; 3],
    pub projection_axis: [f32; 3],
    pub owner_mode_44: f32,
    pub helper_factor_10: f32,
    /// Selected native material's first five fields; no material is needed when
    /// the control fold skips the query. Missing required data fails locally.
    pub material: Option<RailMaterial>,
    pub control_bits: Vec<bool>,
    /// Track +0x390 values, distinct from report loads and Gimlet factors.
    pub track_values: Vec<f32>,
}

fn finite(values: impl IntoIterator<Item = f32>) -> Result<(), Error> {
    if values.into_iter().all(f32::is_finite) {
        Ok(())
    } else {
        Err(Error::NonFiniteInput)
    }
}
fn output(value: f32) -> Result<f32, Error> {
    if value.is_finite() {
        Ok(value)
    } else {
        Err(Error::UndefinedResult)
    }
}
fn minss(a: f32, b: f32) -> f32 {
    if a < b { a } else { b }
}

impl Rail {
    fn blend(&self) -> Result<f32, Error> {
        finite([self.blend_start, self.blend_end, self.vehicle_scalar_31c])?;
        let span = self.blend_end - self.blend_start;
        if span.abs() < 1e-8_f32 {
            return Ok(0.5);
        }
        let x = self.vehicle_scalar_31c;
        let clamped = if self.blend_end > self.blend_start {
            if self.blend_start > x {
                self.blend_start
            } else {
                minss(self.blend_end, x)
            }
        } else if self.blend_end > x {
            self.blend_end
        } else {
            minss(self.blend_start, x)
        };
        output(1. - ((clamped - self.blend_start) / span))
    }
    pub fn evaluate(&self) -> Result<LimitUpdate, Error> {
        // This blend precedes the control guard in native code.
        let blend = self.blend()?;
        let coefficient = if self.control_bits.iter().all(|&v| v) {
            let material = self.material.ok_or(Error::MissingMaterial)?;
            finite([self.owner_mode_44])?;
            let mut strength = self.owner_mode_44 * blend;
            if self.vehicle_flag_610 {
                finite([self.helper_factor_10])?;
                strength *= self.helper_factor_10;
            }
            output(strength)?;
            if self.vehicle_word_04 != 0 || self.vehicle_flag_20 {
                finite([material.fixed])?;
                output(material.fixed * strength)?
            } else {
                finite(
                    [material.start, material.first, material.end, material.last]
                        .into_iter()
                        .chain(self.projection_vector)
                        .chain(self.projection_axis),
                )?;
                // Unlike Gimlet, the Rail projection is three float32 products
                // reduced Y+X then Z. Preserve the native unordered clamp below.
                let projected = ((self.projection_vector[1] * self.projection_axis[1])
                    + (self.projection_vector[0] * self.projection_axis[0]))
                    + (self.projection_vector[2] * self.projection_axis[2]);
                let ratio = (projected.abs() - material.start) / (material.end - material.start);
                // COMISS/CMOVBE selects 1 for unordered (0/0) as well as >=1.
                // Infinities and zero material spans may therefore yield a valid
                // clamped coefficient; do not reject the intermediate division.
                let high = if ratio < 1. { ratio } else { 1. };
                let factor = if high > 0. { high } else { 0. };
                output(((factor * (material.last - material.first)) + material.first) * strength)?
            }
        } else {
            0.
        };
        finite(self.track_values.iter().copied())?;
        let sum = self
            .track_values
            .iter()
            .copied()
            .fold(0_f32, |total, v| total + v);
        let bound = output(sum * coefficient)?;
        if bound < 0. {
            return Err(Error::InvalidLimits);
        }
        Ok(LimitUpdate {
            constraint: self.constraint,
            lower: -bound,
            upper: bound,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn rail() -> Rail {
        Rail {
            constraint: 0,
            blend_start: 0.,
            blend_end: 1.,
            vehicle_scalar_31c: 0.,
            vehicle_word_04: 0,
            vehicle_flag_20: false,
            vehicle_flag_610: false,
            projection_vector: [0.; 3],
            projection_axis: [1., 0., 0.],
            owner_mode_44: 1.,
            helper_factor_10: 1.,
            material: Some(RailMaterial {
                start: 0.,
                first: 2.,
                end: 0.,
                last: 5.,
                fixed: 7.,
            }),
            control_bits: vec![true],
            track_values: vec![1., 2.],
        }
    }
    #[test]
    fn zero_material_spans_keep_the_native_unordered_clamp() {
        let helper = rail();
        assert_eq!(
            helper.evaluate().unwrap(),
            LimitUpdate {
                constraint: 0,
                lower: -15.,
                upper: 15.
            }
        );
    }
    #[test]
    fn material_and_mode_reads_are_skipped_when_controls_reject_the_query() {
        let mut helper = rail();
        helper.control_bits = vec![false];
        helper.material = None;
        helper.owner_mode_44 = f32::NAN;
        helper.projection_vector = [f32::NAN; 3];
        assert_eq!(
            helper.evaluate().unwrap(),
            LimitUpdate {
                constraint: 0,
                lower: -0.,
                upper: 0.
            }
        );
        helper.control_bits.clear();
        assert_eq!(helper.evaluate(), Err(Error::MissingMaterial));
    }
    #[test]
    fn material_selection_uses_the_reviewed_category_offsets_and_record_zero() {
        let a = rail().material.unwrap();
        let b = RailMaterial { fixed: 8., ..a };
        let c = RailMaterial { fixed: 9., ..a };
        assert_eq!(select_material(&[[a, b, c]], 0, 3), Ok(a));
        assert_eq!(select_material(&[[a, b, c]], 99, 2), Ok(b));
        assert_eq!(select_material(&[[a, b, c]], -1, 4), Ok(c));
        assert_eq!(select_material(&[], 0, 3), Err(Error::MissingMaterial));
    }
    #[test]
    fn fixed_mode_does_not_reject_unused_material_projection_fields() {
        let mut helper = rail();
        helper.vehicle_word_04 = 1;
        helper.projection_vector = [f32::NAN; 3];
        helper.material.as_mut().unwrap().start = f32::NAN;
        assert_eq!(
            helper.evaluate().unwrap(),
            LimitUpdate {
                constraint: 0,
                lower: -21.,
                upper: 21.
            }
        );
    }
}
