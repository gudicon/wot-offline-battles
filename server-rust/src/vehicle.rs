//! Default-mode bare modules only. Equipment, crew, native dynamics and art
//! availability are not inferred from this resource catalogue.
use crate::CLIENT_BUILD;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::io::{self, Read};

#[derive(Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Catalogue {
    format: String,
    client_build: String,
    vehicles: BTreeMap<String, Record>,
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fixture() -> serde_json::Value {
        serde_json::from_str(include_str!("../tests/fixtures/bare-vehicles.json")).unwrap()
    }

    fn selection() -> Selection {
        Selection {
            vehicle: "ussr:R11_MS-1".into(),
            chassis: "T-18Bis".into(),
            engine: "GAZ-M1".into(),
            fuel_tank: "Small".into(),
            radio: "_71-TK-1".into(),
            turrets: vec![TurretSelection {
                turret: "T-18_mod".into(),
                gun: "_37mm_Gochkins".into(),
            }],
        }
    }

    fn load(value: &serde_json::Value) -> io::Result<Catalogue> {
        Catalogue::read(serde_json::to_vec(value).unwrap().as_slice())
    }

    #[test]
    fn mounted_mass_uses_the_selected_gun_and_explicit_bare_scope() {
        let catalogue = load(&fixture()).unwrap();
        let mut selection = selection();
        let bare = catalogue.resolve(&selection).unwrap();
        assert_eq!(bare.mass_kg, 4759.0);
        assert_eq!(bare.engine_power_w, 40452.5);
        assert_eq!(bare.speed_m_s, [8.88896, 2.22224]);
        assert_eq!(bare.scope, "default_mode_bare_modules");
        selection.turrets[0].gun = "_45mm_mod_1932".into();
        assert_eq!(catalogue.resolve(&selection).unwrap().mass_kg, 4895.0);
    }

    #[test]
    fn unresolved_mounts_fail_locally_without_replacing_a_component() {
        let catalogue = load(&fixture()).unwrap();
        let mut selected = selection();
        selected.engine = "another-vehicle-engine".into();
        assert_eq!(
            catalogue.resolve(&selected).unwrap_err(),
            "vehicle_component_not_installable"
        );
        selected = selection();
        selected.turrets.clear();
        assert_eq!(
            catalogue.resolve(&selected).unwrap_err(),
            "turret_slot_count_mismatch"
        );
        selected = selection();
        selected.vehicle = "ussr:Missing".into();
        assert_eq!(
            catalogue.resolve(&selected).unwrap_err(),
            "vehicle_data_unavailable"
        );
        selected.vehicle = "ussr:Unknown".into();
        assert_eq!(catalogue.resolve(&selected).unwrap_err(), "unknown_vehicle");
        assert_eq!(catalogue.resolve(&selection()).unwrap().mass_kg, 4759.0);
    }

    #[test]
    fn every_turret_slot_contributes_its_own_gun_and_weight() {
        let mut value = fixture();
        let slots = value["vehicles"]["ussr:R11_MS-1"]["data"]["turrets"]
            .as_array_mut()
            .unwrap();
        slots.push(slots[0].clone());
        let mut selected = selection();
        selected.turrets.push(selected.turrets[0].clone());
        assert_eq!(
            load(&value).unwrap().resolve(&selected).unwrap().mass_kg,
            5103.0
        );
    }

    #[test]
    fn selected_chassis_joins_the_development_ground_model() {
        use crate::development_grounds::{DevelopmentGrounds, selected_grounds};
        let model =
            DevelopmentGrounds::read(include_bytes!("../development-ground-model.json")).unwrap();
        let catalogue = load(&fixture()).unwrap();
        let grounds = selected_grounds(&catalogue, &selection(), &model).unwrap();
        // Client medium value unchanged; firm and soft follow terrainResistance.
        let medium = 0.0966000035405159_f64;
        assert_eq!(grounds["sand"]["medium"]["rollingFriction"], medium);
        let ratio = |value: f64| f64::from((medium * (value / 1.2000000476837158)) as f32);
        assert_eq!(grounds["ground"]["firm"]["rollingFriction"], ratio(1.));
        assert_eq!(
            grounds["soft"]["rollingFriction"],
            ratio(2.0999999046325684)
        );

        let mut value = fixture();
        value["vehicles"]["ussr:R11_MS-1"]["data"]["client_physics"]["chassis"]["T-18Bis"]["sand"] =
            serde_json::json!(0.2);
        assert_eq!(
            selected_grounds(&load(&value).unwrap(), &selection(), &model).unwrap_err(),
            "development_grounds_rejected"
        );
        let mut selected = selection();
        selected.vehicle = "ussr:Missing".into();
        assert_eq!(
            selected_grounds(&catalogue, &selected, &model).unwrap_err(),
            "vehicle_data_unavailable"
        );
    }

    #[test]
    fn selected_client_projection_keeps_original_units_and_material_names() {
        let catalogue = load(&fixture()).unwrap();
        let projection = catalogue.resolve_client_physics(&selection()).unwrap();
        assert_eq!(projection.smpl_engine_power, 58.15045928955078);
        assert_eq!(
            projection.ground_rolling_friction["sand"],
            0.0966000035405159
        );
        assert_eq!(projection.scope, "client_detailed_projection");
        assert_ne!(
            projection.smpl_engine_power,
            catalogue.resolve(&selection()).unwrap().engine_power_w
        );
    }

    #[test]
    fn absent_client_physics_does_not_fall_back_to_bare_engine_power() {
        let mut value = fixture();
        value["vehicles"]["ussr:R11_MS-1"]["data"]["client_physics"]["engines"] =
            serde_json::json!({});
        let catalogue = load(&value).unwrap();
        assert_eq!(
            catalogue.resolve_client_physics(&selection()).unwrap_err(),
            "client_physics_engine_unavailable"
        );
        assert_eq!(catalogue.resolve(&selection()).unwrap().mass_kg, 4759.0);
        value["vehicles"]["ussr:R11_MS-1"]["data"]["client_physics"] =
            serde_json::json!({"status":"unavailable","reason":"no physics source"});
        assert_eq!(
            load(&value)
                .unwrap()
                .resolve_client_physics(&selection())
                .unwrap_err(),
            "client_physics_unavailable"
        );
    }

    #[test]
    fn zero_mass_casemate_turrets_remain_valid() {
        let mut value = fixture();
        value["vehicles"]["ussr:R11_MS-1"]["data"]["turrets"][0][0]["mass_kg"] = 0.into();
        assert_eq!(
            load(&value).unwrap().resolve(&selection()).unwrap().mass_kg,
            4519.0
        );
    }

    #[test]
    fn malformed_catalogues_are_rejected_before_serving() {
        let mut wrong = fixture();
        wrong["client_build"] = "another-build".into();
        assert!(load(&wrong).is_err());
        for field in ["chassis", "engines", "fuel_tanks", "radios"] {
            let mut value = fixture();
            let rows = value["vehicles"]["ussr:R11_MS-1"]["data"][field]
                .as_array_mut()
                .unwrap();
            rows.push(rows[0].clone());
            assert!(load(&value).is_err(), "duplicate {field}");
        }
        let mut value = fixture();
        value["vehicles"]["ussr:R11_MS-1"]["data"]["hull_mass_kg"] = (-1).into();
        assert!(load(&value).is_err());
        assert!(Catalogue::read(&b"{\"format\":"[..]).is_err());
    }
}

