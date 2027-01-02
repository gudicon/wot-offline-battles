//! #1513 configured WGVehiclePhysics centerOfMass and core-to-model offset.
use crate::{solver::Error, wheel_layout::WheelLayout};
use serde_json::Value;

/// Creation-time origin only. configurePhysics computes its Y from the normal
/// configuration after native configure(), and reads hullCOMZ from the selected
/// chassis. Later mode switches do not rerun this Python assignment.
pub fn from_configured_modes(normal: &Value, selected: &Value) -> Result<[f32; 3], Error> {
    let scalar = |key: &str| -> Result<f64, Error> {
        let value = normal[key].as_f64().ok_or(Error::MissingMaterial)?;
        if !value.is_finite() {
            return Err(Error::NonFiniteInput);
        }
        Ok(value)
    };
    // physics_shared.configurePhysics offsets 335..410: Python double
    // arithmetic first, then one native Vector3 component narrowing.
    let y =
        ((scalar("clearance")? + scalar("bodyHeight")? * 0.5) + scalar("hullCOMShiftY")?) as f32;
    let z = WheelLayout::hull_com_z(selected)?;
    if !y.is_finite() {
        return Err(Error::UndefinedResult);
    }
    // f56e1a..f56e52 negates all three stored COM words. Its transform and
    // f56e57..f56e84 add the rotated result to the current physical center.
    Ok([-0_f32, -y, -z])
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn normal_height_and_selected_axle_center_have_separate_owners() {
        let normal = json!({"clearance":0.25,"bodyHeight":2.,"hullCOMShiftY":-0.125});
        let selected = json!({"clearance":99.,"bodyHeight":99.,"hullCOMShiftY":99.,
            "chassis":{"roadWheelPositions":[-4.,-1.,0.,2.,8.]}});
        let offset = from_configured_modes(&normal, &selected).unwrap();
        assert_eq!(offset[0].to_bits(), (-0_f32).to_bits());
        assert_eq!(offset[1..], [-1.125, -1.]);
    }

    #[test]
    fn missing_effective_geometry_never_becomes_an_origin_guess() {
        let normal = json!({"clearance":0.25,"bodyHeight":2.,"hullCOMShiftY":-0.125});
        assert!(from_configured_modes(&normal, &json!({})).is_err());
        assert!(from_configured_modes(&json!({}), &normal).is_err());
        assert!(
            from_configured_modes(
                &normal,
                &json!({"chassis":{
            "roadWheelPositions":[0.,1.,2.,3.,1e300]}})
            )
            .is_err()
        );
    }
}
