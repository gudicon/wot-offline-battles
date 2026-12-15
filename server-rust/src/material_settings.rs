//! Native Chassis material records and contact profile construction.
//! Inputs are the already selected/projected `chassis` dictionary. Effective
//! resource provenance and native hit IDs remain explicit caller contracts.
use crate::{machine::Material, physics_runtime::RuntimeParameters, solver::Error};
use serde_json::Value;

pub const GROUND_FIELDS: [&str; 10] = [
    "dirtCumulationRate",
    "dirtReleaseRate",
    "dirtSideVelocity",
    "maxDirt",
    "hbComSideFriction",
    "sideFriction",
    "fwdFriction",
    "rollingFriction",
    "hbSideFrictionAddition",
    "rotationFactor",
];

fn number(v: &Value) -> Result<f32, Error> {
    let value = v.as_f64().ok_or(Error::NonFiniteInput)? as f32;
    if value.is_finite() {
        Ok(value)
    } else {
        Err(Error::NonFiniteInput)
    }
}
fn field<'a>(v: &'a Value, key: &str) -> Result<&'a Value, Error> {
    v.get(key).ok_or(Error::MissingMaterial)
}
fn array<const N: usize>(v: &Value) -> Result<[f32; N], Error> {
    let values = v
        .as_array()
        .filter(|v| v.len() == N)
        .ok_or(Error::MissingMaterial)?;
    let mut result = [0.; N];
    for (output, input) in result.iter_mut().zip(values) {
        *output = number(input)?;
    }
    Ok(result)
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct GroundRecord {
    pub fields: [f32; 10],
}
impl GroundRecord {
    /// 0xf830d0 requires all ten keys and narrows each scalar once.
    pub fn read(configuration: &Value) -> Result<Self, Error> {
        let mut fields = [0.; 10];
        for (i, key) in GROUND_FIELDS.into_iter().enumerate() {
            fields[i] = number(field(configuration, key)?)?;
        }
        Ok(Self { fields })
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct GroundTable {
    records: Vec<[GroundRecord; 3]>,
}
impl GroundTable {
    /// 0xf83340/0xf968d0 install every explicit group. Native storage order is
    /// soft, medium, firm; missing entries do not become generic ground data.
    pub fn read(configuration: &Value, group_count: u32) -> Result<Self, Error> {
        let source = configuration.as_object().ok_or(Error::MissingMaterial)?;
        if source.len() != group_count as usize {
            return Err(Error::MissingMaterial);
        }
        let mut records = Vec::with_capacity(source.len());
        for index in 0..group_count {
            let record = field(configuration, &index.to_string())?;
            records.push([
                GroundRecord::read(field(record, "soft")?)?,
                GroundRecord::read(field(record, "medium")?)?,
                GroundRecord::read(field(record, "firm")?)?,
            ]);
        }
        Ok(Self { records })
    }
    pub fn select_mapped(&self, mapped: i32, category: u32) -> Result<GroundRecord, Error> {
        let index = if mapped >= 0 && (mapped as usize) < self.records.len() {
            mapped as usize
        } else {
            0
        };
        let record = self.records.get(index).ok_or(Error::MissingMaterial)?;
        Ok(record[match category {
            3 => 0,
            2 => 1,
            _ => 2,
        }])
    }
    pub fn select(
        &self,
        runtime: &RuntimeParameters,
        material_id: u32,
        category: u32,
    ) -> Result<GroundRecord, Error> {
        self.select_mapped(runtime.mapped_material(material_id), category)
    }
}

#[derive(Clone, Copy, Debug)]
pub enum ContactKind {
    Terrain = 1,
    StaticObject = 2,
    DynamicObject = 3,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct GripProfile {
    points: [[f32; 2]; 2],
    count: usize,
}
impl GripProfile {
    /// Original 0xf788b0 inserts the second pair first, then the first pair.
    /// Near-equal adjacent points are dropped by a strict squared-distance test.
    pub fn from_values(values: [f32; 4]) -> Result<Self, Error> {
        if !values.into_iter().all(f32::is_finite) {
            return Err(Error::NonFiniteInput);
        }
        let points = [[values[2], values[3]], [values[0], values[1]]];
        let dy = points[1][1] - points[0][1];
        let dx = points[1][0] - points[0][0];
        Ok(Self {
            points,
            count: if (dy * dy) + (dx * dx) < 1e-8_f32 {
                1
            } else {
                2
            },
        })
    }
    /// Native 0xf8003f..0xf800b0: above/equal to the stored final x, use 1.
    pub fn scale(self, normal_y: f32) -> Result<f32, Error> {
        if !normal_y.is_finite() {
            return Err(Error::NonFiniteInput);
        }
        if self.points[self.count - 1][0] <= normal_y {
            return Ok(1.);
        }
        let first = self.points[0];
        let result = if first[0] > normal_y || self.count == 1 {
            first[1]
        } else {
            let last = self.points[1];
            if last[0] >= normal_y {
                (((normal_y - first[0]) / (last[0] - first[0])) * (last[1] - first[1])) + first[1]
            } else {
                last[1]
            }
        };
        if result.is_finite() {
            Ok(result)
        } else {
            Err(Error::UndefinedResult)
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct GripPair {
    pub longitudinal: GripProfile,
    pub lateral: GripProfile,
}
impl GripPair {
    pub fn scales(self, normal_y: f32) -> Result<[f32; 2], Error> {
        Ok([
            self.longitudinal.scale(normal_y)?,
            self.lateral.scale(normal_y)?,
        ])
    }
}

#[derive(Clone, Copy, Debug)]
struct Profiles {
    grip: GripPair,
    slope: crate::slope_resistance::Parameters,
}

#[derive(Clone, Debug)]
pub struct ChassisMaterials {
    pub grounds: GroundTable,
    pub wheel_radius: f32,
    lateral_blend: f32,
    contact: crate::chassis::ContactMaterial,
    profiles: [Profiles; 3],
}
impl ChassisMaterials {
    pub fn read(chassis: &Value, group_count: u32) -> Result<Self, Error> {
        let read = |suffix: &str| -> Result<Profiles, Error> {
            let [gain, up_y_limit, minimum_slope] =
                array(field(chassis, &format!("slopeResist{suffix}"))?)?;
            Ok(Profiles {
                slope: crate::slope_resistance::Parameters {
                    gain,
                    up_y_limit,
                    minimum_slope,
                },
                grip: GripPair {
                    longitudinal: GripProfile::from_values(array(field(
                        chassis,
                        &format!("slopeGripLng{suffix}"),
                    )?)?)?,
                    lateral: GripProfile::from_values(array(field(
                        chassis,
                        &format!("slopeGripSdw{suffix}"),
                    )?)?)?,
                },
            })
        };
        Ok(Self {
            grounds: GroundTable::read(field(chassis, "grounds")?, group_count)?,
            wheel_radius: number(field(chassis, "wheelRadius")?)?,
            lateral_blend: number(field(chassis, "sideFrictionConstantRatio")?)?,
            contact: crate::chassis::ContactMaterial {
                correction_factor: number(field(chassis, "wheelRestitution")?)?,
                correction_deadzone: number(field(chassis, "wheelPenetration")?)?,
                split_position: field(chassis, "wheelUsePseudoContacts")?
                    .as_bool()
                    .ok_or(Error::MissingMaterial)?,
                lateral_uses_track_axis: field(chassis, "flatSideFriction")?
                    .as_bool()
                    .ok_or(Error::MissingMaterial)?,
            },
            profiles: [
                read("Terrain")?,
                read("StaticObject")?,
                read("DynamicObject")?,
            ],
        })
    }

    /// Native effect-material ID, ground firmness and contact kind are distinct
    /// inputs. Raw BSP material indices are not silently converted here.
    pub fn material(
        &self,
        runtime: &RuntimeParameters,
        material_id: u32,
        category: u32,
        kind: ContactKind,
    ) -> Result<Material, Error> {
        let ground = self.grounds.select(runtime, material_id, category)?;
        let profile = self.profiles[kind as usize - 1];
        Ok(Material {
            contact: self.contact,
            grip: profile.grip,
            slope: profile.slope,
            slip: crate::slip::Parameters {
                lateral_base: ground.fields[5],
                longitudinal_base: ground.fields[6],
                lateral_blend: self.lateral_blend,
                lateral_boost: ground.fields[8],
                material_scales: [1.; 2],
                // Native initial values; the machine installs current owner and
                // contact flags and recomputes material scales before use.
                fixed: false,
                owner_boost_flags: [false; 2],
                side_slip_flags: [false; 2],
            },
        })
    }

    /// The four slope globals must be supplied from the effective runtime;
    /// wheel radius and rolling friction come from the selected configuration.
    pub fn resistance(
        &self,
        runtime: &RuntimeParameters,
        material_id: u32,
        category: u32,
        slope_globals: [f32; 4],
    ) -> Result<crate::wheel_resistance::Settings, Error> {
        if !slope_globals.into_iter().all(f32::is_finite) {
            return Err(Error::NonFiniteInput);
        }
        let [slope_threshold, slope_start, slope_end, slope_factor] = slope_globals;
        Ok(crate::wheel_resistance::Settings {
            rolling_friction: self.grounds.select(runtime, material_id, category)?.fields[7],
            mode_factor: self.wheel_radius,
            slope_threshold,
            slope_start,
            slope_end,
            slope_factor,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn configuration(groups: &[Value]) -> Value {
        let mut chassis = json!({
            "grounds": {}, "wheelRadius": 0.4, "sideFrictionConstantRatio": 0.3,
            "wheelRestitution": 0.8, "wheelPenetration": 0.02,
            "wheelUsePseudoContacts": true, "flatSideFriction": false
        });
        for (i, group) in groups.iter().enumerate() {
            let mut record = json!({});
            for name in ["firm", "medium", "soft"] {
                for (j, key) in GROUND_FIELDS.iter().enumerate() {
                    record[name][*key] = group[name][j].clone();
                }
            }
            chassis["grounds"][i.to_string()] = record;
        }
        for (i, suffix) in ["Terrain", "StaticObject", "DynamicObject"]
            .iter()
            .enumerate()
        {
            chassis[format!("slopeResist{suffix}")] = json!([i + 1, 0.8, 0.1]);
            chassis[format!("slopeGripLng{suffix}")] = json!([1., 1., 0., 0.2]);
            chassis[format!("slopeGripSdw{suffix}")] = json!([1., 0.8, 0., 0.4]);
        }
        chassis
    }

    #[test]
    fn native_ground_selection_and_current_normal_profiles() {
        let source = std::env::var("WOT_MATERIAL_SETTINGS_REFERENCE")
            .map(|path| std::fs::read_to_string(path).unwrap())
            .unwrap_or_else(|_| {
                include_str!("../tests/fixtures/material-settings-native.json").into()
            });
        let corpus: Value = serde_json::from_str(&source).unwrap();
        assert_eq!(corpus["format"], "wot-material-settings-v1");
        for (i, case) in corpus["cases"].as_array().unwrap().iter().enumerate() {
            let c = &case["input"];
            let chassis = configuration(c["groups"].as_array().unwrap());
            let table = GroundTable::read(
                &chassis["grounds"],
                c["groups"].as_array().unwrap().len() as u32,
            )
            .unwrap();
            let mapped = if c["material_id"].as_u64().unwrap() > 255 {
                -1
            } else {
                c["mapped"].as_i64().unwrap() as i32
            };
            let ground = table
                .select_mapped(mapped, c["category"].as_u64().unwrap() as u32)
                .unwrap();
            for (j, value) in ground.fields.iter().enumerate() {
                assert_eq!(
                    value.to_bits(),
                    case["result"]["ground"][j].as_u64().unwrap() as u32,
                    "ground {i}/{j}"
                );
            }
            for j in 0..2 {
                let profile = GripProfile::from_values(array(&c["profiles"][j]).unwrap()).unwrap();
                assert_eq!(
                    profile.count,
                    case["result"]["counts"][j].as_u64().unwrap() as usize,
                    "count {i}/{j}"
                );
                assert_eq!(
                    profile
                        .scale(number(&c["normal_y"]).unwrap())
                        .unwrap()
                        .to_bits(),
                    case["result"]["scales"][j].as_u64().unwrap() as u32,
                    "scale {i}/{j}"
                );
            }
        }
    }

    #[test]
    fn selected_configuration_joins_explicit_runtime_and_contact_kind() {
        let groups = [json!({"firm": [1,2,3,4,5,6,7,8,9,10],
                            "medium": [11,12,13,14,15,16,17,18,19,20],
                            "soft": [21,22,23,24,25,26,27,28,29,30]})];
        let chassis = configuration(&groups);
        let settings = ChassisMaterials::read(&chassis, 1).unwrap();
        let fixture: Value = serde_json::from_str(include_str!(
            "../tests/fixtures/physics-runtime-golden.json"
        ))
        .unwrap();
        let mut runtime = RuntimeParameters::read_initial(
            serde_json::to_vec(&fixture["initial"]).unwrap().as_slice(),
        )
        .unwrap();
        runtime
            .apply_overrides(&[crate::physics_runtime::Override::GroundMaterialGroups(
                vec![vec![42]],
            )])
            .unwrap();
        for (kind, gain) in [
            (ContactKind::Terrain, 1.),
            (ContactKind::StaticObject, 2.),
            (ContactKind::DynamicObject, 3.),
        ] {
            let material = settings.material(&runtime, 42, 2, kind).unwrap();
            assert_eq!(material.slip.lateral_base, 16.);
            assert_eq!(material.slip.longitudinal_base, 17.);
            assert_eq!(material.slip.lateral_boost, 19.);
            assert_eq!(material.slope.gain, gain);
            assert!(material.contact.split_position);
            assert_eq!(material.grip.scales(0.).unwrap(), [0.2, 0.4]);
            assert_eq!(material.grip.scales(1.).unwrap(), [1., 1.]);
        }
        let resistance = settings
            .resistance(&runtime, 42, 3, [0.1, 0.2, 0.3, 0.4])
            .unwrap();
        assert_eq!(resistance.rolling_friction, 28.);
        assert_eq!(resistance.mode_factor, 0.4);
        assert_eq!(resistance.slope_end, 0.3);
        // Missing native IDs follow the native group-zero fallback, not a
        // guessed BSP-to-effect-material conversion.
        assert_eq!(
            settings
                .material(&runtime, 256, 0, ContactKind::Terrain)
                .unwrap()
                .slip
                .lateral_base,
            6.
        );
    }

    #[test]
    fn incomplete_or_nonfinite_configuration_never_becomes_material_defaults() {
        let group = json!({"firm": vec![1.; 10], "medium": vec![2.; 10], "soft": vec![3.; 10]});
        let valid = configuration(&[group]);
        let mut missing = valid.clone();
        missing["grounds"]["0"]["firm"]
            .as_object_mut()
            .unwrap()
            .remove("sideFriction");
        assert!(ChassisMaterials::read(&missing, 1).is_err());
        assert!(ChassisMaterials::read(&valid, 2).is_err());
        let mut noncontiguous = valid.clone();
        let group = noncontiguous["grounds"]
            .as_object_mut()
            .unwrap()
            .remove("0")
            .unwrap();
        noncontiguous["grounds"]["1"] = group;
        assert!(ChassisMaterials::read(&noncontiguous, 1).is_err());
        for (key, value) in [
            ("wheelRadius", json!(1e100)),
            ("flatSideFriction", json!(1)),
            ("slopeGripLngTerrain", json!([1, 2, 3])),
            ("slopeResistTerrain", Value::Null),
        ] {
            let mut invalid = valid.clone();
            invalid[key] = value;
            assert!(ChassisMaterials::read(&invalid, 1).is_err(), "{key}");
        }
        assert!(GripProfile::from_values([f32::NAN, 0., 0., 0.]).is_err());
        assert!(
            GripProfile::from_values([1., 1., 0., 0.])
                .unwrap()
                .scale(f32::NAN)
                .is_err()
        );
    }
}
