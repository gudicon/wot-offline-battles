//! Selected carrying load and static spring setup. Wheel placement and the
//! native settings constructor's weight initialization remain separate owners.
use crate::{
    engine_settings::scalar,
    solver::Error,
    spring::{self, Spring},
};
use serde_json::Value;

#[derive(Clone, Copy, Debug)]
pub struct SelectedSuspension {
    pub load_scale: f32,
    pub damping: f32,
    pub springs: [Spring; 5],
    /// Per-wheel values, repeated on the two sides of each pair.
    pub load_shares: [f32; 5],
    pub rest_compressions: [f32; 5],
}

fn convert(error: spring::Error) -> Error {
    match error {
        spring::Error::NonFiniteInput => Error::NonFiniteInput,
        spring::Error::UndefinedResult => Error::UndefinedResult,
    }
}

impl SelectedSuspension {
    /// Join static setup with selected travel geometry. The current reference
    /// axis (mode +0x1b8) and per-wheel axis factors (+0x3bc) belong to the
    /// phase owner and must be supplied explicitly, without guessed defaults.
    pub fn spring_mounts(
        &self,
        mode: &Value,
        layout: &crate::wheel_layout::WheelLayout,
        reference_axis: f32,
        axis_factors: [f32; 10],
    ) -> Result<[crate::suspension::SpringMount; 10], Error> {
        let chassis = mode.get("chassis").ok_or(Error::MissingMaterial)?;
        let penetration = scalar(chassis, "wheelPenetration")?;
        let clearance = scalar(chassis, "clearance")?;
        let radius = scalar(chassis, "wheelRadius")?;
        if ![reference_axis]
            .into_iter()
            .chain(axis_factors)
            .chain(layout.mounts.into_iter().flatten())
            .all(f32::is_finite)
        {
            return Err(Error::NonFiniteInput);
        }
        Ok(std::array::from_fn(|wheel| {
            crate::suspension::SpringMount {
                local_mount: layout.mounts[wheel],
                reference_axis,
                axis_factor: axis_factors[wheel],
                penetration,
                clearance,
                radius,
                rest_compression: self.rest_compressions[wheel / 2],
                spring: self.springs[wheel / 2],
                damping: self.damping,
            }
        }))
    }

    /// Weights are explicit native settings +0x40, independent of the selected
    /// stiffnessFactors at +0x2c. Do not infer one array from the other.
    pub fn from_mode(mode: &Value, weights: [f32; 5]) -> Result<Self, Error> {
        let chassis = mode.get("chassis").ok_or(Error::MissingMaterial)?;
        let factors = chassis
            .get("stiffnessFactors")
            .and_then(Value::as_array)
            .filter(|values| values.len() == 5)
            .ok_or(Error::MissingMaterial)?;
        let mut narrowed = [0.; 5];
        for (index, value) in factors.iter().enumerate() {
            narrowed[index] = value.as_f64().ok_or(Error::MissingMaterial)? as f32;
            if !narrowed[index].is_finite() {
                return Err(Error::NonFiniteInput);
            }
        }
        let stiffness0 = scalar(chassis, "stiffness0")?;
        let stiffness1 = scalar(chassis, "stiffness1")?;
        let damping = scalar(chassis, "damping")?;
        let load_scale = spring::load_scale(
            scalar(mode, "fullMass")?,
            scalar(mode, "gravity")?,
            scalar(chassis, "chassisMassFraction")?,
        )
        .map_err(convert)?;
        let load_shares = spring::load_shares(weights).map_err(convert)?;
        let springs = narrowed.map(|factor| Spring {
            stiffness0,
            stiffness1,
            factor,
        });
        let mut rest_compressions = [0.; 5];
        for index in 0..5 {
            rest_compressions[index] = springs[index]
                .static_compression(load_scale, load_shares[index])
                .map_err(convert)?;
        }
        Ok(Self {
            load_scale,
            damping,
            springs,
            load_shares,
            rest_compressions,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn selected_load_keeps_weights_separate_from_stiffness_and_duplicates_each_side() {
        let mode = json!({"fullMass": 20., "gravity": 10., "chassis": {
            "chassisMassFraction": 0.25, "stiffness0": 100., "stiffness1": 0.,
            "damping": 3., "stiffnessFactors": [1., 2., 3., 4., 5.]}});
        let result = SelectedSuspension::from_mode(&mode, [1.; 5]).unwrap();
        assert_eq!(result.load_scale, 150.);
        assert_eq!(result.load_shares, [0.1; 5]);
        for (index, compression) in result.rest_compressions.iter().enumerate() {
            assert_eq!(*compression, (15_f64 / (100. * (index + 1) as f64)) as f32);
        }
        assert!(SelectedSuspension::from_mode(&mode, [0.; 5]).is_err());
        let mut missing = mode.clone();
        missing["chassis"]
            .as_object_mut()
            .unwrap()
            .remove("stiffnessFactors");
        assert!(SelectedSuspension::from_mode(&missing, [1.; 5]).is_err());
    }
}