#[derive(Debug, Deserialize, Serialize)]
#[serde(tag = "status", rename_all = "snake_case", deny_unknown_fields)]
enum Record {
    Available { data: DriveType },
    Unavailable { reason: String },
}

#[derive(Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Mass {
    name: String,
    mass_kg: f64,
}

#[derive(Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Engine {
    name: String,
    mass_kg: f64,
    power_w: f64,
}

#[derive(Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Chassis {
    name: String,
    mass_kg: f64,
    max_load_kg: f64,
    rotation_rad_s: f64,
    /// Absent in catalogues exported before this field.
    #[serde(default)]
    rotation_is_around_center: Option<bool>,
    terrain_resistance: [f64; 3],
}

#[derive(Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Turret {
    name: String,
    mass_kg: f64,
    guns: Vec<Mass>,
}

#[derive(Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct DriveType {
    hull_mass_kg: f64,
    speed_m_s: [f64; 2],
    chassis: Vec<Chassis>,
    engines: Vec<Engine>,
    fuel_tanks: Vec<Mass>,
    radios: Vec<Mass>,
    turrets: Vec<Vec<Turret>>,
    client_physics: ClientPhysics,
}

#[derive(Debug, Deserialize, Serialize)]
#[serde(tag = "status", rename_all = "snake_case", deny_unknown_fields)]
enum ClientPhysics {
    Available {
        engines: BTreeMap<String, f64>,
        chassis: BTreeMap<String, BTreeMap<String, f64>>,
    },
    Unavailable {
        reason: String,
    },
}

