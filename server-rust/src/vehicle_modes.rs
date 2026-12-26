//! #1513 physics_shared configuration projection with native descriptor inputs.
//! This does not derive padded hitTester bounds or call physics.configure's
//! downstream native settings reader.
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use std::collections::BTreeMap;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Error {
    InvalidConfiguration,
    InvalidNumber,
    UndefinedResult,
    MissingMaterial,
    MissingGeometry,
}

#[derive(Clone, Debug)]
pub struct ModeDescriptor {
    pub vehicle_name: String,
    pub weight_kg: f64,
    pub has_siege_mode: bool,
    pub hull_aiming: Value,
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
struct HullPitch {
    is_available: bool,
    is_enabled: bool,
    wheel_correction_center_z: f64,
    wheels_correction_speed: f64,
    wheels_correction_angles: HullAngles,
}
#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
struct HullAngles {
    pitch_min: f64,
    pitch_max: f64,
}
#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
struct HullYaw {
    is_available: bool,
}
#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct HullAiming {
    pitch: HullPitch,
    yaw: HullYaw,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct HullResource {
    format: String,
    client_build: String,
    vehicle: String,
    source: Value,
    hull_aiming: HullAiming,
}

impl ModeDescriptor {
    /// Join independently resolved selected mass/mode availability to the
    /// vehicle's own reviewed resource projection. Angles are already radians;
    /// no shared descriptor or default aiming configuration is substituted.
    pub fn from_hull_aiming_resource(
        vehicle_name: &str,
        weight_kg: f64,
        has_siege_mode: bool,
        source: impl std::io::Read,
    ) -> Result<Self, Error> {
        let resource: HullResource =
            serde_json::from_reader(source.take(32769)).map_err(|_| Error::InvalidConfiguration)?;
        if resource.format != "wot-vehicle-hull-aiming-v1"
            || resource.client_build != crate::CLIENT_BUILD
            || resource.vehicle != vehicle_name
            || !resource.source.is_object()
        {
            return Err(Error::InvalidConfiguration);
        }
        let pitch = &resource.hull_aiming.pitch;
        if ![
            weight_kg,
            pitch.wheel_correction_center_z,
            pitch.wheels_correction_speed,
            pitch.wheels_correction_angles.pitch_min,
            pitch.wheels_correction_angles.pitch_max,
        ]
        .into_iter()
        .all(f64::is_finite)
            || weight_kg <= 0.
            || pitch.wheels_correction_speed < 0.
        {
            return Err(Error::InvalidNumber);
        }
        Ok(Self {
            vehicle_name: vehicle_name.to_owned(),
            weight_kg,
            has_siege_mode,
            hull_aiming: serde_json::to_value(resource.hull_aiming)
                .map_err(|_| Error::InvalidConfiguration)?,
        })
    }
}

/// Outputs of the two native Math.Vector3-dependent bytecode blocks. The caller
/// must supply genuine descriptor/native geometry, not authored BSP AABBs.
#[derive(Clone, Debug, Deserialize, Serialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct GeometryProjection {
    pub hull_size: [f32; 3],
    pub hull_box_offset_z: f32,
    pub turret_top_position: [f32; 3],
    /// Scalar Python arithmetic, not a Vector3 component.
    pub turret_top_width: f64,
}

/// Values exposed by the exact descriptor's loaded ModelHitTester/Math.Vector3
/// objects. Authored triangle bounds do not establish these native loader bounds.
#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct DescriptorGeometry {
    pub chassis_bounds: [[f32; 3]; 2],
    pub hull_bounds: [[f32; 3]; 2],
    pub turret_bounds: [[f32; 3]; 2],
    pub hull_position: [f32; 3],
    pub turret_position: [f32; 3],
    pub use_hull_z: bool,
}

