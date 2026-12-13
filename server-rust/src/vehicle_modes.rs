//! #1513 physics_shared scalar/configuration projection with an explicit native
//! geometry boundary. This does not derive padded hitTester bounds, emulate
//! Math.Vector3, or call the native physics.configure settings reader.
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

/// Outputs of the two native Math.Vector3-dependent bytecode blocks. The caller
/// must supply genuine descriptor/native geometry, not authored BSP AABBs.
#[derive(Clone, Debug)]
pub struct GeometryProjection {
    pub hull_size: [f32; 3],
    pub hull_box_offset_z: f32,
    pub turret_top_position: [f32; 3],
    /// Scalar Python arithmetic, not a Vector3 component.
    pub turret_top_width: f64,
}

#[derive(Clone, Debug, PartialEq)]
pub struct UpdatedConfig {
    pub detailed: Value,
    pub configuration: Value,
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