#[derive(Debug, Serialize)]
pub struct SelectedClientPhysics {
    pub scope: &'static str,
    pub selection: Selection,
    // Preserve the original model's units. This is not bare engine power in W.
    pub smpl_engine_power: f64,
    pub ground_rolling_friction: BTreeMap<String, f64>,
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Selection {
    pub vehicle: String,
    pub chassis: String,
    pub engine: String,
    pub fuel_tank: String,
    pub radio: String,
    pub turrets: Vec<TurretSelection>,
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct TurretSelection {
    pub turret: String,
    pub gun: String,
}

#[derive(Debug, Serialize)]
pub struct BareDrive {
    pub scope: &'static str,
    pub selection: Selection,
    pub mass_kg: f64,
    pub max_load_kg: f64,
    pub engine_power_w: f64,
    pub speed_m_s: [f64; 2],
    pub rotation_rad_s: f64,
    /// Tracks run against each other in a pivot; otherwise one is held.
    pub rotation_is_around_center: Option<bool>,
    pub terrain_resistance: [f64; 3],
}

fn positive(value: f64) -> Result<(), &'static str> {
    if value.is_finite() && value > 0.0 {
        Ok(())
    } else {
        Err("invalid vehicle numeric field")
    }
}

fn names<'a>(values: impl IntoIterator<Item = (&'a str, f64)>) -> Result<(), &'static str> {
    let mut unique = std::collections::BTreeSet::new();
    for (name, mass) in values {
        if name.is_empty() || name.len() > 128 || !unique.insert(name) {
            return Err("invalid or duplicate vehicle component name");
        }
        if !mass.is_finite() || mass < 0.0 {
            return Err("invalid vehicle component mass");
        }
    }
    if unique.is_empty() || unique.len() > 256 {
        return Err("invalid vehicle component count");
    }
    Ok(())
}

fn choose<'a, T>(
    items: &'a [T],
    key: &str,
    name: impl Fn(&T) -> &str,
) -> Result<&'a T, &'static str> {
    items
        .iter()
        .find(|item| name(item) == key)
        .ok_or("vehicle_component_not_installable")
}

