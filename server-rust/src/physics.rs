//! Pinned scalar chassis kernels. These do not implement a rigid-body solver.
use crate::{CLIENT_BUILD, geometry::Vec3};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::io::{self, Read};

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Parameters {
    format: String,
    client_build: String,
    constants: Constants,
    default_tank: Value,
}

#[cfg(test)]
mod tests {
    use super::*;
    fn parameters() -> Parameters {
        Parameters::read(include_bytes!("../tests/fixtures/physics.json").as_slice()).unwrap()
    }

    #[test]
    fn reversed_mass_bounds_and_clamped_track_ratios_match_native_helpers() {
        let p = parameters();
        assert_eq!(p.scalar_layout(10_000., 0.1, 5.).unwrap().compression, 0.88);
        assert_eq!(
            p.scalar_layout(45_000., 0.1, 5.).unwrap().compression,
            0.865
        );
        assert_eq!(p.scalar_layout(90_000., 0.1, 5.).unwrap().compression, 0.85);
        let short = p.scalar_layout(45_000., 0.01, 5.).unwrap();
        let tall = p.scalar_layout(45_000., 4., 5.).unwrap();
        assert_eq!((short.track_length, short.hard_ratio), (3.2, 0.5));
        assert_eq!((tall.track_length, tall.hard_ratio), (3.0, 0.52));
    }

    #[test]
    fn clearance_uses_hull_offset_and_chassis_height_not_a_flat_ground_default() {
        let p = parameters();
        let mut geometry = Geometry {
            chassis_bounds: [Vec3([-1., 0., -2.5]), Vec3([1., 1., 2.5])],
            hull_min_y: 0.,
            hull_position_y: 0.33,
        };
        assert_eq!(p.geometry(4759., geometry).unwrap().clearance, 0.33 * 1.75);
        geometry.hull_position_y = -10.;
        assert_eq!(p.geometry(4759., geometry).unwrap().clearance, 0.55);
        geometry.hull_position_y = 10.;
        assert_eq!(p.geometry(4759., geometry).unwrap().clearance, 0.6);
        geometry.chassis_bounds[1].0[1] = 0.;
        assert!(p.geometry(4759., geometry).is_err());
    }

    #[test]
    fn malformed_parameters_and_scalar_inputs_fail_explicitly() {
        let p = parameters();
        for mass in [f64::NAN, f64::INFINITY, -1., 0.] {
            assert!(p.scalar_layout(mass, 0.5, 5.).is_err());
        }
        assert!(p.scalar_layout(4759., 0.5, 0.).is_err());
        let mut value: Value =
            serde_json::from_slice(include_bytes!("../tests/fixtures/physics.json")).unwrap();
        value["constants"]["CLEARANCE_TO_LENGTH_MAX"] =
            value["constants"]["CLEARANCE_TO_LENGTH_MIN"].clone();
        assert!(Parameters::read(serde_json::to_vec(&value).unwrap().as_slice()).is_err());
        value["client_build"] = "wrong".into();
        assert!(Parameters::read(serde_json::to_vec(&value).unwrap().as_slice()).is_err());
    }
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE", deny_unknown_fields)]
struct Constants {
    weight_scale: f64,
    clearance: f64,
    clearance_min: f64,
    clearance_max: f64,
    susp_compression_min_mass: f64,
    susp_compression_max_mass: f64,
    susp_compression_min: f64,
    susp_compression_max: f64,
    clearance_to_length_min: f64,
    clearance_to_length_max: f64,
    track_length_min: f64,
    track_length_max: f64,
    hard_ratio_min: f64,
    hard_ratio_max: f64,
}

#[derive(Clone, Copy, Debug, Deserialize, Serialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Geometry {
    pub chassis_bounds: [Vec3; 2],
    pub hull_min_y: f64,
    pub hull_position_y: f64,
}

#[derive(Debug, Serialize)]
pub struct ScalarLayout {
    pub scope: &'static str,
    pub mass_tonnes: f64,
    pub clearance: f64,
    pub compression: f64,
    pub spring_length: f64,
    pub track_length: f64,
    pub hard_ratio: f64,
}

fn interpolate(arg: f64, min: f64, max: f64, val_min: f64, val_max: f64) -> f64 {
    // Preserve the original Python operation order, including reversed mass bounds.
    let normalized = ((arg - min) / (max - min)).clamp(0.0, 1.0);
    normalized * (val_max - val_min) + val_min
}

/// Clearance over the unloaded spring length, between two masses in tonnes.
#[derive(Clone, Copy, Debug, Deserialize, PartialEq, serde::Serialize)]
#[serde(deny_unknown_fields)]
pub struct CompressionLaw {
    weight_scale: f64,
    mass: [f64; 2],
    ratio: [f64; 2],
}

impl CompressionLaw {
    pub fn ratio(&self, mass_kg: f64) -> f64 {
        let ([light, heavy], [low, high]) = (self.mass, self.ratio);
        interpolate(mass_kg * self.weight_scale, light, heavy, low, high)
    }
}