impl DescriptorGeometry {
    /// configurePhysicsMode bytecode 692..864 and 952..1166. Vector addition
    /// and multiplication narrow each component in native ADDSS/MULSS order;
    /// indexed components become Python doubles. Each assignment to topPos.y
    /// narrows separately, so a single final cast changes legal results.
    pub fn project(
        &self,
        configuration: &Value,
        descriptor: &ModeDescriptor,
    ) -> Result<GeometryProjection, Error> {
        for bounds in [self.chassis_bounds, self.hull_bounds, self.turret_bounds] {
            if bounds.into_iter().flatten().any(|v| !v.is_finite())
                || (0..3).any(|i| bounds[0][i] > bounds[1][i])
            {
                return Err(Error::InvalidNumber);
            }
        }
        if self
            .hull_position
            .into_iter()
            .chain(self.turret_position)
            .any(|v| !v.is_finite())
        {
            return Err(Error::InvalidNumber);
        }
        let chassis = field(configuration, "chassis")?;
        let body_height = num(chassis, "bodyHeight")?;
        let clearance = num(chassis, "clearance")?;
        let width = f64::from(self.chassis_bounds[1][0]) - f64::from(self.chassis_bounds[0][0]);
        let length_bounds = if descriptor.has_siege_mode && self.use_hull_z {
            self.hull_bounds
        } else {
            self.chassis_bounds
        };
        let length = f64::from(length_bounds[1][2]) - f64::from(length_bounds[0][2]);
        let hull_box_offset_z = (self.chassis_bounds[0][2] + self.chassis_bounds[1][2]) * 0.5_f32;
        let mut top: [f32; 3] =
            std::array::from_fn(|i| self.hull_position[i] + self.turret_position[i]);
        top[1] = (f64::from(top[1])
            + ((f64::from(self.turret_bounds[1][1]) - clearance) - body_height))
            as f32;
        let scaled = f64::from(top[1]) * 0.8;
        top[1] = (if scaled > 0.1 { scaled } else { 0.1 }) as f32;
        top[1] = (f64::from(top[1]) + body_height * 0.5) as f32;
        let turret_width =
            (f64::from(self.turret_bounds[1][0]) - f64::from(self.turret_bounds[0][0])) * 0.7;
        let minimum_width = width * 0.25;
        let result = GeometryProjection {
            hull_size: [width as f32, body_height as f32, length as f32],
            hull_box_offset_z,
            turret_top_position: top,
            turret_top_width: if minimum_width > turret_width {
                minimum_width
            } else {
                turret_width
            },
        };
        if result
            .hull_size
            .into_iter()
            .chain([hull_box_offset_z])
            .chain(top)
            .all(f32::is_finite)
            && result.turret_top_width.is_finite()
        {
            Ok(result)
        } else {
            Err(Error::UndefinedResult)
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct UpdatedConfig {
    pub detailed: Value,
    pub configuration: Value,
}

/// Explicit resource input for one descriptor's installed engine/chassis.
/// `base` may be null only when the caller intentionally invokes the original
/// editor/no-base path. It is never replaced with a fabricated vehicle record.
pub struct SelectedModules<'a> {
    pub base: &'a Value,
    pub detailed: &'a Value,
    pub engine: &'a str,
    pub chassis: &'a str,
}

/// The original siege branch takes its base from this descriptor's detailed
/// resource; it does not reuse the normal mode's externally supplied base.
pub struct SiegeModules<'a> {
    pub detailed: &'a Value,
    pub engine: &'a str,
    pub chassis: &'a str,
}

#[derive(Clone, Debug, PartialEq)]
pub struct SelectedConfiguration {
    pub configuration: Value,
    pub normal_detailed: Value,
    pub siege_detailed: Option<Value>,
}

/// configurePhysics bytecode 0..246: copy the explicitly supplied shared
/// dictionary, select its gearbox and apply installed normal/siege resources.
/// The gearbox fallback is the original function's literal, not invented drive
/// tuning. This API does not select the shared dictionary as a retail server
/// configuration: callers must establish the resource provenance separately.
pub fn assemble_configuration(
    default_configuration: &Value,
    current_detailed: &Value,
    normal: &SelectedModules<'_>,
    siege: Option<&SiegeModules<'_>>,
    has_siege_mode: bool,
    material_map: &Value,
) -> Result<SelectedConfiguration, Error> {
    let mut cfg = default_configuration.clone();
    object(&cfg)?;
    let gearbox = current_detailed
        .as_object()
        .and_then(|v| v.get("fakegearbox"))
        .cloned()
        .unwrap_or_else(|| {
            serde_json::json!({
                "fwdgears": {"switchSpeed": [2, 5, 15], "switchHysteresis": [1, 2, 3],
                             "lowRpm": [0.2, 0.2, 0.2], "highRpm": [0.9, 0.9, 0.9]},
                "bkwdgears": {"switchSpeed": [2, 5, 15], "switchHysteresis": [1, 2, 3],
                             "lowRpm": [0.2, 0.2, 0.2], "highRpm": [0.9, 0.9, 0.9]}
            })
        });
    put(&mut cfg, "fakegearbox", gearbox)?;
    let mut normal_detailed = normal.detailed.clone();
    let mut siege_detailed = None;
    if truth(normal.base) {
        let updated = update_config(
            normal.base,
            normal.detailed,
            normal.engine,
            normal.chassis,
            &cfg,
            material_map,
        )?;
        cfg = updated.configuration;
        normal_detailed = updated.detailed;
        if has_siege_mode {
            let siege = siege.ok_or(Error::InvalidConfiguration)?;
            let mode = field(field(&cfg, "modes")?, "siegeMode")?;
            let updated = update_config(
                siege.detailed,
                siege.detailed,
                siege.engine,
                siege.chassis,
                mode,
                material_map,
            )?;
            put(
                nested_mut(&mut cfg, "modes")?,
                "siegeMode",
                updated.configuration,
            )?;
            siege_detailed = Some(updated.detailed);
        }
    }
    Ok(SelectedConfiguration {
        configuration: cfg,
        normal_detailed,
        siege_detailed,
    })
}

fn object(value: &Value) -> Result<&Map<String, Value>, Error> {
    value.as_object().ok_or(Error::InvalidConfiguration)
}
fn field<'a>(value: &'a Value, key: &str) -> Result<&'a Value, Error> {
    object(value)?.get(key).ok_or(Error::InvalidConfiguration)
}
fn number(value: &Value) -> Result<f64, Error> {
    let result = value.as_f64().ok_or(Error::InvalidNumber)?;
    if result.is_finite() {
        Ok(result)
    } else {
        Err(Error::InvalidNumber)
    }
}
fn num(value: &Value, key: &str) -> Result<f64, Error> {
    number(field(value, key)?)
}
fn value(number: f64) -> Result<Value, Error> {
    if !number.is_finite() {
        return Err(Error::UndefinedResult);
    }
    Ok(Value::from(number))
}
fn put(target: &mut Value, key: &str, value: Value) -> Result<(), Error> {
    target
        .as_object_mut()
        .ok_or(Error::InvalidConfiguration)?
        .insert(key.into(), value);
    Ok(())
}
fn put_number(target: &mut Value, key: &str, number: f64) -> Result<(), Error> {
    put(target, key, value(number)?)
}
fn nested_mut<'a>(target: &'a mut Value, key: &str) -> Result<&'a mut Value, Error> {
    target
        .as_object_mut()
        .ok_or(Error::InvalidConfiguration)?
        .get_mut(key)
        .ok_or(Error::InvalidConfiguration)
}
fn truth(value: &Value) -> bool {
    match value {
        Value::Null => false,
        Value::Bool(v) => *v,
        Value::Number(n) => n.as_f64() != Some(0.),
        Value::String(v) => !v.is_empty(),
        Value::Array(v) => !v.is_empty(),
        Value::Object(v) => !v.is_empty(),
    }
}
fn shallow_update(destination: &mut Value, source: &Value) -> Result<(), Error> {
    let destination = destination
        .as_object_mut()
        .ok_or(Error::InvalidConfiguration)?;
    for (key, value) in object(source)? {
        destination.insert(key.clone(), value.clone());
    }
    Ok(())
}