impl Catalogue {
    pub fn read(reader: impl Read) -> io::Result<Self> {
        let mut bytes = Vec::new();
        reader.take(16 * 1024 * 1024 + 1).read_to_end(&mut bytes)?;
        let asset = if bytes.len() > 16 * 1024 * 1024 {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "vehicle catalogue too large",
            ));
        } else {
            serde_json::from_slice::<Self>(&bytes)?
        };
        asset
            .validate()
            .map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e))?;
        Ok(asset)
    }

    fn validate(&self) -> Result<(), &'static str> {
        if self.format != "wot-bare-drive-prototype-v2" || self.client_build != CLIENT_BUILD {
            return Err("unsupported vehicle catalogue identity");
        }
        if self.vehicles.is_empty() || self.vehicles.len() > 4096 {
            return Err("invalid vehicle catalogue size");
        }
        for (name, record) in &self.vehicles {
            if name.len() > 160 || !name.contains(':') {
                return Err("invalid vehicle identity");
            }
            let Record::Available { data } = record else {
                continue;
            };
            positive(data.hull_mass_kg)?;
            for v in data.speed_m_s {
                positive(v)?;
            }
            names(data.chassis.iter().map(|v| (v.name.as_str(), v.mass_kg)))?;
            names(data.engines.iter().map(|v| (v.name.as_str(), v.mass_kg)))?;
            names(data.fuel_tanks.iter().map(|v| (v.name.as_str(), v.mass_kg)))?;
            names(data.radios.iter().map(|v| (v.name.as_str(), v.mass_kg)))?;
            for v in &data.chassis {
                positive(v.mass_kg)?;
                positive(v.max_load_kg)?;
                positive(v.rotation_rad_s)?;
                for r in v.terrain_resistance {
                    positive(r)?;
                }
                if v.terrain_resistance[0] <= 0.0
                    || !v.terrain_resistance.windows(2).all(|w| w[0] <= w[1])
                {
                    return Err("invalid vehicle terrain resistance");
                }
            }
            for v in &data.engines {
                positive(v.mass_kg)?;
                positive(v.power_w)?;
            }
            if let ClientPhysics::Available { engines, chassis } = &data.client_physics {
                if engines.len() > 256
                    || chassis.len() > 256
                    || engines.values().any(|v| !v.is_finite())
                    || chassis.values().any(|grounds| {
                        grounds.len() > 256 || grounds.values().any(|v| !v.is_finite())
                    })
                {
                    return Err("invalid client physics projection");
                }
            }
            for v in data.fuel_tanks.iter().chain(&data.radios) {
                positive(v.mass_kg)?;
            }
            if data.turrets.is_empty() || data.turrets.len() > 8 {
                return Err("invalid turret slot count");
            }
            for slot in &data.turrets {
                names(slot.iter().map(|v| (v.name.as_str(), v.mass_kg)))?;
                for turret in slot {
                    names(turret.guns.iter().map(|v| (v.name.as_str(), v.mass_kg)))?;
                    for gun in &turret.guns {
                        positive(gun.mass_kg)?;
                    }
                }
            }
        }
        Ok(())
    }

    pub fn len(&self) -> usize {
        self.vehicles.len()
    }
    pub fn is_empty(&self) -> bool {
        self.vehicles.is_empty()
    }

    pub fn available_len(&self) -> usize {
        self.vehicles
            .values()
            .filter(|v| matches!(v, Record::Available { .. }))
            .count()
    }

    pub fn resolve(&self, selection: &Selection) -> Result<BareDrive, &'static str> {
        let record = self
            .vehicles
            .get(&selection.vehicle)
            .ok_or("unknown_vehicle")?;
        let Record::Available { data } = record else {
            return Err("vehicle_data_unavailable");
        };
        let chassis = choose(&data.chassis, &selection.chassis, |v| &v.name)?;
        let engine = choose(&data.engines, &selection.engine, |v| &v.name)?;
        let fuel = choose(&data.fuel_tanks, &selection.fuel_tank, |v| &v.name)?;
        let radio = choose(&data.radios, &selection.radio, |v| &v.name)?;
        if selection.turrets.len() != data.turrets.len() {
            return Err("turret_slot_count_mismatch");
        }
        // Preserve __computeWeight's order, including (turret + gun) per slot.
        let mut mass =
            data.hull_mass_kg + chassis.mass_kg + engine.mass_kg + fuel.mass_kg + radio.mass_kg;
        for (slot, selected) in data.turrets.iter().zip(&selection.turrets) {
            let turret = choose(slot, &selected.turret, |v| &v.name)?;
            let gun = choose(&turret.guns, &selected.gun, |v| &v.name)?;
            mass += turret.mass_kg + gun.mass_kg;
        }
        if !mass.is_finite() || mass <= 0.0 {
            return Err("invalid mounted vehicle mass");
        }
        Ok(BareDrive {
            scope: "default_mode_bare_modules",
            selection: selection.clone(),
            mass_kg: mass,
            max_load_kg: chassis.max_load_kg,
            engine_power_w: engine.power_w,
            speed_m_s: data.speed_m_s,
            rotation_rad_s: chassis.rotation_rad_s,
            rotation_is_around_center: chassis.rotation_is_around_center,
            terrain_resistance: chassis.terrain_resistance,
        })
    }

    pub fn resolve_client_physics(
        &self,
        selection: &Selection,
    ) -> Result<SelectedClientPhysics, &'static str> {
        self.resolve(selection)?;
        let Record::Available { data } = &self.vehicles[&selection.vehicle] else {
            unreachable!()
        };
        let ClientPhysics::Available { engines, chassis } = &data.client_physics else {
            return Err("client_physics_unavailable");
        };
        let power = engines
            .get(&selection.engine)
            .ok_or("client_physics_engine_unavailable")?;
        let grounds = chassis
            .get(&selection.chassis)
            .filter(|v| !v.is_empty())
            .ok_or("client_physics_chassis_unavailable")?;
        Ok(SelectedClientPhysics {
            scope: "client_detailed_projection",
            selection: selection.clone(),
            smpl_engine_power: *power,
            ground_rolling_friction: grounds.clone(),
        })
    }
}
