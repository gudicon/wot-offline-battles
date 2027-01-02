//! TrackChassis setup 0xf87ee4..0xf880a1, before wheel construction.
//! Selected caller arguments come from Vehicle mode application f843ec/f84506.
use crate::{engine_settings::scalar, solver::Error};
use serde_json::Value;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct WheelLayout {
    /// Pair-major ordering: side zero (-X), side one (+X), then next pair.
    /// These are setup coordinates, not world-space wheel body centers.
    pub mounts: [[f32; 3]; 10],
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SelectedGeometry {
    pub dimensions: [f32; 2],
    pub vertical_offset: f32,
}

impl SelectedGeometry {
    /// Vehicle f843ec copies mode hullSize; f84506 forwards hullCOMShiftY.
    pub fn read(mode: &Value) -> Result<Self, Error> {
        let size = mode["hullSize"]
            .as_array()
            .filter(|v| v.len() == 3)
            .ok_or(Error::MissingMaterial)?;
        let mut narrowed = [0.; 3];
        for (output, value) in narrowed.iter_mut().zip(size) {
            *output = value.as_f64().ok_or(Error::MissingMaterial)? as f32;
        }
        let vertical_offset = scalar(mode, "hullCOMShiftY")?;
        if !narrowed.into_iter().all(f32::is_finite) {
            return Err(Error::NonFiniteInput);
        }
        Ok(Self {
            dimensions: [narrowed[0], narrowed[1]],
            vertical_offset,
        })
    }
}

impl WheelLayout {
    /// Chassis f82b30: five narrowed axle positions, summed in stored order.
    /// WGVehiclePhysics.hullCOMZ forwards this selected-mode result.
    pub fn hull_com_z(mode: &Value) -> Result<f32, Error> {
        let positions = Self::positions(mode)?;
        let mean = Self::mean_position(positions);
        if !mean.is_finite() {
            return Err(Error::UndefinedResult);
        }
        Ok(mean)
    }

    fn positions(mode: &Value) -> Result<[f32; 5], Error> {
        let positions = mode["chassis"]["roadWheelPositions"]
            .as_array()
            .filter(|values| values.len() == 5)
            .ok_or(Error::MissingMaterial)?;
        let mut z = [0_f32; 5];
        for (output, value) in z.iter_mut().zip(positions) {
            *output = value.as_f64().ok_or(Error::MissingMaterial)? as f32;
        }
        if !z.into_iter().all(f32::is_finite) {
            return Err(Error::NonFiniteInput);
        }
        Ok(z)
    }

    fn mean_position(positions: [f32; 5]) -> f32 {
        positions.into_iter().fold(0_f32, |sum, value| sum + value) / 5.
    }

    pub fn from_selected_mode(mode: &Value) -> Result<Self, Error> {
        let geometry = SelectedGeometry::read(mode)?;
        Self::from_mode(mode, geometry.dimensions, geometry.vertical_offset)
    }

    /// Transform setup coordinates using an explicitly supplied placement
    /// frame. The caller owns its origin; this does not infer the native
    /// constructor's frame from a vehicle spawn position or a core COM.
    pub fn world_centers(
        &self,
        placement: &crate::orientation::FrameState,
    ) -> Result<[[f32; 3]; 10], Error> {
        let mut centers = [[0.; 3]; 10];
        for (center, mount) in centers.iter_mut().zip(self.mounts) {
            *center = crate::suspension::transform_mount(mount, placement)?;
        }
        Ok(centers)
    }

    pub fn from_mode(
        mode: &Value,
        dimensions: [f32; 2],
        vertical_offset: f32,
    ) -> Result<Self, Error> {
        let chassis = mode.get("chassis").ok_or(Error::MissingMaterial)?;
        let z = Self::positions(mode)?;
        let gauge = scalar(chassis, "trackGaugeFactor")?;
        if !dimensions
            .into_iter()
            .chain([vertical_offset, gauge])
            .chain(z)
            .all(f32::is_finite)
        {
            return Err(Error::NonFiniteInput);
        }
        // f82b30 sums in array order and divides by the fixed pair count.
        let mean = Self::mean_position(z);
        let x = (dimensions[0] * gauge) * 0.5;
        let y = dimensions[1] * -0.5 - vertical_offset;
        let mounts = std::array::from_fn(|index| {
            [if index % 2 == 0 { -x } else { x }, y, z[index / 2] - mean]
        });
        if !mounts.into_iter().flatten().all(f32::is_finite) {
            return Err(Error::UndefinedResult);
        }
        Ok(Self { mounts })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn pair_major_setup_centers_positions_and_keeps_caller_height_offset() {
        let mut mode = json!({"chassis": {"trackGaugeFactor": 0.8,
            "roadWheelPositions": [-4., -1., 0., 2., 8.]}});
        let layout = WheelLayout::from_mode(&mode, [4., 2.], 0.25).unwrap();
        for pair in 0..5 {
            assert_eq!(layout.mounts[pair * 2][0], -1.6);
            assert_eq!(layout.mounts[pair * 2 + 1][0], 1.6);
            assert_eq!(layout.mounts[pair * 2][1], -1.25);
            assert_eq!(layout.mounts[pair * 2][2], [-5., -2., -1., 1., 7.][pair]);
            assert_eq!(layout.mounts[pair * 2][2], layout.mounts[pair * 2 + 1][2]);
        }
        assert!(WheelLayout::from_mode(&mode, [f32::NAN, 2.], 0.).is_err());
        mode["chassis"]["roadWheelPositions"] = json!([0., 1.]);
        assert!(WheelLayout::from_mode(&mode, [4., 2.], 0.).is_err());
    }
}