/// updatePhysicsCfg's shallow selected-module projection. Material map values
/// are exact integer material IDs from EFFECT_MATERIAL_INDEXES_BY_NAMES. This
/// returns both native Python mutation targets, preserving their resulting data
/// without cross-call object aliasing. A failure returns no partial projection.
pub fn update_config(
    base: &Value,
    detailed: &Value,
    engine_name: &str,
    chassis_name: &str,
    configuration: &Value,
    material_map: &Value,
) -> Result<UpdatedConfig, Error> {
    let mut detailed = detailed.clone();
    shallow_update(&mut detailed, base)?;
    let mut cfg = configuration.clone();
    object(&cfg)?;
    for (family, name, destination) in [
        ("engines", engine_name, "engine"),
        ("chassis", chassis_name, "chassis"),
    ] {
        if let Some(selected) = object(field(base, family)?)?.get(name).filter(|v| truth(v)) {
            cfg.as_object_mut()
                .unwrap()
                .entry(destination)
                .or_insert_with(|| Value::Object(Map::new()));
            shallow_update(nested_mut(&mut cfg, destination)?, selected)?;
            if destination == "chassis" {
                let grounds = field(field(&cfg, "chassis")?, "grounds")?;
                let soft = field(grounds, "soft")?.clone();
                let mut indexed = Map::new();
                for (name, parameters) in object(grounds)? {
                    if name == "soft" {
                        continue;
                    }
                    let id = field(material_map, name)
                        .map_err(|_| Error::MissingMaterial)?
                        .as_u64()
                        .ok_or(Error::InvalidConfiguration)?;
                    let mut parameters = parameters.clone();
                    put(&mut parameters, "soft", soft.clone())?;
                    if indexed.insert(id.to_string(), parameters).is_some() {
                        return Err(Error::InvalidConfiguration);
                    }
                }
                put(
                    nested_mut(&mut cfg, "chassis")?,
                    "grounds",
                    Value::Object(indexed),
                )?;
            }
        }
    }
    if let Some(gearbox) = object(base)?.get("fakegearbox").filter(|v| !v.is_null()) {
        put(&mut cfg, "fakegearbox", gearbox.clone())?;
    }
    Ok(UpdatedConfig {
        detailed,
        configuration: cfg,
    })
}

