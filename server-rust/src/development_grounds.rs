//! Explicit development ground model and the original full ground parser.
//!
//! The installed #1513 client ships only `medium/rollingFriction` for each of
//! a chassis's ground materials. The six other required fields, and the whole
//! soft and firm records, are server-only data. This module joins genuine
//! client values to a separately supplied, user-approved development model.
//! Nothing produced here is retail tuning.
use crate::solver::Error;
use serde::Deserialize;
use serde_json::{Map, Value, json};
use std::collections::BTreeMap;

pub const FORMAT: &str = "wot-development-ground-model-v1";
/// `component_constants.KMH_TO_MS`, a binary64 Python constant.
const KMH_TO_MS: f64 = 0.27778;

/// Development values for one firmness, in resource units: the two dirt
/// velocities are km/h, exactly as the original parser expects to read them.
#[derive(Clone, Copy, Debug, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Firmness {
    #[serde(rename = "dirtCumulationRate")]
    pub dirt_cumulation_rate: f32,
    #[serde(rename = "dirtReleaseRate")]
    pub dirt_release_rate: f32,
    #[serde(rename = "dirtSideVelocity")]
    pub dirt_side_velocity: f32,
    #[serde(rename = "maxDirt")]
    pub max_dirt: f32,
    #[serde(rename = "sideFriction")]
    pub side_friction: f32,
    #[serde(rename = "fwdFriction")]
    pub fwd_friction: f32,
}

#[derive(Clone, Debug, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct DevelopmentGrounds {
    format: String,
    /// Free-form record of who approved these values and when.
    pub approval: String,
    pub soft: Firmness,
    pub medium: Firmness,
    pub firm: Firmness,
}

impl DevelopmentGrounds {
    pub fn read(bytes: &[u8]) -> Result<Self, Error> {
        let model: Self = serde_json::from_slice(bytes).map_err(|_| Error::MissingMaterial)?;
        if model.format != FORMAT || model.approval.trim().is_empty() {
            return Err(Error::MissingMaterial);
        }
        for firmness in [model.soft, model.medium, model.firm] {
            let values = [
                firmness.dirt_cumulation_rate,
                firmness.dirt_release_rate,
                firmness.dirt_side_velocity,
                firmness.max_dirt,
                firmness.side_friction,
                firmness.fwd_friction,
            ];
            if !values.into_iter().all(f32::is_finite) {
                return Err(Error::NonFiniteInput);
            }
        }
        Ok(model)
    }

    /// Build one chassis `grounds` resource section in the shape the full
    /// parser reads: a shared `soft` leaf and `medium`/`firm` leaves for each
    /// material. `medium_rolling` is the client value for every material.
    /// `terrain_resistance` is the same chassis's classic firm/medium/soft
    /// triple; firm and soft rolling friction keep its ratio to medium, the
    /// relation the installed catalogue shows between the two medium values.
    /// The single soft record requires all materials to agree, as every
    /// installed chassis does.
    pub fn section(
        &self,
        medium_rolling: &BTreeMap<String, f64>,
        terrain_resistance: [f64; 3],
    ) -> Result<Value, Error> {
        let [firm, medium, soft] = terrain_resistance;
        let mut values = medium_rolling.values().copied();
        let rolling = values.next().ok_or(Error::MissingMaterial)?;
        if medium_rolling.contains_key("soft") || values.any(|other| other != rolling) {
            return Err(Error::MissingMaterial);
        }
        if ![firm, medium, soft, rolling]
            .into_iter()
            .all(f64::is_finite)
            || medium == 0.
        {
            return Err(Error::NonFiniteInput);
        }
        let leaf = |model: Firmness, scale: f64| -> Result<Value, Error> {
            let scaled = (rolling * scale) as f32;
            if !scaled.is_finite() {
                return Err(Error::UndefinedResult);
            }
            Ok(json!({
                "dirtCumulationRate": model.dirt_cumulation_rate,
                "dirtReleaseRate": model.dirt_release_rate,
                "dirtSideVelocity": model.dirt_side_velocity,
                "maxDirt": model.max_dirt,
                "sideFriction": model.side_friction,
                "fwdFriction": model.fwd_friction,
                "rollingFriction": scaled,
            }))
        };
        let mut section = Map::new();
        section.insert("soft".into(), leaf(self.soft, soft / medium)?);
        for name in medium_rolling.keys() {
            section.insert(
                name.clone(),
                json!({"medium": leaf(self.medium, 1.)?, "firm": leaf(self.firm, firm / medium)?}),
            );
        }
        Ok(Value::Object(section))
    }
}

