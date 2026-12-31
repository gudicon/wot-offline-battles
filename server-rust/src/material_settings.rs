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

/// The two independent native point-query boundaries at Chassis provider +0x18
/// and +0x1c. Their absence is an ordinary unsuccessful query, not a default.
pub trait GroundQueries {
    fn material_at(&mut self, xz: [f32; 2]) -> Result<Option<u32>, Error>;
    fn firmness_at(&mut self, xz: [f32; 2]) -> Result<Option<i32>, Error>;
}

/// Explicit #1513 compiled-scene backend. SceneObstaclesCollider's slots +0x18
/// and +0x1c are unimplemented, return false and leave outputs untouched.
/// This is not a missing-resource fallback for another collision provider.
#[derive(Clone, Copy, Debug)]
pub struct SceneGroundQueries;

impl GroundQueries for SceneGroundQueries {
    fn material_at(&mut self, _: [f32; 2]) -> Result<Option<u32>, Error> {
        Ok(None)
    }

    fn firmness_at(&mut self, _: [f32; 2]) -> Result<Option<i32>, Error> {
        Ok(None)
    }
}

/// Chassis +0xc/+0x10/+0x14/+0x68. This is one cached ground for the whole
/// chassis, distinct from per-wheel terrain/static/dynamic contact profiles.
/// Initial state must be supplied by its resource/lifecycle owner.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct GroundOwner {
    pub category: u32,
    pub material_id: u32,
    pub factor: f32,
    pub record: GroundRecord,
}

impl GroundOwner {
    /// Original 0xf81380 constructor state, before effective configuration or
    /// successful ground selection. Call explicitly at creation; never reset
    /// to these constants after a query/resource failure or a mode change.
    pub fn native_initial() -> Self {
        Self {
            category: 1,
            material_id: 105,
            factor: 1.,
            record: GroundRecord {
                fields: [1., 0.5, 2.5, 2., 0., 1., 1., 0.07, 0., 1.],
            },
        }
    }

    /// Tail of 0xf81ff0 after wheel acquisition. Native mode +0x19c is fixed to
    /// five by 0xf823b1 and required to remain five by 0xf82a31. The count is
    /// wheel +0x3f0 == 1, not the count of all supported or active wheels.
    /// Both queries must succeed before replacing any cached ground state.
    /// Returns true for a refreshed record, false for an unsuccessful query.
    pub fn update(
        &mut self,
        terrain_contacts: u32,
        core_position: [f32; 3],
        settings: &ChassisMaterials,
        runtime: &RuntimeParameters,
        category_factors: [f32; 3],
        queries: &mut impl GroundQueries,
    ) -> Result<bool, Error> {
        let (material_id, category) = if terrain_contacts < 5 {
            // Original explicit branch, never a missing-resource fallback.
            (105, 1)
        } else {
            let xz = [core_position[0], core_position[2]];
            if !xz.into_iter().all(f32::is_finite) {
                return Err(Error::NonFiniteInput);
            }
            let Some(material_id) = queries.material_at(xz)? else {
                return Ok(false);
            };
            let Some(category) = queries.firmness_at(xz)? else {
                return Ok(false);
            };
            (material_id, category.clamp(1, 3) as u32)
        };
        let record = settings.grounds.select(runtime, material_id, category)?;
        let factor = category_factors[category as usize - 1];
        if !factor.is_finite() {
            return Err(Error::NonFiniteInput);
        }
        *self = Self {
            category,
            material_id,
            record,
            factor,
        };
        Ok(true)
    }

    /// Use the retained record after a failed point query, even if the selected
    /// mode/runtime map changed. Per-contact profiles still use the current mode.
    pub fn material(self, settings: &ChassisMaterials, kind: ContactKind) -> Material {
        settings.material_record(self.record, kind)
    }