impl Parameters {
    pub fn read(reader: impl Read) -> io::Result<Self> {
        let mut bytes = Vec::new();
        reader.take(1024 * 1024 + 1).read_to_end(&mut bytes)?;
        if bytes.len() > 1024 * 1024 {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "physics parameters too large",
            ));
        }
        let asset: Self = serde_json::from_slice(&bytes)?;
        asset
            .validate()
            .map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e))?;
        Ok(asset)
    }

    fn validate(&self) -> Result<(), &'static str> {
        if self.format != "wot-physics-parameters-v1" || self.client_build != CLIENT_BUILD {
            return Err("unsupported physics parameter identity");
        }
        let c = &self.constants;
        if [
            c.weight_scale,
            c.clearance,
            c.clearance_min,
            c.clearance_max,
            c.susp_compression_min_mass,
            c.susp_compression_max_mass,
            c.susp_compression_min,
            c.susp_compression_max,
            c.clearance_to_length_min,
            c.clearance_to_length_max,
            c.track_length_min,
            c.track_length_max,
            c.hard_ratio_min,
            c.hard_ratio_max,
        ]
        .iter()
        .any(|v| !v.is_finite() || *v <= 0.0)
            || c.clearance_min > c.clearance_max
            || c.susp_compression_min_mass <= c.susp_compression_max_mass
            || c.susp_compression_min > c.susp_compression_max
            || c.susp_compression_max > 1.0
            || c.clearance_to_length_min >= c.clearance_to_length_max
            || c.track_length_min > c.track_length_max
            || c.track_length_max > 1.0
            || c.hard_ratio_min > c.hard_ratio_max
            || c.hard_ratio_max > 1.0
        {
            return Err("invalid scalar chassis constants");
        }
        let Some(default) = self.default_tank.as_object() else {
            return Err("invalid default physics dictionary");
        };
        if !default.get("chassis").is_some_and(Value::is_object)
            || !default.get("engine").is_some_and(Value::is_object)
            || !default.get("modes").is_some_and(Value::is_object)
        {
            return Err("incomplete default physics dictionary");
        }
        Ok(())
    }

    pub fn default_tank(&self) -> &Value {
        &self.default_tank
    }

    pub fn compression_law(&self) -> CompressionLaw {
        let c = &self.constants;
        CompressionLaw {
            weight_scale: c.weight_scale,
            mass: [c.susp_compression_min_mass, c.susp_compression_max_mass],
            ratio: [c.susp_compression_min, c.susp_compression_max],
        }
    }

    pub fn scalar_layout(
        &self,
        mass_kg: f64,
        clearance: f64,
        length: f64,
    ) -> Result<ScalarLayout, &'static str> {
        if [mass_kg, clearance, length]
            .iter()
            .any(|v| !v.is_finite() || *v <= 0.0 || *v > 1_000_000.0)
        {
            return Err("invalid chassis scalar input");
        }
        let c = &self.constants;
        let mass_tonnes = mass_kg * c.weight_scale;
        let compression = self.compression_law().ratio(mass_kg);
        let ratio = clearance / length;
        let track_length = interpolate(
            ratio,
            c.clearance_to_length_min,
            c.clearance_to_length_max,
            c.track_length_max,
            c.track_length_min,
        ) * length;
        let hard_ratio = interpolate(
            ratio,
            c.clearance_to_length_min,
            c.clearance_to_length_max,
            c.hard_ratio_min,
            c.hard_ratio_max,
        );
        let spring_length = clearance / compression;
        if [
            mass_tonnes,
            compression,
            track_length,
            hard_ratio,
            spring_length,
        ]
        .iter()
        .any(|v| !v.is_finite())
        {
            return Err("chassis scalar arithmetic overflow");
        }
        Ok(ScalarLayout {
            scope: "native_scalar_helpers",
            mass_tonnes,
            clearance,
            compression,
            spring_length,
            track_length,
            hard_ratio,
        })
    }

    pub fn geometry(&self, mass_kg: f64, geometry: Geometry) -> Result<ScalarLayout, &'static str> {
        let [min, max] = geometry.chassis_bounds;
        if min
            .0
            .iter()
            .chain(&max.0)
            .chain([&geometry.hull_min_y, &geometry.hull_position_y])
            .any(|v| !v.is_finite() || v.abs() > 1_000_000.0)
            || (0..3).any(|i| min.0[i] >= max.0[i])
        {
            return Err("invalid chassis geometry");
        }
        let height = max.0[1] - min.0[1];
        let c = &self.constants;
        let clearance = ((geometry.hull_position_y + geometry.hull_min_y) * c.clearance)
            .clamp(c.clearance_min * height, c.clearance_max * height);
        self.scalar_layout(mass_kg, clearance, max.0[2] - min.0[2])
    }
}
