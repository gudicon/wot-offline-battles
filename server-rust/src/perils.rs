//! What the map itself does to a vehicle: drowning and hard landings.
//!
//! Ports `_advance_bot_drowning`, `_water_sensor_level` and
//! `_apply_bot_fall_damage` of the working adapter. Its overturn law has no
//! place here: `tank::Session` never lets a hull lean that far.
use crate::{environment::Environment, geometry::Vec3};

pub const DROWNING_US: u64 = 10_000_000;
/// The source looks for a surface from this height above the vehicle.
const SURFACE_REACH: f64 = 20.;
/// Impacts up to this speed, a drop of about four metres, are free.
const SAFE_SPEED: f64 = 10.;
const DAMAGE_PER_SPEED: f64 = 0.03;

/// Health which a landing at this closing speed costs.
pub fn fall_damage(max_health: u32, impact_speed: f64) -> u32 {
    let excess = (impact_speed.abs() - SAFE_SPEED).max(0.);
    (f64::from(max_health) * excess * DAMAGE_PER_SPEED) as u32
}

/// Whether water covers the turret ring, the point of #1513's WaterSensor.
pub fn submerged(environment: &Environment, vehicle: Vec3, turret_ring: Vec3) -> bool {
    let [x, y, z] = vehicle.0;
    environment
        .water_surface(x, z, y + SURFACE_REACH)
        .is_some_and(|surface| surface > turret_ring.0[1])
}

/// Continuous time under water. Coming up once forgets all of it.
#[derive(Clone, Copy, Debug, Default)]
pub struct Breath(Option<u64>);

impl Breath {
    /// Return whether the crew has just drowned.
    pub fn advance(&mut self, submerged: bool, elapsed_us: u64) -> bool {
        let before = self.0.unwrap_or(0);
        self.0 = submerged.then(|| before + elapsed_us);
        submerged && before <= DROWNING_US && before + elapsed_us > DROWNING_US
    }

    pub fn held_us(&self) -> Option<u64> {
        self.0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn landings_cost_what_the_python_source_takes() {
        // vehicle_physics.fall_damage(max_health, impact_speed)
        for (health, speed, damage) in [
            (90, 9.9, 0),
            (90, 10., 0),
            (90, 10.3, 0),
            (1000, 12.5, 75),
            (1000, -12.5, 75),
            (1950, 17.37, 431),
            (440, 45., 462),
        ] {
            assert_eq!(fall_damage(health, speed), damage, "{health} {speed}");
        }
    }

    #[test]
    fn only_continuous_time_under_water_drowns_and_only_once() {
        let mut breath = Breath::default();
        assert!(!breath.advance(true, 9_000_000));
        assert!(!breath.advance(false, 100_000));
        assert_eq!(breath.held_us(), None);
        assert!(!breath.advance(true, DROWNING_US));
        assert!(breath.advance(true, 1));
        assert!(!breath.advance(true, 1_000_000));
    }
}