    pub fn resistance(
        self,
        settings: &ChassisMaterials,
        slope_globals: [f32; 4],
    ) -> Result<crate::wheel_resistance::Settings, Error> {
        settings.resistance_record(self.record, slope_globals)
    }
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

#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Deserialize, serde::Serialize)]
pub enum ContactKind {
    Terrain = 1,
    StaticObject = 2,
    DynamicObject = 3,
}

/// Selected resources plus persistent shared ground and an explicit provider.
/// The machine stages this owner with bodies and publishes it only when the
/// entire frame succeeds. No resource defaults or provider inference occur.
#[derive(Clone, Debug)]
pub struct SelectedMaterials<Q> {
    pub settings: ChassisMaterials,
    pub runtime: RuntimeParameters,
    pub ground: GroundOwner,
    /// Chassis +0x34/+0x38/+0x3c, in firm/medium/soft order.
    pub category_factors: [f32; 3],
    /// Crew multiplier of rolling resistance. It also reaches a retained record.
    pub rolling_factor: f32,
    pub queries: Q,
}

#[derive(Clone, Debug, PartialEq)]
pub enum AssemblyError {
    MissingChassis,
    Materials(Error),
    Runtime(crate::physics_runtime::Error),
    InvalidInitialGround,
}

impl<Q> SelectedMaterials<Q> {
    /// Replace configured material inputs without resetting the lifecycle's
    /// retained ground or query provider. Validate using the creation boundary
    /// before publishing any fields, including runtime material-map changes.
    pub fn reconfigure_mode(
        &mut self,
        mode: &Value,
        runtime: RuntimeParameters,
        category_factors: [f32; 3],
    ) -> Result<(), AssemblyError> {
        let candidate = SelectedMaterials::from_configured_mode(
            mode,
            runtime,
            self.ground,
            category_factors,
            (),
        )?;
        self.settings = candidate.settings;
        self.runtime = candidate.runtime;
        self.category_factors = candidate.category_factors;
        Ok(())
    }

    /// Assemble one already projected mode. The caller supplies the actual
    /// lifecycle ground snapshot and category factors; neither is reconstructed
    /// from image defaults or from the selected mode's planner coefficients.
    /// No owner is returned until all resources and runtime inputs validate.
    pub fn from_configured_mode(
        mode: &Value,
        runtime: RuntimeParameters,
        ground: GroundOwner,
        category_factors: [f32; 3],
        queries: Q,
    ) -> Result<Self, AssemblyError> {
        let chassis = mode.get("chassis").ok_or(AssemblyError::MissingChassis)?;
        let settings = ChassisMaterials::read(chassis, runtime.group_count())
            .map_err(AssemblyError::Materials)?;
        runtime
            .wheel_resistance_globals()
            .map_err(AssemblyError::Runtime)?;
        if !(1..=3).contains(&ground.category)
            || !ground.factor.is_finite()
            || !ground.record.fields.into_iter().all(f32::is_finite)
            || !category_factors.into_iter().all(f32::is_finite)
        {
            return Err(AssemblyError::InvalidInitialGround);
        }
        Ok(Self {
            settings,
            runtime,
            ground,
            category_factors,
            rolling_factor: 1.,
            queries,
        })
    }
}

impl<Q: GroundQueries + Clone> crate::machine::Materials for SelectedMaterials<Q> {
    fn helper_material(&self) -> Result<crate::machine::HelperMaterial, crate::machine::Error> {
        Ok(crate::machine::HelperMaterial {
            record: self.settings.grounds.select(
                &self.runtime,
                self.ground.material_id,
                self.ground.category,
            )?,
            rail_blend: self.runtime.rail_blend_range(),
            category: self.ground.category,
        })
    }
    fn prepare_ground(
        &mut self,
        core_position: [f32; 3],
        contact_kinds: [Option<ContactKind>; crate::machine::WHEEL_COUNT],
    ) -> Result<GroundOwner, crate::machine::Error> {
        let terrain_contacts = contact_kinds
            .into_iter()
            .filter(|kind| *kind == Some(ContactKind::Terrain))
            .count() as u32;
        self.ground.update(
            terrain_contacts,
            core_position,
            &self.settings,
            &self.runtime,
            self.category_factors,
            &mut self.queries,
        )?;
        Ok(self.ground)
    }

