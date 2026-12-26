//! Exact exported PE-loader initial physics globals plus explicit overrides.
//! Initial image state is not evidence of effective later game configuration.
//! No Python/game process or image loading is required by the Rust runtime.
use crate::solver::{
    Error as SolverError,
    rail::{RailMaterial, select_material},
};
use serde::Deserialize;
use std::io::{self, Read};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Error {
    InvalidMaterialId,
    TooManyGroups,
    NonFiniteInput,
    MissingWheelResistanceParameter,
}

/// Four independent wg_setupPhysicsParam keys, in the wheel consumer's address
/// order 0x2131b00/04/08/0c. Their effective values are not in the v1 initial
/// resource and must not be inferred from zero-filled image storage.
#[derive(Clone, Copy, Debug)]
pub enum WheelResistanceParameter {
    HullTiltCosineSlack,
    ArgOne,
    ArgMax,
    ValMax,
}

impl WheelResistanceParameter {
    pub fn native_key(self) -> &'static str {
        match self {
            Self::HullTiltCosineSlack => "SLOPE_ROLL_RES_HULL_TILT_COSINE_SLACK",
            Self::ArgOne => "SLOPE_ROLL_RES_ARG_ONE",
            Self::ArgMax => "SLOPE_ROLL_RES_ARG_MAX",
            Self::ValMax => "SLOPE_ROLL_RES_VAL_MAX",
        }
    }

    fn index(self) -> usize {
        match self {
            Self::HullTiltCosineSlack => 0,
            Self::ArgOne => 1,
            Self::ArgMax => 2,
            Self::ValMax => 3,
        }
    }
}

/// Values supplied explicitly at the two reviewed wg_setupPhysicsParam keys,
/// or a complete wg_setupGroundMaterialsMap group list. Group order matters.
#[derive(Clone, Debug)]
pub enum Override {
    RailSlopeFactorArgOne(f64),
    RailSlopeFactorArgZero(f64),
    GroundMaterialGroups(Vec<Vec<u32>>),
    WheelResistance(WheelResistanceParameter, f64),
}

#[derive(Clone, Debug, PartialEq)]
pub struct RuntimeParameters {
    arg_one: f32,
    arg_zero: f32,
    material_map: [i32; 256],
    group_count: u32,
    wheel_resistance: [Option<f32>; 4],
}

/// Remaining selected-machine globals returned by one complete observed capture.
#[derive(Clone, Copy, Debug)]
pub struct DynamicsGlobals {
    pub chassis: crate::selected_chassis::Runtime,
    pub joint_limit_deadzone: f32,
    pub force_wheel_lock: bool,
    pub squared_alignment_threshold: f32,
}