/// Parsed `grounds` for one installed chassis selection: the catalogue's
/// client medium rolling friction and classic terrain resistance, joined to
/// the development model and read by the original parser. Catalogue errors
/// keep their own codes; a rejected join is reported separately.
pub fn selected_grounds(
    catalogue: &crate::vehicle::Catalogue,
    selection: &crate::vehicle::Selection,
    model: &DevelopmentGrounds,
) -> Result<Value, &'static str> {
    let client = catalogue.resolve_client_physics(selection)?;
    let drive = catalogue.resolve(selection)?;
    model
        .section(&client.ground_rolling_friction, drive.terrain_resistance)
        .and_then(|section| parse_grounds(&section))
        .map_err(|_| "development_grounds_rejected")
}

/// `_xphysicsParseGround` (items/vehicles.py lines 4345-4362). A section with
/// a `medium` child is a list of nested grounds. A leaf requires seven floats,
/// multiplies `dirtSideVelocity` and `dirtCumulationRate` by `KMH_TO_MS` in
/// binary64, and defaults `hbComSideFriction`, `hbSideFrictionAddition` (0.0)
/// and `rotationFactor` (1.0). Resource floats are float32 values.
pub fn parse_ground(section: &Value) -> Result<Value, Error> {
    let source = section.as_object().ok_or(Error::MissingMaterial)?;
    if source.contains_key("medium") {
        let mut nested = Map::new();
        for (name, child) in source {
            nested.insert(name.clone(), parse_ground(child)?);
        }
        return Ok(Value::Object(nested));
    }
    let float = |key: &str, default: Option<f64>| -> Result<f64, Error> {
        let Some(value) = source.get(key) else {
            return default.ok_or(Error::MissingMaterial);
        };
        let value = value.as_f64().ok_or(Error::MissingMaterial)? as f32;
        if value.is_finite() {
            Ok(f64::from(value))
        } else {
            Err(Error::NonFiniteInput)
        }
    };
    Ok(json!({
        "dirtCumulationRate": float("dirtCumulationRate", None)? * KMH_TO_MS,
        "dirtReleaseRate": float("dirtReleaseRate", None)?,
        "dirtSideVelocity": float("dirtSideVelocity", None)? * KMH_TO_MS,
        "maxDirt": float("maxDirt", None)?,
        "sideFriction": float("sideFriction", None)?,
        "fwdFriction": float("fwdFriction", None)?,
        "rollingFriction": float("rollingFriction", None)?,
        "hbComSideFriction": float("hbComSideFriction", Some(0.))?,
        "hbSideFrictionAddition": float("hbSideFrictionAddition", Some(0.))?,
        "rotationFactor": float("rotationFactor", Some(1.))?,
    }))
}

/// `_xphysicsParseChassis` line 4372: `_parseSectionList` applies the ground
/// parser to every child of the chassis `grounds` section.
pub fn parse_grounds(section: &Value) -> Result<Value, Error> {
    let mut grounds = Map::new();
    for (name, child) in section.as_object().ok_or(Error::MissingMaterial)? {
        grounds.insert(name.clone(), parse_ground(child)?);
    }
    Ok(Value::Object(grounds))
}

