//! Synthetic box vehicle with known plates; no value is a vehicle resource.
use serde_json::{Value, json};
use wot_offline_server::CLIENT_BUILD;

/// An axis-aligned hull box made of one material kind.
fn slab(low: [f64; 3], high: [f64; 3], kind: u32) -> Vec<Value> {
    let corner = |i: usize| -> [f64; 3] {
        std::array::from_fn(|axis| {
            if (i >> axis) & 1 == 1 {
                high[axis]
            } else {
                low[axis]
            }
        })
    };
    [
        [0, 1, 3],
        [0, 3, 2],
        [4, 5, 7],
        [4, 7, 6],
        [0, 1, 5],
        [0, 5, 4],
        [2, 3, 7],
        [2, 7, 6],
        [0, 2, 6],
        [0, 6, 4],
        [1, 3, 7],
        [1, 7, 5],
    ]
    .iter()
    .map(|face| json!({"vertices":face.map(corner),"kind":kind}))
    .collect()
}

fn material(armor: f64, structural: bool) -> Value {
    json!({"armor":armor,"vehicle_damage_factor":if structural {1.} else {0.},
        "use_hit_angle":structural,"may_ricochet":structural,"collide_once_only":!structural,
        "check_caliber_for_ricochet":true,"check_caliber_for_hit_angle_norm":true})
}

fn component(low: [f64; 3], high: [f64; 3], armor: f64, structural: bool) -> Value {
    json!({"triangles":slab(low, high, 1),"bounds":[low,high],
        "materials":{"1":material(armor, structural)}})
}

/// Ordinary module data without any interior surface or exposed material, so
/// armour tests see no module effects.
fn internals() -> Value {
    let devices: serde_json::Map<_, _> = [
        "ammoBayHealth",
        "engineHealth",
        "fuelTankHealth",
        "gunHealth",
        "leftTrackHealth",
        "radioHealth",
        "rightTrackHealth",
        "surveyingDeviceHealth",
        "turretRotatorHealth",
    ]
    .into_iter()
    .map(|name| (name.into(), json!({"max_health":100,"regen_health":50})))
    .collect();
    json!({"devices":devices,
        "crew":[{"name":"commanderHealth","roles":["commander","gunner","loader","radioman"]},
            {"name":"driverHealth","roles":["driver"]}],
        "fire_chance":1.,"minimum_fire_damage":10.,
        "tracks":{"front":1.,"rear":-1.,"bulk_factor":2.},"zones":[]})
}

/// A 2 x 2 x 4 m hull at z = 50 behind side tracks, 100 health, facing +Z.
pub fn definition(armor: f64) -> Value {
    let selection = json!({"vehicle":"test:box","chassis":"c","engine":"e","fuel_tank":"f",
        "radio":"r","turrets":[{"turret":"t","gun":"g"}]});
    json!({"format":"wot-development-target-v1",
        "state_scope":"controlled_development_scenario",
        "map_identity":{"client_build":CLIENT_BUILD,"map":"06_ensk"},"selection":selection,
        "pose":{"position":[0.,0.,50.],"yaw":0.,"pitch":0.,"roll":0.,
            "turret_yaw":0.,"gun_pitch":0.},
        "armor":{"format":"wot-vehicle-armor-v2","client_build":CLIENT_BUILD,
            "selection":{"vehicle":"test:box","chassis":"c","turret":"t","gun":"g",
                "engine":"e","fuel_tank":"f","radio":"r"},
            "max_health":100,
            "mounts":{"hull_position":[0.,1.,0.],"turret_positions":[[0.,2.,0.]],
                "gun_position":[0.,0.5,1.]},
            "components":{
                "chassis":component([-1.5, 0., -2.], [-1.2, 1., 2.], 5., false),
                "hull":component([-1., 0., -2.], [1., 2., 2.], armor, true),
                "turret":component([-0.5, 0., -0.5], [0.5, 1., 0.5], armor, true),
                "gun":component([-0.1, -0.1, 0.], [0.1, 0.1, 2.], 10., false)},
            "internals":internals()}})
}
