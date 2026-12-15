//! Material identity metadata from the reviewed #1513 material_kinds._init.
//! These maps do not establish native collision flags or effective ground-map
//! overrides. In particular the synthetic water identity is signed (-100).
use serde::Deserialize;
use std::{
    collections::BTreeMap,
    io::{self, Read},
};

pub const EFFECT_MATERIALS: [&str; 7] =
    ["ground", "stone", "wood", "metal", "snow", "sand", "water"];
pub const WATER_MATERIAL_KIND: i32 = -100;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Error {
    InvalidIdentity,
    InvalidGroundStrength,
    InvalidEffectMaterial,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct Record {
    id: i32,
    name: String,
    ground_strength: String,
    effect_material: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Source {
    package: String,
    member: String,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Resource {
    format: String,
    client_build: String,
    source: Source,
    records: Vec<Record>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MaterialKinds {
    ids: BTreeMap<String, i32>,
    strengths: BTreeMap<i32, String>,
    effect_indexes: BTreeMap<i32, u32>,
    effect_ids: BTreeMap<String, Vec<i32>>,
}

impl MaterialKinds {
    /// Read the explicit stock XML projection; no missing-resource default or
    /// native override is installed as a side effect. Invalid rows publish no
    /// partial table, unlike the original module's incremental initialization.
    pub fn read(mut input: impl Read) -> io::Result<Self> {
        let mut bytes = Vec::new();
        input.by_ref().take(1_048_577).read_to_end(&mut bytes)?;
        if bytes.len() > 1_048_576 {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "material kinds exceed resource limit",
            ));
        }
        let resource: Resource = serde_json::from_slice(&bytes).map_err(io::Error::other)?;
        if resource.format != "wot-material-kinds-v1"
            || resource.client_build != crate::CLIENT_BUILD
            || resource.source.package != "misc.pkg"
            || resource.source.member != "system/data/material_kinds.xml"
        {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "unsupported material-kind resource identity",
            ));
        }
        Self::from_records(&resource.records).map_err(|error| {
            io::Error::new(
                io::ErrorKind::InvalidData,
                format!("invalid material kinds: {error:?}"),
            )
        })
    }

    fn from_records(records: &[Record]) -> Result<Self, Error> {
        let mut result = Self {
            ids: BTreeMap::new(),
            strengths: BTreeMap::new(),
            effect_indexes: BTreeMap::new(),
            // Original explicit initializer, not an inferred missing-ID rule.
            effect_ids: BTreeMap::from([("default".into(), vec![0])]),
        };
        let mut seen = std::collections::BTreeSet::new();
        for record in records {
            if record.id < 0
                || record.name.is_empty()
                || !seen.insert(record.id)
                || result.ids.insert(record.name.clone(), record.id).is_some()
            {
                return Err(Error::InvalidIdentity);
            }
            if !record.ground_strength.is_empty() {
                if !["firm", "medium", "soft"].contains(&record.ground_strength.as_str()) {
                    return Err(Error::InvalidGroundStrength);
                }
                result
                    .strengths
                    .insert(record.id, record.ground_strength.clone());
            }
            if !record.effect_material.is_empty() {
                let index = EFFECT_MATERIALS
                    .iter()
                    .position(|name| *name == record.effect_material)
                    .ok_or(Error::InvalidEffectMaterial)? as u32;
                result.effect_indexes.insert(record.id, index);
                result
                    .effect_ids
                    .entry(record.effect_material.clone())
                    .or_default()
                    .push(record.id);
            }
        }
        // Original post-loop assignments overwrite a resource name "water"
        // and replace that effect group's list, retaining other ID mappings.
        result.ids.insert("water".into(), WATER_MATERIAL_KIND);
        result.effect_indexes.insert(WATER_MATERIAL_KIND, 6);
        result
            .effect_ids
            .insert("water".into(), vec![WATER_MATERIAL_KIND]);
        Ok(result)
    }

    pub fn ids_by_names(&self) -> &BTreeMap<String, i32> {
        &self.ids
    }
    pub fn ground_strengths_by_ids(&self) -> &BTreeMap<i32, String> {
        &self.strengths
    }
    pub fn effect_indexes_by_ids(&self) -> &BTreeMap<i32, u32> {
        &self.effect_indexes
    }
    /// Lists preserve XML order. Water (-100) is not a native 0..255 map ID;
    /// callers must not cast these signed lists into GroundMaterialGroups.
    pub fn effect_ids_by_names(&self) -> &BTreeMap<String, Vec<i32>> {
        &self.effect_ids
    }
    /// The exact named indices consumed by vehicle_modes::update_config.
    /// This enumeration is distinct from the mutable native material-ID map.
    pub fn mode_material_map(&self) -> serde_json::Value {
        EFFECT_MATERIALS
            .iter()
            .enumerate()
            .map(|(i, name)| ((*name).into(), serde_json::Value::from(i as u32)))
            .collect::<serde_json::Map<String, serde_json::Value>>()
            .into()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::{Value, json};

    fn resource(records: Value) -> Value {
        json!({"format": "wot-material-kinds-v1", "client_build": crate::CLIENT_BUILD,
               "source": {"package": "misc.pkg", "member": "system/data/material_kinds.xml"},
               "records": records})
    }
    fn read(records: Value) -> MaterialKinds {
        MaterialKinds::read(serde_json::to_vec(&resource(records)).unwrap().as_slice()).unwrap()
    }
    #[test]
    fn original_initializer_guards_groups_and_water_overwrites() {
        let source = std::env::var_os("WOT_MATERIAL_KINDS_REFERENCE")
            .map(|p| std::fs::read_to_string(p).unwrap())
            .unwrap_or_else(|| {
                include_str!("../tests/fixtures/material-kinds-reference.json").into()
            });
        let corpus: Value = serde_json::from_str(&source).unwrap();
        assert_eq!(corpus["format"], "wot-material-kinds-reference-v1");
        for (i, case) in corpus["cases"].as_array().unwrap().iter().enumerate() {
            let rows: Vec<Record> = serde_json::from_value(case["records"].clone()).unwrap();
            let result = MaterialKinds::from_records(&rows);
            if case["result"].is_null() {
                assert!(result.is_err(), "case {i}");
                continue;
            }
            let result = result.unwrap();
            assert_eq!(
                json!({"ids": result.ids, "strengths": result.strengths,
                "effect_indexes": result.effect_indexes, "effect_ids": result.effect_ids}),
                case["result"],
                "case {i}"
            );
        }
    }

    #[test]
    fn explicit_resource_names_feed_selected_chassis_ground_indexing() {
        let kinds = read(json!([
            {"id": 11, "name": "stone_firm", "ground_strength": "firm", "effect_material": "stone"},
            {"id": 12, "name": "ground_soft", "ground_strength": "soft", "effect_material": "ground"}
        ]));
        let updated = crate::vehicle_modes::update_config(
            &json!({"engines": {}, "chassis": {"selected": {"grounds": {
                "soft": {"sideFriction": 0.2},
                "ground": {"firm": {"sideFriction": 0.8}},
                "stone": {"firm": {"sideFriction": 0.9}}
            }}}}),
            &json!({}),
            "engine",
            "selected",
            &json!({}),
            &kinds.mode_material_map(),
        )
        .unwrap();
        let grounds = &updated.configuration["chassis"]["grounds"];
        assert_eq!(grounds["0"]["firm"]["sideFriction"], 0.8);
        assert_eq!(grounds["1"]["firm"]["sideFriction"], 0.9);
        assert_eq!(grounds["1"]["soft"]["sideFriction"], 0.2);
        assert_eq!(kinds.ids_by_names()["stone_firm"], 11);
        assert_eq!(kinds.ground_strengths_by_ids()[&12], "soft");
        assert_eq!(kinds.effect_indexes_by_ids()[&11], 1);
        assert_eq!(kinds.effect_ids_by_names()["default"], [0]);
        assert_eq!(kinds.effect_ids_by_names()["water"], [-100]);
        assert!(
            !kinds
                .ground_strengths_by_ids()
                .contains_key(&WATER_MATERIAL_KIND)
        );
        assert!(!kinds.effect_indexes_by_ids().contains_key(&0));
    }

    #[test]
    fn resource_identity_shape_and_size_are_required() {
        let valid = resource(json!([]));
        for key in ["format", "client_build", "source", "records"] {
            let mut broken = valid.clone();
            broken[key] = json!("wrong");
            assert!(MaterialKinds::read(serde_json::to_vec(&broken).unwrap().as_slice()).is_err());
        }
        for record in [
            json!({"id": true, "name": "x", "ground_strength": "", "effect_material": ""}),
            json!({"id": 2147483648u64, "name": "x", "ground_strength": "", "effect_material": ""}),
            json!({}),
        ] {
            assert!(
                MaterialKinds::read(
                    serde_json::to_vec(&resource(json!([record])))
                        .unwrap()
                        .as_slice()
                )
                .is_err()
            );
        }
        assert!(MaterialKinds::read(&b""[..]).is_err());
        assert!(MaterialKinds::read(vec![b' '; 1_048_577].as_slice()).is_err());
    }
}