/// Explicit, lossless reduction of an indexed development table to one group.
/// Every required field in every firmness must have identical native float32
/// bits across all source groups. No runtime map is changed or inferred. This
/// is an opt-in development assembly step, not native configure behavior.
pub fn uniform_single_group(configuration: &Value) -> Result<Value, Error> {
    use crate::material_settings::GroundTable;
    let source = configuration.as_object().ok_or(Error::MissingMaterial)?;
    let count = u32::try_from(source.len()).map_err(|_| Error::MissingMaterial)?;
    let table = GroundTable::read(configuration, count)?;
    if count == 0 {
        return Err(Error::MissingMaterial);
    }
    for category in 1..=3 {
        let first = table.select_mapped(0, category)?.fields.map(f32::to_bits);
        for group in 1..count {
            if table
                .select_mapped(group as i32, category)?
                .fields
                .map(f32::to_bits)
                != first
            {
                return Err(Error::MissingMaterial);
            }
        }
    }
    Ok(json!({"0": configuration["0"]}))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::material_settings::GroundRecord;

    fn model() -> DevelopmentGrounds {
        DevelopmentGrounds::read(include_bytes!("../development-ground-model.json")).unwrap()
    }
    fn rolling() -> BTreeMap<String, f64> {
        ["ground", "metal", "sand", "snow", "stone", "wood"]
            .into_iter()
            .map(|name| (name.to_string(), f64::from(0.0805_f32)))
            .collect()
    }

    #[test]
    fn client_rolling_friction_joins_the_model_into_complete_records() {
        let model = model();
        let section = model
            .section(&rolling(), [f64::from(0.9_f32), 1., 2.])
            .unwrap();
        let grounds = parse_grounds(&section).unwrap();
        assert_eq!(grounds.as_object().unwrap().len(), 7);
        let soft = GroundRecord::read(&grounds["soft"]).unwrap();
        assert_eq!(soft.fields[7], (f64::from(0.0805_f32) * 2.) as f32);
        assert_eq!(
            soft.fields[5..7],
            [model.soft.side_friction, model.soft.fwd_friction]
        );
        for name in rolling().keys() {
            let medium = GroundRecord::read(&grounds[name]["medium"]).unwrap();
            let firm = GroundRecord::read(&grounds[name]["firm"]).unwrap();
            // The medium value is the client's own; only firm and soft are derived.
            assert_eq!(medium.fields[7], 0.0805);
            assert_eq!(
                firm.fields[7],
                (f64::from(0.0805_f32) * (f64::from(0.9_f32) / 1.)) as f32
            );
            assert_eq!(medium.fields[5], model.medium.side_friction);
            assert_eq!(firm.fields[6], model.firm.fwd_friction);
            // Original parser defaults, not model values.
            assert_eq!(
                [medium.fields[4], medium.fields[8], medium.fields[9]],
                [0., 0., 1.]
            );
        }
    }

    #[test]
    fn parsed_grounds_pass_original_assembly_into_a_complete_native_table() {
        let section = model().section(&rolling(), [0.9, 1., 2.]).unwrap();
        let material_map: Value = crate::material_kinds::EFFECT_MATERIALS
            .iter()
            .enumerate()
            .map(|(index, name)| ((*name).to_string(), Value::from(index)))
            .collect::<Map<String, Value>>()
            .into();
        let updated = crate::vehicle_modes::update_config(
            &json!({"engines": {}, "chassis": {"selected": {
                "grounds": parse_grounds(&section).unwrap()}}}),
            &json!({}),
            "engine",
            "selected",
            &json!({}),
            &material_map,
        )
        .unwrap();
        let grounds = &updated.configuration["chassis"]["grounds"];
        let table = crate::material_settings::GroundTable::read(grounds, 6).unwrap();
        for group in 0..6 {
            for (category, scale) in [(3, 2.), (2, 1.), (1, 0.9)] {
                let record = table.select_mapped(group, category).unwrap();
                assert_eq!(record.fields[7], (f64::from(0.0805_f32) * scale) as f32);
            }
        }
        // Without the model the client section cannot enter assembly at all.
        assert!(crate::material_settings::GroundTable::read(grounds, 7).is_err());
    }

    #[test]
    fn parser_scales_dirt_velocities_and_requires_the_seven_fields() {
        let leaf = json!({"dirtCumulationRate": 36., "dirtReleaseRate": 2., "dirtSideVelocity": 18.,
            "maxDirt": 3., "sideFriction": 0.7, "fwdFriction": 0.8, "rollingFriction": 0.1,
            "rotationFactor": 0.5});
        let parsed = parse_ground(&leaf).unwrap();
        assert_eq!(parsed["dirtCumulationRate"], json!(36. * 0.27778));
        assert_eq!(parsed["dirtSideVelocity"], json!(18. * 0.27778));
        assert_eq!(parsed["dirtReleaseRate"], json!(2.));
        assert_eq!(parsed["rotationFactor"], json!(0.5));
        assert_eq!(parsed["sideFriction"], json!(f64::from(0.7_f32)));
        for key in [
            "dirtCumulationRate",
            "dirtReleaseRate",
            "dirtSideVelocity",
            "maxDirt",
            "sideFriction",
            "fwdFriction",
            "rollingFriction",
        ] {
            let mut missing = leaf.clone();
            missing.as_object_mut().unwrap().remove(key);
            assert_eq!(parse_ground(&missing), Err(Error::MissingMaterial), "{key}");
        }
        // The installed client section fails exactly as the original parser does.
        let client = json!({"medium": {"rollingFriction": 0.0805}});
        assert_eq!(parse_ground(&client), Err(Error::MissingMaterial));
    }

    #[test]
    fn ambiguous_or_degenerate_inputs_are_rejected() {
        let model = model();
        let mut uneven = rolling();
        uneven.insert("sand".into(), 0.2);
        assert_eq!(
            model.section(&uneven, [0.9, 1., 2.]),
            Err(Error::MissingMaterial)
        );
        assert_eq!(
            model.section(&BTreeMap::new(), [0.9, 1., 2.]),
            Err(Error::MissingMaterial)
        );
        assert_eq!(
            model.section(&rolling(), [0.9, 0., 2.]),
            Err(Error::NonFiniteInput)
        );
        let unapproved = br#"{"format":"wot-development-ground-model-v1","approval":" ",
            "soft":{"dirtCumulationRate":0,"dirtReleaseRate":0,"dirtSideVelocity":0,"maxDirt":0,"sideFriction":1,"fwdFriction":1},
            "medium":{"dirtCumulationRate":0,"dirtReleaseRate":0,"dirtSideVelocity":0,"maxDirt":0,"sideFriction":1,"fwdFriction":1},
            "firm":{"dirtCumulationRate":0,"dirtReleaseRate":0,"dirtSideVelocity":0,"maxDirt":0,"sideFriction":1,"fwdFriction":1}}"#;
        assert_eq!(
            DevelopmentGrounds::read(unapproved),
            Err(Error::MissingMaterial)
        );
    }

    #[test]
    fn uniform_reduction_preserves_every_field_and_rejects_any_distinct_group() {
        let record =
            parse_ground(&model().section(&rolling(), [0.9, 1., 2.]).unwrap()["soft"]).unwrap();
        let mut groups = json!({
            "0": {"firm": record, "medium": record, "soft": record},
            "1": {"firm": record, "medium": record, "soft": record},
            "2": {"firm": record, "medium": record, "soft": record}
        });
        let saved = groups.clone();
        let reduced = uniform_single_group(&groups).unwrap();
        let before = crate::material_settings::GroundTable::read(&groups, 3).unwrap();
        let after = crate::material_settings::GroundTable::read(&reduced, 1).unwrap();
        for group in -1..5 {
            for category in 0..5 {
                assert_eq!(
                    before
                        .select_mapped(group, category)
                        .unwrap()
                        .fields
                        .map(f32::to_bits),
                    after
                        .select_mapped(group, category)
                        .unwrap()
                        .fields
                        .map(f32::to_bits)
                );
            }
        }
        assert_eq!(groups, saved);
        for category in ["firm", "medium", "soft"] {
            for key in crate::material_settings::GROUND_FIELDS {
                groups = saved.clone();
                let current = groups["2"][category][key].as_f64().unwrap() as f32;
                groups["2"][category][key] = json!(f32::from_bits(current.to_bits() + 1));
                assert!(uniform_single_group(&groups).is_err(), "{category}/{key}");
            }
        }
        groups = saved.clone();
        groups["1"]["firm"]["hbComSideFriction"] = json!(-0.0);
        assert!(uniform_single_group(&groups).is_err());
        assert!(uniform_single_group(&json!({})).is_err());
        groups = saved;
        groups.as_object_mut().unwrap().remove("1");
        assert!(uniform_single_group(&groups).is_err());
    }
}