/// Reviewed valid-domain applyRotationAndPowerFactors arithmetic. Native Python
/// catches exceptions after partial writes; Rust reports the local failure and
/// leaves the supplied configuration unchanged instead of publishing that state.
pub fn apply_factors(configuration: &Value) -> Result<Value, Error> {
    let mut cfg = configuration.clone();
    let power = num(field(&cfg, "engine")?, "smplEnginePower")? * num(&cfg, "powerFactor")?;
    put_number(nested_mut(&mut cfg, "engine")?, "smplEnginePower", power)?;
    let rotation = num(&cfg, "rotationFactor")?;
    let angular = num(&cfg, "angVelocityFactor")? * rotation;
    put_number(&mut cfg, "angVelocityFactor", angular)?;
    let arm = field(&cfg, "hullSize")?
        .as_array()
        .and_then(|v| v.first())
        .ok_or(Error::InvalidConfiguration)?;
    let speed = (number(arm)? * num(&cfg, "angVelocityFactor0")?) * rotation;
    put_number(&mut cfg, "smplRotSpeed", speed)?;
    for key in ["gimletGoalWOnSpot", "gimletGoalWOnMove"] {
        let scaled = num(&cfg, key)? * rotation;
        put_number(&mut cfg, key, scaled)?;
    }
    let spot = field(&cfg, "gimletGoalWOnSpot")?.clone();
    let moving = field(&cfg, "gimletGoalWOnMove")?.clone();
    put(&mut cfg, "wPushedRot", spot.clone())?;
    put_number(&mut cfg, "wPushedHB", number(&spot)? * 0.98)?;
    put(&mut cfg, "wPushedDiag", moving)?;
    Ok(cfg)
}