const DYNAMICS_FIELDS: [(&str, u32); 15] = [
    ("SLOPE_ROLL_RES_HULL_TILT_COSINE_SLACK", 0x2131b00),
    ("SLOPE_ROLL_RES_ARG_ONE", 0x2131b04),
    ("SLOPE_ROLL_RES_ARG_MAX", 0x2131b08),
    ("SLOPE_ROLL_RES_VAL_MAX", 0x2131b0c),
    ("ROLLER_FRICTION_GAIN_MIN", 0x1a5b9f0),
    ("ROLLER_FRICTION_GAIN_MAX", 0x1a5b9f4),
    ("ROLLER_FRICTION_ANGLE_MIN", 0x1a5b9f8),
    ("ROLLER_FRICTION_ANGLE_MAX", 0x1a5b9fc),
    ("TRACKED_FRICTION_MODIFIER_BROKEN", 0x1a5ba00),
    ("TRACKED_FRICTION_MODIFIER_INTACT", 0x1a5ba04),
    ("NORMAL_FORCE_EXCESS_MAX", 0x1a5ba30),
    ("CONTACT_PENETRATION", 0x1a5b9d4),
    ("RAIL_SLOPE_FACTOR_ARG_ONE", 0x1a5ba38),
    ("RAIL_SLOPE_FACTOR_ARG_ZERO", 0x2131b10),
    ("ROLLER_CORRECTION_EPSILON", 0x1a5ba40),
];

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ImageWord {
    address: u32,
    word: u32,
    section: String,
    storage: String,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RailWords {
    arg_one: ImageWord,
    arg_zero: ImageWord,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct MapWords {
    address: u32,
    entries: Vec<i32>,
    group_count: ImageWord,
    section: String,
    storage: String,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct InitialResource {
    format: String,
    client_build: String,
    state_scope: String,
    image_base: u32,
    architecture: String,
    rail: RailWords,
    ground_materials: MapWords,
}

fn invalid(message: &'static str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, message)
}

fn word_origin(word: &ImageWord, address: u32, storage: &str) -> bool {
    word.address == address && word.section == ".data" && word.storage == storage
}

impl RuntimeParameters {
    /// Apply complete observed rail, resistance and ground-map state atomically,
    /// returning the remaining raw chassis/wheel globals. No initial-image or
    /// package value fills a missing capture field. Stage labels are observations.
    pub fn apply_live_dynamics(&mut self, source: impl Read) -> io::Result<DynamicsGlobals> {
        let (runtime, globals) = Self::read_live_dynamics(source)?;
        *self = runtime;
        Ok(globals)
    }

    /// Construct all runtime owners directly from a complete observed snapshot.
    /// No PE-loader initial resource or prior runtime is required.
    pub fn read_live_dynamics(source: impl Read) -> io::Result<(Self, DynamicsGlobals)> {
        let r: serde_json::Value =
            serde_json::from_reader(source.take(32769)).map_err(io::Error::other)?;
        if r["format"] != "wot-live-dynamics-globals-v1"
            || r["client_build"] != crate::CLIENT_BUILD
            || r["state_scope"] != "observed_process_globals"
            || r["consistency"] != "repeat_bytes_match"
            || r["stage_source"] != "caller_observation"
            || r["stage_label"].as_str().is_none_or(str::is_empty)
            || r["captured_at"].as_str().is_none_or(str::is_empty)
        {
            return Err(invalid("unsupported observed Dynamics globals"));
        }
        let hex = |v: &serde_json::Value| {
            v.as_str()
                .and_then(|s| s.strip_prefix("0x"))
                .and_then(|s| u32::from_str_radix(s, 16).ok())
        };
        let base = hex(&r["image_base"])
            .filter(|v| *v != 0)
            .ok_or_else(|| invalid("missing live image base"))?;
        let address = |v: &serde_json::Value, preferred: u32| {
            hex(v).map(i64::from) == Some(i64::from(base) + i64::from(preferred) - 0x400000)
        };
        let entries = r["values"]
            .as_array()
            .filter(|a| a.len() == 16)
            .ok_or_else(|| invalid("Dynamics capture requires sixteen globals"))?;
        let entry = |key: &str| -> io::Result<&serde_json::Value> {
            let mut found = entries.iter().filter(|e| e["key"] == key);
            let e = found
                .next()
                .ok_or_else(|| invalid("missing Dynamics global"))?;
            if found.next().is_some() {
                return Err(invalid("duplicate Dynamics global"));
            }
            Ok(e)
        };
        let mut values = [0.; 15];
        for (i, (key, preferred)) in DYNAMICS_FIELDS.into_iter().enumerate() {
            let e = entry(key)?;
            let bits = e["bits"]
                .as_u64()
                .and_then(|v| u32::try_from(v).ok())
                .ok_or_else(|| invalid("invalid Dynamics word"))?;
            let value = f32::from_bits(bits);
            if !address(&e["address"], preferred)
                || !value.is_finite()
                || e["value"].as_f64().map(|v| (v as f32).to_bits()) != Some(bits)
            {
                return Err(invalid("Dynamics address/value/word mismatch"));
            }
            values[i] = value;
        }
        let e = entry("APPLY_ROLLING_FRICTION_BY_CONSTRAINT")?;
        let byte = e["bits"]
            .as_u64()
            .and_then(|v| u8::try_from(v).ok())
            .ok_or_else(|| invalid("invalid Dynamics bool byte"))?;
        if !address(&e["address"], 0x2131b14) || e["value"].as_bool() != Some(byte != 0) {
            return Err(invalid("Dynamics bool mismatch"));
        }
        let map = &r["ground_materials"];
        let count = map["group_count"]["value"]
            .as_u64()
            .filter(|v| *v <= i32::MAX as u64)
            .ok_or_else(|| invalid("invalid live ground group count"))? as u32;
        let material_map: [i32; 256] = serde_json::from_value::<Vec<i32>>(map["entries"].clone())
            .map_err(io::Error::other)?
            .try_into()
            .map_err(|_| invalid("live ground map requires 256 entries"))?;
        if !address(&map["address"], 0x21316f8)
            || !address(&map["group_count"]["address"], 0x1a5b968)
            || material_map
                .iter()
                .any(|v| *v < -1 || (*v >= 0 && *v as u32 >= count))
        {
            return Err(invalid("invalid live ground map"));
        }
        let output = DynamicsGlobals {
            chassis: crate::selected_chassis::Runtime {
                impulse_cap_scale: values[10],
                brake_factors: crate::solver::callbacks::BrakeFactors {
                    braked: values[8],
                    released: values[9],
                },
                roller_friction: crate::roller_friction::Settings {
                    gain_min: values[4],
                    gain_max: values[5],
                    angle_min_degrees: values[6],
                    angle_max_degrees: values[7],
                },
            },
            joint_limit_deadzone: values[11],
            force_wheel_lock: byte != 0,
            squared_alignment_threshold: values[14],
        };
        Ok((
            Self {
                arg_one: values[12],
                arg_zero: values[13],
                wheel_resistance: std::array::from_fn(|i| Some(values[i])),
                material_map,
                group_count: count,
            },
            output,
        ))
    }
    /// Explicit observed runtime state, never a replacement for missing input.
    /// Only the four wheel-resistance words are applied; other globals retain
    /// their own configured owners. All validation precedes publication.
    pub fn apply_live_wheel_resistance(&mut self, source: impl Read) -> io::Result<()> {
        let resource: serde_json::Value =
            serde_json::from_reader(source.take(16_385)).map_err(io::Error::other)?;
        if resource["format"] != "wot-live-physics-runtime-v1"
            || resource["client_build"] != crate::CLIENT_BUILD
            || resource["stage_label"].as_str().is_none_or(str::is_empty)
            || resource["captured_at"].as_str().is_none_or(str::is_empty)
        {
            return Err(invalid("unsupported live runtime capture"));
        }
        let entries = resource["values"]
            .as_array()
            .filter(|entries| entries.len() == 4)
            .ok_or_else(|| invalid("live capture requires four wheel-resistance words"))?;
        let parameters = [
            WheelResistanceParameter::HullTiltCosineSlack,
            WheelResistanceParameter::ArgOne,
            WheelResistanceParameter::ArgMax,
            WheelResistanceParameter::ValMax,
        ];
        let mut overrides = Vec::new();
        for parameter in parameters {
            let mut matching = entries
                .iter()
                .filter(|entry| entry["key"] == parameter.native_key());
            let entry = matching
                .next()
                .ok_or_else(|| invalid("missing live runtime key"))?;
            if matching.next().is_some() {
                return Err(invalid("duplicate live runtime key"));
            }
            let word = entry["bits"]
                .as_u64()
                .and_then(|word| u32::try_from(word).ok())
                .ok_or_else(|| invalid("invalid live runtime word"))?;
            let value = f32::from_bits(word);
            if !value.is_finite()
                || entry["value"].as_f64().map(|v| (v as f32).to_bits()) != Some(word)
            {
                return Err(invalid("live runtime value/word mismatch"));
            }
            overrides.push(Override::WheelResistance(parameter, f64::from(value)));
        }
        self.apply_overrides(&overrides)
            .map_err(|_| invalid("invalid live runtime overrides"))
    }

    /// Require an explicit resource exported from the pinned image. There is
    /// deliberately no Default implementation or missing-resource fallback.
    pub fn read_initial(mut source: impl Read) -> io::Result<Self> {
        let mut bytes = Vec::new();
        source.by_ref().take(32_769).read_to_end(&mut bytes)?;
        if bytes.len() > 32_768 {
            return Err(invalid("runtime initial-state resource exceeds limit"));
        }
        let resource: InitialResource = serde_json::from_slice(&bytes).map_err(io::Error::other)?;
        if resource.format != "wot-physics-runtime-initial-v1"
            || resource.client_build != crate::CLIENT_BUILD
            || resource.state_scope != "pe_loader_initial_state"
            || resource.image_base != 0x400000
            || resource.architecture != "x86"
        {
            return Err(invalid(
                "unsupported runtime initial-state identity or scope",
            ));
        }
        let map = resource.ground_materials;
        if !word_origin(&resource.rail.arg_one, 0x1a5ba38, "section_raw_data")
            || resource.rail.arg_one.word != 0x3f000000
            || !word_origin(&resource.rail.arg_zero, 0x2131b10, "section_zero_fill")
            || !word_origin(&map.group_count, 0x1a5b968, "section_raw_data")
            || map.group_count.word != 1
            || map.address != 0x21316f8
            || map.section != ".data"
            || map.storage != "section_zero_fill"
            || resource.rail.arg_zero.word != 0
            || map.entries.iter().any(|&v| v != 0)
        {
            return Err(invalid("runtime initial-state provenance mismatch"));
        }
        let arg_one = f32::from_bits(resource.rail.arg_one.word);
        let arg_zero = f32::from_bits(resource.rail.arg_zero.word);
        if !arg_one.is_finite() || !arg_zero.is_finite() {
            return Err(invalid("nonfinite initial Rail parameter"));
        }
        let group_count = map.group_count.word;
        let material_map: [i32; 256] = map
            .entries
            .try_into()
            .map_err(|_| invalid("runtime material map requires exactly 256 entries"))?;
        if material_map
            .iter()
            .any(|&v| v < -1 || (v >= 0 && v as u32 >= group_count))
        {
            return Err(invalid(
                "initial material index exceeds declared group count",
            ));
        }
        Ok(Self {
            arg_one,
            arg_zero,
            material_map,
            group_count,
            wheel_resistance: [None; 4],
        })
    }

    /// Native Rail consumes ARG_ONE as blend_start and ARG_ZERO as blend_end.
    pub fn rail_blend_range(&self) -> [f32; 2] {
        [self.arg_one, self.arg_zero]
    }

    pub fn group_count(&self) -> u32 {
        self.group_count
    }

    /// Consumer order for SelectedMaterials: threshold, start, end, factor.
    /// Partial publication remains unavailable; repeated keys replace their
    /// previous values just as independent native setup calls do.
    pub fn wheel_resistance_globals(&self) -> Result<[f32; 4], Error> {
        let mut result = [0.; 4];
        for (output, value) in result.iter_mut().zip(self.wheel_resistance) {
            *output = value.ok_or(Error::MissingWheelResistanceParameter)?;
        }
        Ok(result)
    }

    /// Native 0x00f600d0 returns -1 for all IDs outside its 256-entry domain.
    pub fn mapped_material(&self, material_id: u32) -> i32 {
        self.material_map
            .get(material_id as usize)
            .copied()
            .unwrap_or(-1)
    }

    pub fn select_rail_material(
        &self,
        records: &[[RailMaterial; 3]],
        material_id: u32,
        category: u32,
    ) -> Result<RailMaterial, SolverError> {
        select_material(records, self.mapped_material(material_id), category)
    }

    /// Explicit updates commit as one operation. Invalid input preserves the
    /// previous state rather than replaying native invalid-call map clearing.
    /// Groups replace the whole map with -1, then assign in supplied order;
    /// an ID repeated by later groups belongs to the last group.
    pub fn apply_overrides(&mut self, updates: &[Override]) -> Result<(), Error> {
        let mut candidate = self.clone();
        for update in updates {
            match update {
                Override::WheelResistance(parameter, value) => {
                    candidate.wheel_resistance[parameter.index()] = Some(narrow(*value)?);
                }
                Override::RailSlopeFactorArgOne(value) => candidate.arg_one = narrow(*value)?,
                Override::RailSlopeFactorArgZero(value) => candidate.arg_zero = narrow(*value)?,
                Override::GroundMaterialGroups(groups) => {
                    let count = u32::try_from(groups.len()).map_err(|_| Error::TooManyGroups)?;
                    // Stored mapped indices are signed native 32-bit words.
                    if count > i32::MAX as u32 {
                        return Err(Error::TooManyGroups);
                    }
                    let mut map = [-1; 256];
                    for (index, group) in groups.iter().enumerate() {
                        for &material in group {
                            let entry = map
                                .get_mut(material as usize)
                                .ok_or(Error::InvalidMaterialId)?;
                            *entry = index as i32;
                        }
                    }
                    candidate.material_map = map;
                    candidate.group_count = count;
                }
            }
        }
        *self = candidate;
        Ok(())
    }
}

fn narrow(value: f64) -> Result<f32, Error> {
    let result = value as f32;
    if value.is_finite() && result.is_finite() {
        Ok(result)
    } else {
        Err(Error::NonFiniteInput)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::{Value, json};

    fn resource() -> Value {
        let word = |address: u32, word: u32, storage: &str| {
            json!({
                "address": address, "word": word, "section": ".data", "storage": storage,
            })
        };
        json!({
            "format": "wot-physics-runtime-initial-v1", "client_build": crate::CLIENT_BUILD,
            "state_scope": "pe_loader_initial_state", "architecture": "x86", "image_base": 0x400000,
            "rail": {
                "arg_one": word(0x1a5ba38, 0x3f000000, "section_raw_data"),
                "arg_zero": word(0x2131b10, 0, "section_zero_fill"),
            },
            "ground_materials": {
                "address": 0x21316f8, "section": ".data", "storage": "section_zero_fill",
                "entries": vec![0; 256],
                "group_count": word(0x1a5b968, 1, "section_raw_data"),
            },
        })
    }
    fn initial() -> RuntimeParameters {
        RuntimeParameters::read_initial(serde_json::to_vec(&resource()).unwrap().as_slice())
            .unwrap()
    }

    #[test]
    fn observed_runtime_words_apply_atomically_without_becoming_defaults() {
        let mut runtime = initial();
        assert!(runtime.wheel_resistance_globals().is_err());
        let keys = [
            WheelResistanceParameter::HullTiltCosineSlack,
            WheelResistanceParameter::ArgOne,
            WheelResistanceParameter::ArgMax,
            WheelResistanceParameter::ValMax,
        ];
        let mut capture = serde_json::json!({"format": "wot-live-physics-runtime-v1",
            "client_build": crate::CLIENT_BUILD, "stage_label": "battle",
            "captured_at": "2026-12-25T20:16:30Z", "values": keys.map(|key|
                serde_json::json!({"key": key.native_key(), "value": 0., "bits": 0}))});
        runtime
            .apply_live_wheel_resistance(serde_json::to_vec(&capture).unwrap().as_slice())
            .unwrap();
        assert_eq!(
            runtime
                .wheel_resistance_globals()
                .unwrap()
                .map(f32::to_bits),
            [0; 4]
        );
        let before = runtime.clone();
        capture["values"][3]["bits"] = serde_json::json!(0x3f800000_u32);
        assert!(
            runtime
                .apply_live_wheel_resistance(serde_json::to_vec(&capture).unwrap().as_slice())
                .is_err()
        );
        assert_eq!(runtime, before);
    }

    #[test]
    fn explicit_initial_image_words_and_zero_fill_feed_rail_material_selection() {
        let state = initial();
        assert_eq!(state.rail_blend_range().map(f32::to_bits), [0x3f000000, 0]);
        assert_eq!(state.group_count(), 1);
        for id in 0..256 {
            assert_eq!(state.mapped_material(id), 0);
        }
        assert_eq!(state.mapped_material(256), -1);
        assert_eq!(state.mapped_material(u32::MAX), -1);
        let a = RailMaterial {
            start: 1.,
            first: 2.,
            end: 3.,
            last: 4.,
            fixed: 5.,
        };
        let records = [[
            a,
            RailMaterial { fixed: 6., ..a },
            RailMaterial { fixed: 7., ..a },
        ]];
        assert_eq!(
            state.select_rail_material(&records, 255, 3).unwrap().fixed,
            5.
        );
        assert_eq!(
            state.select_rail_material(&records, 256, 2).unwrap().fixed,
            6.
        );
        assert_eq!(
            state.select_rail_material(&[], 0, 3),
            Err(SolverError::MissingMaterial)
        );
    }

    #[test]
    fn ordered_group_replacement_retains_empty_groups_and_last_assignment_wins() {
        let mut state = initial();
        state
            .apply_overrides(&[Override::GroundMaterialGroups(vec![
                vec![1, 2, 255],
                vec![2],
                vec![],
                vec![1, 3],
            ])])
            .unwrap();
        assert_eq!(state.group_count(), 4);
        assert_eq!(
            [
                state.mapped_material(1),
                state.mapped_material(2),
                state.mapped_material(3),
                state.mapped_material(255)
            ],
            [3, 1, 3, 0]
        );
        assert_eq!(state.mapped_material(0), -1);
        state
            .apply_overrides(&[Override::GroundMaterialGroups(vec![])])
            .unwrap();
        assert_eq!(state.group_count(), 0);
        assert!((0..256).all(|id| state.mapped_material(id) == -1));
    }

    #[test]
    fn override_batches_are_transactional_and_keep_finite_narrowing_and_signed_zero() {
        let mut state = initial();
        let old = state.clone();
        assert_eq!(
            state.apply_overrides(&[
                Override::RailSlopeFactorArgOne(2.),
                Override::GroundMaterialGroups(vec![vec![0], vec![256]])
            ]),
            Err(Error::InvalidMaterialId)
        );
        assert_eq!(state, old);
        for value in [f64::NAN, f64::INFINITY, f64::MAX] {
            assert_eq!(
                state.apply_overrides(&[
                    Override::RailSlopeFactorArgOne(2.),
                    Override::RailSlopeFactorArgZero(value)
                ]),
                Err(Error::NonFiniteInput)
            );
            assert_eq!(state, old);
        }
        state
            .apply_overrides(&[
                Override::RailSlopeFactorArgOne(1.0 / 3.0),
                Override::RailSlopeFactorArgZero(-0.),
            ])
            .unwrap();
        assert_eq!(
            state.rail_blend_range().map(f32::to_bits),
            [(1.0f64 / 3.0) as f32, -0.0f32].map(f32::to_bits)
        );
    }

    #[test]
    fn wheel_resistance_requires_every_explicit_key_and_preserves_partial_state() {
        use WheelResistanceParameter::*;
        let keys = [HullTiltCosineSlack, ArgOne, ArgMax, ValMax];
        for mask in 0..16 {
            let mut state = initial();
            for (index, key) in keys.into_iter().enumerate() {
                if mask & (1 << index) != 0 {
                    state
                        .apply_overrides(&[Override::WheelResistance(key, index as f64 + 0.25)])
                        .unwrap();
                }
            }
            if mask == 15 {
                assert_eq!(
                    state.wheel_resistance_globals(),
                    Ok([0.25, 1.25, 2.25, 3.25])
                );
            } else {
                assert_eq!(
                    state.wheel_resistance_globals(),
                    Err(Error::MissingWheelResistanceParameter)
                );
            }
            let old = state.clone();
            for invalid in [f64::NAN, f64::INFINITY, f64::MAX] {
                assert_eq!(
                    state.apply_overrides(&[
                        Override::WheelResistance(ArgOne, 12.),
                        Override::WheelResistance(ValMax, invalid),
                    ]),
                    Err(Error::NonFiniteInput)
                );
                assert_eq!(state, old);
            }
            for (index, key) in keys.into_iter().enumerate() {
                state
                    .apply_overrides(&[Override::WheelResistance(key, -(index as f64))])
                    .unwrap();
            }
            assert_eq!(
                state.wheel_resistance_globals().unwrap().map(f32::to_bits),
                [-0.0_f32, -1., -2., -3.].map(f32::to_bits)
            );
        }
    }

    #[test]
    fn wrong_provenance_shape_and_scope_do_not_become_runtime_defaults() {
        for variant in 0..6 {
            let mut value = resource();
            match variant {
                0 => value["state_scope"] = json!("effective_game_configuration"),
                1 => value["ground_materials"]["entries"] = json!(vec![0; 255]),
                2 => value["rail"]["arg_one"]["word"] = json!(0x7f800000u32),
                3 => value["rail"]["arg_zero"]["word"] = json!(1),
                4 => value["ground_materials"]["entries"][0] = json!(-1),
                _ => value["rail"]["arg_one"]["address"] = json!(0),
            }
            assert!(
                RuntimeParameters::read_initial(serde_json::to_vec(&value).unwrap().as_slice())
                    .is_err()
            );
        }
        assert!(RuntimeParameters::read_initial(&b""[..]).is_err());
    }
}