    fn resolve(&self, _: usize, kind: ContactKind) -> Result<Material, crate::machine::Error> {
        Ok(self.ground.material(&self.settings, kind))
    }

    fn resistance(&self) -> Result<crate::wheel_resistance::Settings, crate::machine::Error> {
        let globals = self
            .runtime
            .wheel_resistance_globals()
            .map_err(|_| crate::machine::Error::MissingDynamics("wheel_resistance_runtime"))?;
        let mut resistance = self.ground.resistance(&self.settings, globals)?;
        resistance.rolling_friction *= self.rolling_factor;
        Ok(resistance)
    }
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

    /// Explicit ground projection, not the live chassis owner transition.
    /// Use GroundOwner for retained shared coefficients across failed queries.
    /// Native material ID, ground firmness and contact kind remain distinct.
    pub fn material(
        &self,
        runtime: &RuntimeParameters,
        material_id: u32,
        category: u32,
        kind: ContactKind,
    ) -> Result<Material, Error> {
        let ground = self.grounds.select(runtime, material_id, category)?;
        Ok(self.material_record(ground, kind))
    }

    fn material_record(&self, ground: GroundRecord, kind: ContactKind) -> Material {
        let profile = self.profiles[kind as usize - 1];
        Material {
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
        }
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
        self.resistance_record(
            self.grounds.select(runtime, material_id, category)?,
            slope_globals,
        )
    }

