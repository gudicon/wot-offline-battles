//! Suspension setup reused from the working Python server's vehicle_physics.
//!
//! This is the existing ordinary-client projection, not recovered retail WG
//! suspension tuning. The native constraint solver remains a separate owner.
use crate::{
    physics::{Geometry, Parameters},
    vehicle_modes::DescriptorGeometry,
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

pub const GRAVITY_FACTOR: f64 = 1.25;
const GRAVITY: f64 = 9.81 * GRAVITY_FACTOR;

#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct Projection {
    pub body_height: f64,
    pub clearance: f64,
    pub road_wheel_positions: [f64; 5],
    pub track_gauge_factor: f64,
    pub stiffness0: f64,
    pub stiffness1: f64,
    pub damping: f64,
    pub hull_inertia_factors: [f64; 3],
}

/// Stiffness and damping of one wheel, in the tonne-based units of the native
/// solver. Both follow the vehicle's mass.
pub fn springs(mass_kg: f64, clearance: f64, compression_ratio: f64) -> [f64; 2] {
    let rest_length = clearance / compression_ratio.max(0.01);
    let compression = (rest_length - clearance).max(0.01);
    let sprung_mass = mass_kg / 10.;
    let stiffness = sprung_mass * GRAVITY / compression;
    // Existing source: base damping ratio .75, scale .25 and absent
    // shipped-client damping refinement zero. The .55..1.25 bounds leave
    // that existing .75 value unchanged.
    let damping = 2. * 0.75 * (stiffness * sprung_mass).sqrt();
    [stiffness * 0.001, damping * 0.001]
}

impl Projection {
    /// Match derive_suspension_params for the shipped client's ordinary
    /// chassis (no server-only detailed suspension refinements).
    pub fn from_geometry(
        parameters: &Parameters,
        mass_kg: f64,
        geometry: &DescriptorGeometry,
    ) -> Result<Self, &'static str> {
        let body_height =
            f64::from(geometry.chassis_bounds[1][1]) - f64::from(geometry.chassis_bounds[0][1]);
        let clearance_raw =
            f64::from(geometry.hull_position[1]) + f64::from(geometry.hull_bounds[0][1]);
        if !body_height.is_finite()
            || body_height <= 0.
            || !clearance_raw.is_finite()
            || clearance_raw <= 0.
        {
            return Err("invalid copied suspension geometry");
        }
        let layout = parameters.geometry(
            mass_kg,
            Geometry {
                chassis_bounds: geometry
                    .chassis_bounds
                    .map(|b| crate::geometry::Vec3(b.map(f64::from))),
                hull_min_y: f64::from(geometry.hull_bounds[0][1]),
                hull_position_y: f64::from(geometry.hull_position[1]),
            },
        )?;
        let [stiffness, damping] = springs(mass_kg, layout.clearance, layout.compression);
        let step = layout.track_length / 4.;
        let result = Self {
            body_height,
            clearance: layout.clearance,
            road_wheel_positions: std::array::from_fn(|i| {
                -layout.track_length * 0.5 + step * i as f64
            }),
            track_gauge_factor: 2. * 0.45,
            // The working spring law is linear.
            stiffness0: stiffness,
            stiffness1: 0.,
            damping,
            hull_inertia_factors: [1., 1., 1.8],
        };
        if ![result.stiffness0, result.damping]
            .into_iter()
            .all(f64::is_finite)
        {
            return Err("copied suspension arithmetic overflow");
        }
        Ok(result)
    }

    /// Apply before configurePhysicsMode's geometry/mass projection. This
    /// replaces common placeholders in the explicit scenario generator only;
    /// it never fills a missing field when loading an arbitrary tank profile.
    pub fn configuration(&self, input: &Value) -> Result<Value, &'static str> {
        let mut result = input.clone();
        let chassis = result
            .get_mut("chassis")
            .and_then(Value::as_object_mut)
            .ok_or("missing selected chassis configuration")?;
        for (name, value) in [
            ("bodyHeight", json!(self.body_height)),
            ("clearance", json!(self.clearance)),
            ("roadWheelPositions", json!(self.road_wheel_positions)),
            ("trackGaugeFactor", json!(self.track_gauge_factor)),
            ("stiffness0", json!(self.stiffness0)),
            ("stiffness1", json!(self.stiffness1)),
            ("stiffnessFactors", json!([1., 1., 1., 1., 1.])),
            ("damping", json!(self.damping)),
            ("hullInertiaFactors", json!(self.hull_inertia_factors)),
        ] {
            chassis.insert(name.into(), value);
        }
        Ok(result)
    }
}