/// configurePhysicsMode outside its two native-vector geometry blocks. All
/// arithmetic here is Python double precision; native settings conversion is a
/// separate downstream boundary. The explicit geometry fields are preprojected.
pub fn configure_mode(
    configuration: &Value,
    descriptor: &ModeDescriptor,
    geometry: &GeometryProjection,
    gravity_factor: f64,
) -> Result<Value, Error> {
    if !descriptor.weight_kg.is_finite()
        || !gravity_factor.is_finite()
        || !geometry
            .hull_size
            .into_iter()
            .chain([geometry.hull_box_offset_z])
            .chain(geometry.turret_top_position)
            .all(f32::is_finite)
        || !geometry.turret_top_width.is_finite()
    {
        return Err(Error::InvalidNumber);
    }
    let mut cfg = configuration.clone();
    const CHASSIS_FIELDS: &[&str] = &[
        "angVelocityFactor",
        "angVelocityFactor0",
        "gimletGoalWOnSpot",
        "gimletGoalWOnMove",
        "isRotationAroundCenter",
        "centerRotationFwdSpeed",
        "movementRevertSpeed",
        "fwLagRatio",
        "bkLagRatio",
        "rotFritionFactor",
        "comFrictionYOffs",
        "comSideFriction",
        "pushStop",
        "gimletPushOnSpotInit",
        "gimletPushOnSpotFinal",
        "gimletPushOnMoveInit",
        "gimletPushOnMoveFinal",
        "gimletVelScaleMin",
        "gimletVelScaleMax",
        "pushRotOnSpotFixedPeriod",
        "pushRotOnMoveFixedPeriod",
        "pushRotOnSpotGrowPeriod",
        "pushRotOnMoveGrowPeriod",
        "bodyHeight",
        "hullCOMShiftY",
        "hullInertiaFactors",
        "clearance",
    ];
    for &key in CHASSIS_FIELDS {
        let copied = field(field(&cfg, "chassis")?, key)?.clone();
        put(&mut cfg, key, copied)?;
    }
    for key in [
        "smplFwMaxSpeed",
        "smplBkMaxSpeed",
        "powerFactor",
        "rotationFactor",
    ] {
        let copied = field(field(&cfg, "engine")?, key)?.clone();
        put(&mut cfg, key, copied)?;
    }
    put_number(&mut cfg, "fullMass", descriptor.weight_kg * 0.001)?;
    let forward = num(&cfg, "smplFwMaxSpeed")?;
    let backward = num(&cfg, "smplBkMaxSpeed")?;
    let driven = if backward > forward {
        backward
    } else {
        forward
    };
    if driven == 0. {
        return Err(Error::UndefinedResult);
    }
    let absolute = num(&cfg, "absoluteSpeedLimit")?;
    let excess = driven * num(&cfg, "allowedRPMExcessUnbounded")?;
    let speed_limit = if excess < absolute { excess } else { absolute };
    let ratio = speed_limit / driven;
    put_number(
        &mut cfg,
        "allowedRPMExcess",
        if ratio > 1. { ratio } else { 1. },
    )?;
    let resistance = num(&cfg, "overspeedResistBaseFactor")? / driven;
    put_number(&mut cfg, "overspeedResistFactor", resistance)?;
    let complex = Value::Bool(descriptor.vehicle_name == "sweden:S11_Strv_103B");
    put(&mut cfg, "useComplexForm", complex.clone())?;
    put(nested_mut(&mut cfg, "shape")?, "useComplexForm", complex)?;
    put(
        &mut cfg,
        "hullSize",
        Value::Array(
            geometry
                .hull_size
                .into_iter()
                .map(|v| Value::from(f64::from(v)))
                .collect(),
        ),
    )?;
    put(
        &mut cfg,
        "turretTopPos",
        Value::Array(
            geometry
                .turret_top_position
                .into_iter()
                .map(|v| Value::from(f64::from(v)))
                .collect(),
        ),
    )?;
    put_number(
        &mut cfg,
        "hullBoxOffsetZ",
        f64::from(geometry.hull_box_offset_z),
    )?;
    put_number(&mut cfg, "turretTopWidth", geometry.turret_top_width)?;
    let gravity = num(&cfg, "gravity")? * gravity_factor;
    put_number(&mut cfg, "gravity", gravity)?;
    let torque = field(field(&cfg, "engine")?, "engineTorque")?
        .as_array()
        .ok_or(Error::InvalidConfiguration)?;
    let mut projected = Vec::new();
    for pair in torque {
        let pair = pair
            .as_array()
            .filter(|v| v.len() == 2)
            .ok_or(Error::InvalidConfiguration)?;
        projected.push(Value::Array(vec![
            pair[0].clone(),
            value(number(&pair[1])? * gravity_factor)?,
        ]));
    }
    put(
        nested_mut(&mut cfg, "engine")?,
        "engineTorque",
        Value::Array(projected),
    )?;
    let push = object(&cfg)?
        .get("gimletPushOnSpotFinal")
        .cloned()
        .unwrap_or(Value::from(0.));
    put(&mut cfg, "pushHB", push)?;
    let radius = num(field(&cfg, "chassis")?, "wheelRadius")?;
    if radius == 0. {
        return Err(Error::UndefinedResult);
    }
    put_number(
        nested_mut(&mut cfg, "engine")?,
        "smplEngJoinRatio",
        0.020000000000000004 / radius,
    )?;
    cfg = apply_factors(&cfg)?;
    put(
        &mut cfg,
        "siegeModeAvailable",
        Value::Bool(descriptor.has_siege_mode),
    )?;
    let pitch = field(&descriptor.hull_aiming, "pitch")?;
    let destination = nested_mut(nested_mut(&mut cfg, "hullAiming")?, "pitch")?;
    for (source, target) in [
        ("wheelCorrectionCenterZ", "correctionCenterZ"),
        ("wheelsCorrectionSpeed", "correctionSpeed"),
    ] {
        put(destination, target, field(pitch, source)?.clone())?;
    }
    let angles = field(pitch, "wheelsCorrectionAngles")?;
    put_number(destination, "pitchMin", -num(angles, "pitchMax")?)?;
    put_number(destination, "pitchMax", -num(angles, "pitchMin")?)?;
    let aiming = truth(field(
        field(&descriptor.hull_aiming, "yaw")?,
        "isAvailable",
    )?) || truth(field(pitch, "isAvailable")?);
    put(&mut cfg, "enableSabilization", Value::Bool(!aiming))?;
    const GIMLET_FIELDS: &[&str] = &[
        "wPushedRot",
        "wPushedDiag",
        "wPushedHB",
        "pushHB",
        "pushStop",
        "gimletPushOnSpotInit",
        "gimletPushOnSpotFinal",
        "gimletPushOnMoveInit",
        "gimletPushOnMoveFinal",
        "gimletVelScaleMin",
        "gimletVelScaleMax",
        "pushRotOnSpotFixedPeriod",
        "pushRotOnMoveFixedPeriod",
        "pushRotOnSpotGrowPeriod",
        "pushRotOnMoveGrowPeriod",
    ];
    for &key in GIMLET_FIELDS {
        let copied = field(&cfg, key)?.clone();
        put(nested_mut(&mut cfg, "gimlet")?, key, copied)?;
    }
    let choker = field(field(&cfg, "chassis")?, "rotationByLockChoker")?.clone();
    put(
        nested_mut(&mut cfg, "engine")?,
        "rotationByLockChoker",
        choker,
    )?;
    nested_mut(&mut cfg, "chassis")?
        .as_object_mut()
        .ok_or(Error::InvalidConfiguration)?
        .remove("rotationByLockChoker");
    let join = num(field(&cfg, "engine")?, "smplEngJoinRatio")?;
    if join == 0. {
        return Err(Error::UndefinedResult);
    }
    for (source, target) in [
        ("smplFwMaxSpeed", "engVelMax"),
        ("smplBkMaxSpeed", "engVelBkMax"),
        ("smplRotSpeed", "engVelRot"),
    ] {
        let speed = (num(&cfg, source)? / radius) / join;
        put_number(nested_mut(&mut cfg, "engine")?, target, speed)?;
    }
    let chassis_mass =
        num(&cfg, "fullMass")? * num(field(&cfg, "chassis")?, "chassisMassFraction")?;
    let dry = 1. - num(field(&cfg, "chassis")?, "wheelSinkageResistFactor")?;
    put_number(
        nested_mut(&mut cfg, "chassis")?,
        "chassisMass",
        chassis_mass,
    )?;
    put_number(
        nested_mut(&mut cfg, "chassis")?,
        "wheelDryFrictionFactor",
        if dry > 0. { dry } else { 0. },
    )?;
    let aiming = field(&cfg, "hullAiming")?.clone();
    put(nested_mut(&mut cfg, "chassis")?, "hullAiming", aiming)?;
    Ok(cfg)
}