    fn resistance_record(
        &self,
        ground: GroundRecord,
        slope_globals: [f32; 4],
    ) -> Result<crate::wheel_resistance::Settings, Error> {
        if !slope_globals.into_iter().all(f32::is_finite) {
            return Err(Error::NonFiniteInput);
        }
        let [slope_threshold, slope_start, slope_end, slope_factor] = slope_globals;
        Ok(crate::wheel_resistance::Settings {
            rolling_friction: ground.fields[7],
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

    fn runtime() -> RuntimeParameters {
        let fixture: Value = serde_json::from_str(include_str!(
            "../tests/fixtures/physics-runtime-golden.json"
        ))
        .unwrap();
        RuntimeParameters::read_initial(serde_json::to_vec(&fixture["initial"]).unwrap().as_slice())
            .unwrap()
    }

    struct Queries {
        material: Option<u32>,
        firmness: Option<i32>,
        calls: Vec<Value>,
    }
    impl GroundQueries for Queries {
        fn material_at(&mut self, xz: [f32; 2]) -> Result<Option<u32>, Error> {
            self.calls
                .push(json!({"kind": "material", "xz": xz.map(f32::to_bits)}));
            Ok(self.material)
        }
        fn firmness_at(&mut self, xz: [f32; 2]) -> Result<Option<i32>, Error> {
            self.calls
                .push(json!({"kind": "firmness", "xz": xz.map(f32::to_bits)}));
            Ok(self.firmness)
        }
    }

    struct SceneProbe {
        calls: Vec<Value>,
    }
    impl GroundQueries for SceneProbe {
        fn material_at(&mut self, xz: [f32; 2]) -> Result<Option<u32>, Error> {
            self.calls
                .push(json!({"kind": "material", "xz": xz.map(f32::to_bits)}));
            SceneGroundQueries.material_at(xz)
        }
        fn firmness_at(&mut self, xz: [f32; 2]) -> Result<Option<i32>, Error> {
            self.calls
                .push(json!({"kind": "firmness", "xz": xz.map(f32::to_bits)}));
            SceneGroundQueries.firmness_at(xz)
        }
    }

    fn owner_words(owner: GroundOwner) -> Value {
        json!({"category": owner.category, "material_id": owner.material_id,
               "factor": owner.factor.to_bits(), "record": owner.record.fields.map(f32::to_bits)})
    }

    #[test]
    fn compiled_scene_queries_and_creation_state_match_original_instructions() {
        let source = std::env::var_os("WOT_SCENE_GROUND_REFERENCE")
            .map(|p| std::fs::read_to_string(p).unwrap())
            .unwrap_or_else(|| include_str!("../tests/fixtures/scene-ground-native.json").into());
        let corpus: Value = serde_json::from_str(&source).unwrap();
        assert_eq!(corpus["format"], "wot-scene-ground-v1");
        assert_eq!(
            owner_words(GroundOwner::native_initial()),
            corpus["constructor"]
        );
        for case in corpus["point_queries"].as_array().unwrap() {
            let xz = std::array::from_fn(|i| {
                f32::from_bits(case["coordinates"][i].as_u64().unwrap() as u32)
            });
            let success = if case["kind"] == "material" {
                SceneGroundQueries.material_at(xz).unwrap().is_some()
            } else {
                assert_eq!(case["kind"], "firmness");
                SceneGroundQueries.firmness_at(xz).unwrap().is_some()
            };
            assert_eq!(json!(success), case["result"]["success"]);
            // Native methods leave the caller's output untouched on failure;
            // the Rust Option boundary therefore cannot manufacture an ID.
            assert_eq!(case["result"]["output"], case["sentinel"]);
        }
        for (i, case) in corpus["cases"].as_array().unwrap().iter().enumerate() {
            let c = &case["input"];
            let settings = ChassisMaterials::read(
                &configuration(c["grounds"].as_array().unwrap()),
                c["grounds"].as_array().unwrap().len() as u32,
            )
            .unwrap();
            let mut runtime = runtime();
            runtime
                .apply_overrides(&[crate::physics_runtime::Override::GroundMaterialGroups(
                    serde_json::from_value(c["mapping_groups"].clone()).unwrap(),
                )])
                .unwrap();
            let mut owner = GroundOwner {
                category: c["initial"]["category"].as_u64().unwrap() as u32,
                material_id: c["initial"]["material_id"].as_u64().unwrap() as u32,
                factor: number(&c["initial"]["factor"]).unwrap(),
                record: GroundRecord {
                    fields: array(&c["initial"]["record"]).unwrap(),
                },
            };
            let saved = owner;
            let count = c["classes"]
                .as_array()
                .unwrap()
                .iter()
                .filter(|v| v.as_u64() == Some(1))
                .count() as u32;
            let mut scene = SceneProbe { calls: vec![] };
            assert_eq!(
                owner
                    .update(
                        count,
                        array(&c["position"]).unwrap(),
                        &settings,
                        &runtime,
                        array(&c["factors"]).unwrap(),
                        &mut scene
                    )
                    .unwrap(),
                count < 5
            );
            if count >= 5 {
                assert_eq!(owner, saved, "retained {i}");
            }
            let mut actual = owner_words(owner);
            actual["queries"] = json!(scene.calls);
            assert_eq!(actual, case["result"], "scene owner {i}");
        }
    }

    #[test]
    fn shared_ground_owner_matches_native_count_query_and_retention_order() {
        let source = std::env::var_os("WOT_GROUND_OWNER_REFERENCE")
            .map(|p| std::fs::read_to_string(p).unwrap())
            .unwrap_or_else(|| include_str!("../tests/fixtures/ground-owner-native.json").into());
        let corpus: Value = serde_json::from_str(&source).unwrap();
        assert_eq!(corpus["format"], "wot-ground-owner-v1");
        for (i, case) in corpus["cases"].as_array().unwrap().iter().enumerate() {
            let c = &case["input"];
            let settings = ChassisMaterials::read(
                &configuration(c["grounds"].as_array().unwrap()),
                c["grounds"].as_array().unwrap().len() as u32,
            )
            .unwrap();
            let mut runtime = runtime();
            runtime
                .apply_overrides(&[crate::physics_runtime::Override::GroundMaterialGroups(
                    serde_json::from_value(c["mapping_groups"].clone()).unwrap(),
                )])
                .unwrap();
            let mut owner = GroundOwner {
                category: c["initial"]["category"].as_u64().unwrap() as u32,
                material_id: c["initial"]["material_id"].as_u64().unwrap() as u32,
                factor: number(&c["initial"]["factor"]).unwrap(),
                record: GroundRecord {
                    fields: array(&c["initial"]["record"]).unwrap(),
                },
            };
            let count = c["classes"]
                .as_array()
                .unwrap()
                .iter()
                .filter(|v| v.as_u64() == Some(1))
                .count() as u32;
            let mut queries = Queries {
                material: c["material_ok"]
                    .as_bool()
                    .unwrap()
                    .then(|| c["material"].as_u64().unwrap() as u32),
                firmness: c["firmness_ok"]
                    .as_bool()
                    .unwrap()
                    .then(|| c["firmness"].as_i64().unwrap() as i32),
                calls: vec![],
            };
            let updated = owner
                .update(
                    count,
                    array(&c["position"]).unwrap(),
                    &settings,
                    &runtime,
                    array(&c["factors"]).unwrap(),
                    &mut queries,
                )
                .unwrap();
            assert_eq!(
                updated,
                count < 5 || (queries.material.is_some() && queries.firmness.is_some()),
                "updated {i}"
            );
            assert_eq!(
                json!({"category": owner.category, "material_id": owner.material_id,
                "factor": owner.factor.to_bits(), "record": owner.record.fields.map(f32::to_bits),
                "queries": queries.calls}),
                case["result"],
                "owner {i}"
            );
        }
    }

    #[test]
    fn failed_queries_keep_shared_coefficients_while_contact_profiles_use_current_mode() {
        let settings = ChassisMaterials::read(
            &configuration(&[json!({
                "firm": vec![1.; 10], "medium": vec![2.; 10], "soft": vec![3.; 10]
            })]),
            1,
        )
        .unwrap();
        let initial = GroundOwner {
            category: 2,
            material_id: 47,
            factor: 0.75,
            record: GroundRecord { fields: [8.; 10] },
        };
        let runtime = runtime();
        for material in [None, Some(42)] {
            let mut owner = initial;
            let mut queries = Queries {
                material,
                firmness: None,
                calls: vec![],
            };
            assert!(
                !owner
                    .update(
                        5,
                        [12., 1., 34.],
                        &settings,
                        &runtime,
                        [0.1, 0.2, 0.3],
                        &mut queries
                    )
                    .unwrap()
            );
            assert_eq!(owner, initial);
            assert_eq!(queries.calls.len(), if material.is_some() { 2 } else { 1 });
            let material = owner.material(&settings, ContactKind::StaticObject);
            assert_eq!(material.slip.lateral_base, 8.);
            assert_eq!(material.slope.gain, 2.);
            assert_eq!(
                owner
                    .resistance(&settings, [0.1, 0.2, 0.3, 0.4])
                    .unwrap()
                    .rolling_friction,
                8.
            );
        }
        let mut owner = initial;
        let mut queries = Queries {
            material: None,
            firmness: None,
            calls: vec![],
        };
        // Fewer than five terrain classes bypass both queries. Only the selected
        // category factor is consumed; unrelated inputs may be unavailable.
        assert!(
            owner
                .update(
                    4,
                    [f32::NAN; 3],
                    &settings,
                    &runtime,
                    [0.1, f32::NAN, f32::NAN],
                    &mut queries
                )
                .unwrap()
        );
        assert!(queries.calls.is_empty());
        assert_eq!(owner.material_id, 105);
        assert_eq!(owner.record.fields, [1.; 10]);
        let saved = owner;
        assert!(
            owner
                .update(4, [0.; 3], &settings, &runtime, [f32::NAN; 3], &mut queries)
                .is_err()
        );
        assert_eq!(owner, saved);
        let missing = ChassisMaterials::read(&configuration(&[]), 0).unwrap();
        assert!(
            owner
                .update(4, [0.; 3], &missing, &runtime, [1.; 3], &mut queries)
                .is_err()
        );
        assert_eq!(owner, saved);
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

    #[test]
    fn selected_mode_assembly_requires_complete_resources_runtime_and_explicit_ground() {
        use crate::physics_runtime::{Override, WheelResistanceParameter::*};
        let group = json!({"firm": vec![1.; 10], "medium": vec![2.; 10], "soft": vec![3.; 10]});
        let mode = json!({"chassis": configuration(&[group])});
        let ground = GroundOwner::native_initial();
        let factors = [0.25, 0.5, 0.75];
        let build = |mode: &Value, runtime, ground, factors| {
            SelectedMaterials::from_configured_mode(
                mode,
                runtime,
                ground,
                factors,
                SceneGroundQueries,
            )
        };
        assert!(matches!(
            build(&json!({}), runtime(), ground, factors),
            Err(AssemblyError::MissingChassis)
        ));
        assert!(matches!(
            build(&mode, runtime(), ground, factors),
            Err(AssemblyError::Runtime(_))
        ));
        let mut runtime = runtime();
        runtime
            .apply_overrides(&[
                Override::WheelResistance(HullTiltCosineSlack, 0.),
                Override::WheelResistance(ArgOne, 0.5),
                Override::WheelResistance(ArgMax, 1.),
                Override::WheelResistance(ValMax, 2.),
            ])
            .unwrap();
        let mut owner = build(&mode, runtime.clone(), ground, factors).unwrap();
        assert_eq!(owner.ground, ground);
        assert_eq!(owner.category_factors, factors);
        assert_eq!(
            owner.runtime.wheel_resistance_globals().unwrap(),
            [0., 0.5, 1., 2.]
        );
        for category in [0, 4] {
            assert!(matches!(
                build(
                    &mode,
                    runtime.clone(),
                    GroundOwner { category, ..ground },
                    factors
                ),
                Err(AssemblyError::InvalidInitialGround)
            ));
        }
        assert!(matches!(
            build(&mode, runtime.clone(), ground, [f32::NAN; 3]),
            Err(AssemblyError::InvalidInitialGround)
        ));
        let mut missing = mode.clone();
        missing["chassis"]["grounds"]["0"]["soft"]
            .as_object_mut()
            .unwrap()
            .remove("rotationFactor");
        assert!(matches!(
            build(&missing, runtime.clone(), ground, factors),
            Err(AssemblyError::Materials(_))
        ));
        // An invalid selected mode cannot publish a new map or factors.
        let previous_runtime = owner.runtime.clone();
        assert!(
            owner
                .reconfigure_mode(&missing, runtime.clone(), [3.; 3])
                .is_err()
        );
        assert_eq!(owner.runtime, previous_runtime);
        assert_eq!(owner.category_factors, factors);
        assert_eq!(owner.ground, ground);
        let mut changed = mode.clone();
        changed["chassis"]["wheelRadius"] = json!(0.75);
        changed["chassis"]["grounds"]["0"]["firm"]["rotationFactor"] = json!(11.);
        owner
            .reconfigure_mode(&changed, runtime.clone(), [3.; 3])
            .unwrap();
        assert_eq!(owner.settings.wheel_radius, 0.75);
        assert_eq!(owner.category_factors, [3.; 3]);
        assert_eq!(owner.ground, ground);
        // f96860 reads current mode data for helpers/planning even when the
        // point-query failure leaves Chassis +0x68's cached record untouched.
        assert_eq!(
            crate::machine::Materials::prepare_ground(
                &mut owner,
                [0.; 3],
                [Some(ContactKind::Terrain); 10]
            )
            .unwrap(),
            ground
        );
        assert_eq!(
            crate::machine::Materials::helper_material(&owner)
                .unwrap()
                .record
                .fields[9],
            11.
        );
        runtime
            .apply_overrides(&[Override::GroundMaterialGroups(vec![vec![0], vec![1]])])
            .unwrap();
        assert!(matches!(
            build(&mode, runtime, ground, factors),
            Err(AssemblyError::Materials(_))
        ));
    }
}
