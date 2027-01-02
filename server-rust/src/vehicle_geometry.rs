//! Server-owned bounds of authored BSP faces, not native loader-bounds parity
//! or a finite moving-hull collider.
use crate::{
    CLIENT_BUILD,
    geometry::Vec3,
    physics::Geometry,
    vehicle::{Catalogue, Selection},
};
use serde::{Deserialize, Serialize};
use std::{
    collections::BTreeMap,
    io::{self, Read},
};

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct GeometryCatalogue {
    format: String,
    client_build: String,
    vehicles: BTreeMap<String, Resource<Vehicle>>,
}

#[derive(Debug, Deserialize)]
#[serde(tag = "status", rename_all = "snake_case", deny_unknown_fields)]
enum Resource<T> {
    Available { data: T },
    Unavailable { reason: String },
}

impl<T> Resource<T> {
    fn valid_reason(&self) -> bool {
        match self {
            Self::Unavailable { reason } => !reason.is_empty() && reason.len() <= 2048,
            Self::Available { .. } => true,
        }
    }
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct BspBounds {
    pub model: String,
    pub bounds: [Vec3; 2],
    pub triangles: u32,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct Chassis {
    bsp: BspBounds,
    hull_position: Vec3,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct Vehicle {
    hull: Resource<BspBounds>,
    chassis: BTreeMap<String, Resource<Chassis>>,
}

#[derive(Debug, Serialize)]
pub struct ResolvedGeometry {
    pub scope: &'static str,
    pub selection: Selection,
    pub mass_kg: f64,
    pub hull: BspBounds,
    pub chassis: BspBounds,
    pub hull_position: Vec3,
    pub input: Geometry,
}

fn bounds_valid(bsp: &BspBounds) -> bool {
    bsp.triangles > 0
        && bsp.triangles <= 1_000_000
        && bsp.model.starts_with("vehicles/")
        && bsp.model.ends_with(".model")
        && bsp.model == bsp.model.to_lowercase()
        && !bsp.model.contains(':')
        && !bsp.model.starts_with("vehicles/russian/r00_placeholder/")
        && bsp.model.len() <= 512
        && !bsp
            .model
            .split('/')
            .any(|p| p.is_empty() || p == "." || p == "..")
        && bsp
            .bounds
            .iter()
            .flat_map(|p| p.0)
            .all(|v| v.is_finite() && v.abs() <= 1_000_000.0)
        && (0..3).all(|i| bsp.bounds[0].0[i] < bsp.bounds[1].0[i])
}

impl GeometryCatalogue {
    pub fn read(reader: impl Read) -> io::Result<Self> {
        let mut bytes = Vec::new();
        reader.take(16 * 1024 * 1024 + 1).read_to_end(&mut bytes)?;
        if bytes.len() > 16 * 1024 * 1024 {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "vehicle geometry catalogue too large",
            ));
        }
        let asset: Self = serde_json::from_slice(&bytes)?;
        asset
            .validate()
            .map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e))?;
        Ok(asset)
    }

    fn validate(&self) -> Result<(), &'static str> {
        if self.format != "wot-chassis-bsp-geometry-v1" || self.client_build != CLIENT_BUILD {
            return Err("unsupported vehicle geometry identity");
        }
        if self.vehicles.is_empty() || self.vehicles.len() > 4096 {
            return Err("invalid vehicle geometry count");
        }
        for (name, resource) in &self.vehicles {
            if !resource.valid_reason() {
                return Err("invalid unavailable geometry reason");
            }
            if name.len() > 160 || !name.contains(':') {
                return Err("invalid vehicle geometry name");
            }
            let Resource::Available { data } = resource else {
                continue;
            };
            if !data.hull.valid_reason() {
                return Err("invalid unavailable hull reason");
            }
            if let Resource::Available { data: bsp } = &data.hull {
                if !bounds_valid(bsp) {
                    return Err("invalid hull BSP bounds");
                }
            }
            if data.chassis.is_empty() || data.chassis.len() > 256 {
                return Err("invalid chassis geometry count");
            }
            for (name, resource) in &data.chassis {
                if !resource.valid_reason() {
                    return Err("invalid unavailable chassis reason");
                }
                if name.is_empty() || name.len() > 128 {
                    return Err("invalid chassis geometry name");
                }
                if let Resource::Available { data } = resource {
                    if !bounds_valid(&data.bsp)
                        || !data
                            .hull_position
                            .0
                            .iter()
                            .all(|v| v.is_finite() && v.abs() <= 1_000_000.0)
                    {
                        return Err("invalid chassis BSP geometry");
                    }
                }
            }
        }
        Ok(())
    }

    pub fn resolve(
        &self,
        catalogue: &Catalogue,
        selection: &Selection,
    ) -> Result<ResolvedGeometry, &'static str> {
        // Validate every installed module, not just a matching geometry key.
        let drive = catalogue.resolve(selection)?;
        let Resource::Available { data } = self
            .vehicles
            .get(&selection.vehicle)
            .ok_or("vehicle_geometry_unavailable")?
        else {
            return Err("vehicle_geometry_unavailable");
        };
        let Resource::Available { data: hull } = &data.hull else {
            return Err("hull_geometry_unavailable");
        };
        let Resource::Available { data: chassis } = data
            .chassis
            .get(&selection.chassis)
            .ok_or("chassis_geometry_unavailable")?
        else {
            return Err("chassis_geometry_unavailable");
        };
        Ok(ResolvedGeometry {
            scope: "authored_chassis_bsp_bounds",
            selection: selection.clone(),
            mass_kg: drive.mass_kg,
            hull: hull.clone(),
            chassis: chassis.bsp.clone(),
            hull_position: chassis.hull_position,
            input: Geometry {
                chassis_bounds: chassis.bsp.bounds,
                hull_min_y: hull.bounds[0].0[1],
                hull_position_y: chassis.hull_position.0[1],
            },
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn fixture() -> serde_json::Value {
        serde_json::from_slice(include_bytes!("../tests/fixtures/vehicle-geometry.json")).unwrap()
    }
    fn load(value: &serde_json::Value) -> io::Result<GeometryCatalogue> {
        GeometryCatalogue::read(serde_json::to_vec(value).unwrap().as_slice())
    }
    fn selection() -> Selection {
        serde_json::from_value(serde_json::json!({"vehicle":"ussr:R11_MS-1","chassis":"T-18Bis","engine":"GAZ-M1","fuel_tank":"Small","radio":"_71-TK-1","turrets":[{"turret":"T-18_mod","gun":"_37mm_Gochkins"}]})).unwrap()
    }
    fn catalogue() -> Catalogue {
        Catalogue::read(include_bytes!("../tests/fixtures/bare-vehicles.json").as_slice()).unwrap()
    }

    #[test]
    fn selected_authored_bounds_drive_the_scalar_layout_without_query_dimensions() {
        let geometries = load(&fixture()).unwrap();
        let result = geometries.resolve(&catalogue(), &selection()).unwrap();
        assert_eq!(result.mass_kg, 4759.0);
        assert_eq!(result.hull.triangles, 228);
        assert_eq!(result.chassis.triangles, 368);
        let parameters = crate::physics::Parameters::read(
            include_bytes!("../tests/fixtures/physics.json").as_slice(),
        )
        .unwrap();
        let layout = parameters.geometry(result.mass_kg, result.input).unwrap();
        assert_eq!(
            layout.clearance,
            (1.0383089780807495 - 0.028047790750861168) * 0.6
        );
        assert_eq!(
            layout.track_length,
            (1.894601821899414 + 1.573473572731018) * 0.6
        );
    }

    #[test]
    fn missing_collision_and_wrong_modules_fail_without_substitution() {
        let mut value = fixture();
        value["vehicles"]["ussr:R11_MS-1"]["data"]["hull"] =
            serde_json::json!({"status":"unavailable","reason":"no BSP"});
        assert_eq!(
            load(&value)
                .unwrap()
                .resolve(&catalogue(), &selection())
                .unwrap_err(),
            "hull_geometry_unavailable"
        );
        value = fixture();
        value["vehicles"]["ussr:R11_MS-1"]["data"]["chassis"]["T-18Bis"] =
            serde_json::json!({"status":"unavailable","reason":"no BSP"});
        assert_eq!(
            load(&value)
                .unwrap()
                .resolve(&catalogue(), &selection())
                .unwrap_err(),
            "chassis_geometry_unavailable"
        );
        let mut selected = selection();
        selected.engine = "unknown-engine".into();
        assert_eq!(
            load(&fixture())
                .unwrap()
                .resolve(&catalogue(), &selected)
                .unwrap_err(),
            "vehicle_component_not_installable"
        );
    }

    #[test]
    fn malformed_source_bounds_and_wrong_build_fail_before_a_room_loads() {
        let mut value = fixture();
        value["client_build"] = "another-build".into();
        assert!(load(&value).is_err());
        value = fixture();
        value["vehicles"]["ussr:R11_MS-1"]["data"]["hull"]["data"]["bounds"][1][0] = (-10).into();
        assert!(load(&value).is_err());
        value = fixture();
        value["vehicles"]["ussr:R11_MS-1"]["data"]["chassis"]["T-18Bis"]["data"]["bsp"]["triangles"] =
            0.into();
        assert!(load(&value).is_err());
    }
}