/// configurePhysics bytecode 246..307: expand independent modes, then project
/// each with the same supplied type descriptor. Earlier default/selected/siege
/// resource assembly and later native configure/center-of-mass writes are not
/// performed here. Every resulting mode requires its own explicit geometry.
pub fn configure_modes(
    configuration: &Value,
    descriptor: &ModeDescriptor,
    geometry: &BTreeMap<String, GeometryProjection>,
    gravity_factor: f64,
) -> Result<Value, Error> {
    let mut expanded = crate::modes::build_configurations(configuration)
        .map_err(|_| Error::InvalidConfiguration)?;
    let modes = expanded
        .get_mut("modes")
        .and_then(Value::as_object_mut)
        .ok_or(Error::InvalidConfiguration)?;
    for (name, mode) in modes {
        let projection = geometry.get(name).ok_or(Error::MissingGeometry)?;
        *mode = configure_mode(mode, descriptor, projection, gravity_factor)?;
    }
    Ok(expanded)
}

/// Expand modes and derive each geometry projection from genuine native
/// descriptor bounds. Body height/clearance are selected separately per mode;
/// callers do not preproject them or reuse normal-mode geometry for siege mode.
pub fn configure_modes_from_bounds(
    configuration: &Value,
    descriptor: &ModeDescriptor,
    geometry: &DescriptorGeometry,
    gravity_factor: f64,
) -> Result<Value, Error> {
    let mut expanded = crate::modes::build_configurations(configuration)
        .map_err(|_| Error::InvalidConfiguration)?;
    let modes = expanded
        .get_mut("modes")
        .and_then(Value::as_object_mut)
        .ok_or(Error::InvalidConfiguration)?;
    for mode in modes.values_mut() {
        let projection = geometry.project(mode, descriptor)?;
        *mode = configure_mode(mode, descriptor, &projection, gravity_factor)?;
    }
    Ok(expanded)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn colliding_material_ids_fail_without_order_dependent_projection() {
        let base = json!({"engines": {}, "chassis": {"tracks": {"grounds": {
            "soft": {"friction": 0.1}, "hard": {"friction": 1.0},
            "medium": {"friction": 0.5}
        }}}});
        let detailed = json!({"preserved": true});
        let config = json!({"engine": {}, "chassis": {}});
        let before = (base.clone(), detailed.clone(), config.clone());
        assert_eq!(
            update_config(
                &base,
                &detailed,
                "motor",
                "tracks",
                &config,
                &json!({"hard": 4, "medium": 4})
            ),
            Err(Error::InvalidConfiguration)
        );
        assert_eq!((base, detailed, config), before);
    }
}
