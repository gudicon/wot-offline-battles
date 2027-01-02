//! #1513 Engine mode reader 0xf7ecd0: loss curve, then scalar publications.
use crate::{
    motor::{MotorMode, PointCurve},
    solver::Error,
};
use serde_json::Value;

/// Mode +0 and +0xc immediates of the inline constructor at 0xf90bbb/0xf90bcf.
/// The only reader call (0xf90d25) receives that fresh object, and the loss
/// curve is rebuilt before the configured RPM/target values replace them.
pub const CONSTRUCTED_MINIMUM_SPEED: f32 = f32::from_bits(0x42517084);
pub const CONSTRUCTED_TARGET_SPEED: f32 = f32::from_bits(0x43517084);
/// Image word at 0x174d678 clamping the torque-curve argument in 0xf7ec00.
pub const CURVE_SPEED_MINIMUM: f32 = f32::from_bits(0x41fb53d2);

/// 0xf7ed31..0xf7eda8: clear, then append (minimum, a), (target, b) and
/// (target*3, b*6) in float32. The abscissae are the mode fields as they are
/// when the reader starts, not the values the same reader stores later.
pub fn loss_curve(minimum: f32, target: f32, loses: [f32; 2]) -> Result<PointCurve, Error> {
    let tail = [target * 3., loses[1] * 6.];
    let points = [[minimum, loses[0]], [target, loses[1]], tail];
    if !points.iter().flatten().all(|v| v.is_finite()) {
        return Err(Error::NonFiniteInput);
    }
    let mut curve = PointCurve { points: Vec::new() };
    for point in points {
        curve.append(point);
    }
    Ok(curve)
}

/// Complete output of one reader call on a freshly constructed mode object.
#[derive(Clone, Debug, PartialEq)]
pub struct EngineSettings {
    pub scalars: EngineScalars,
    pub losses: PointCurve,
}

impl EngineSettings {
    /// `engineLoses` must hold exactly two numbers (0xf7e3e0 rejects any other
    /// tuple size); each narrows to float32 before the curve arithmetic.
    pub fn read(engine: &Value) -> Result<Self, Error> {
        let loses = engine
            .get("engineLoses")
            .and_then(Value::as_array)
            .filter(|items| items.len() == 2)
            .ok_or(Error::MissingMaterial)?;
        let narrow = |item: &Value| -> Result<f32, Error> {
            let value = item.as_f64().ok_or(Error::MissingMaterial)?;
            let narrowed = value as f32;
            if value.is_finite() && narrowed.is_finite() {
                Ok(narrowed)
            } else {
                Err(Error::NonFiniteInput)
            }
        };
        let losses = loss_curve(
            CONSTRUCTED_MINIMUM_SPEED,
            CONSTRUCTED_TARGET_SPEED,
            [narrow(&loses[0])?, narrow(&loses[1])?],
        )?;
        Ok(Self {
            scalars: EngineScalars::read(engine)?,
            losses,
        })
    }

    /// Mode fields consumed by the motor kernels: +0x4c is the 0xf7edd8 copy
    /// of power and +0x18 the inertia. `MotorMode::idle_speed` is mode +8,
    /// which this reader stores from `startRPM` (0xf7ef8d); `idleRPM` is +4,
    /// the separate idle-throttle target read by 0xf7f220.
    pub fn motor_mode(&self) -> MotorMode {
        MotorMode {
            power: self.scalars.power,
            idle_speed: self.scalars.start_speed,
            inertia: self.scalars.inertia,
            losses: self.losses.clone(),
            curve_speed_minimum: CURVE_SPEED_MINIMUM,
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct EngineScalars {
    pub minimum_speed: f32,
    pub idle_speed: f32,
    pub start_speed: f32,
    pub targets: [f32; 3],
    pub inertia: f32,
    pub idle_choker: f32,
    pub rotation_choker: f32,
    pub lock_choker: f32,
    pub power: f32,
    pub join_ratio: f32,
}

/// Three-number reader 0xf83d20, narrowed item by item like `scalar`.
pub(crate) fn triple(owner: &Value, key: &str) -> Result<[f32; 3], Error> {
    let items = owner
        .get(key)
        .and_then(Value::as_array)
        .filter(|items| items.len() == 3)
        .ok_or(Error::MissingMaterial)?;
    let mut result = [0.; 3];
    for (slot, item) in result.iter_mut().zip(items) {
        let value = item.as_f64().ok_or(Error::MissingMaterial)?;
        *slot = value as f32;
        if !value.is_finite() || !slot.is_finite() {
            return Err(Error::NonFiniteInput);
        }
    }
    Ok(result)
}

/// Scalar reader 0xf7e600: a Python float returned on x87 and stored as float32.
pub(crate) fn scalar(engine: &Value, key: &str) -> Result<f32, Error> {
    let value = engine
        .get(key)
        .and_then(Value::as_f64)
        .ok_or(Error::MissingMaterial)?;
    let narrowed = value as f32;
    if value.is_finite() && narrowed.is_finite() {
        Ok(narrowed)
    } else {
        Err(Error::NonFiniteInput)
    }
}

impl EngineScalars {
    /// Input is the projected engine dictionary, not raw vehicle XML. Native
    /// RPM stores use FSTP float32 followed by MULSS with image word 0x3dd67750
    /// at 0x174bbe0; multiplying the original double changes legal results.
    pub fn read(engine: &Value) -> Result<Self, Error> {
        let speed = |key| -> Result<f32, Error> {
            let value = scalar(engine, key)? * f32::from_bits(0x3dd67750);
            if value.is_finite() {
                Ok(value)
            } else {
                Err(Error::NonFiniteInput)
            }
        };
        Ok(Self {
            minimum_speed: speed("smplMinRPM")?,
            idle_speed: speed("idleRPM")?,
            start_speed: speed("startRPM")?,
            targets: [
                scalar(engine, "engVelMax")?,
                scalar(engine, "engVelBkMax")?,
                scalar(engine, "engVelRot")?,
            ],
            inertia: scalar(engine, "engineInertia")?,
            idle_choker: scalar(engine, "idleChoker")?,
            rotation_choker: scalar(engine, "rotationChoker")?,
            lock_choker: scalar(engine, "rotationByLockChoker")?,
            power: scalar(engine, "smplEnginePower")?,
            join_ratio: scalar(engine, "smplEngJoinRatio")?,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    #[test]
    fn original_rpm_publications_match() {
        let check = |bytes: &[u8]| {
            let cases: Value = serde_json::from_slice(bytes).unwrap();
            for case in cases["cases"].as_array().unwrap() {
                let mut engine = json!({"engVelMax": 0., "engVelBkMax": 0., "engVelRot": 0.,
                    "engineInertia": 1., "idleChoker": 0., "rotationChoker": 0.,
                    "rotationByLockChoker": 0., "smplEnginePower": 1., "smplEngJoinRatio": 1.});
                for key in ["smplMinRPM", "idleRPM", "startRPM"] {
                    engine[key] = case["input"].clone();
                }
                let result = EngineScalars::read(&engine).unwrap();
                for (actual, expected) in
                    [result.minimum_speed, result.idle_speed, result.start_speed]
                        .into_iter()
                        .zip(case["result_bits"].as_array().unwrap())
                {
                    assert_eq!(u64::from(actual.to_bits()), expected.as_u64().unwrap());
                }
            }
        };
        check(include_bytes!(
            "../tests/fixtures/engine-settings-golden.json"
        ));
        if let Some(path) = std::env::var_os("WOT_ENGINE_SETTINGS_CORPUS") {
            check(&std::fs::read(path).unwrap());
        }
    }
    #[test]
    fn original_loss_curve_construction_matches() {
        let check = |bytes: &[u8]| {
            let corpus: Value = serde_json::from_slice(bytes).unwrap();
            let word = |value: &Value| f32::from_bits(value.as_u64().unwrap() as u32);
            assert_eq!(
                word(&corpus["constructed_minimum_bits"]).to_bits(),
                CONSTRUCTED_MINIMUM_SPEED.to_bits()
            );
            assert_eq!(
                word(&corpus["constructed_target_bits"]).to_bits(),
                CONSTRUCTED_TARGET_SPEED.to_bits()
            );
            assert_eq!(
                word(&corpus["curve_speed_minimum_bits"]).to_bits(),
                CURVE_SPEED_MINIMUM.to_bits()
            );
            for case in corpus["loss_cases"].as_array().unwrap() {
                let input: Vec<f32> = case["input_bits"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .map(word)
                    .collect();
                let curve = loss_curve(input[0], input[1], [input[2], input[3]]).unwrap();
                let actual: Vec<u64> = curve
                    .points
                    .iter()
                    .flatten()
                    .map(|v| u64::from(v.to_bits()))
                    .collect();
                let expected: Vec<u64> = case["point_bits"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .map(|v| v.as_u64().unwrap())
                    .collect();
                assert_eq!(actual, expected, "{case}");
            }
        };
        check(include_bytes!(
            "../tests/fixtures/engine-settings-golden.json"
        ));
        if let Some(path) = std::env::var_os("WOT_ENGINE_SETTINGS_CORPUS") {
            check(&std::fs::read(path).unwrap());
        }
    }
    #[test]
    fn reader_uses_constructor_abscissae_and_feeds_the_motor_mode() {
        let mut engine = json!({"smplMinRPM": 150., "idleRPM": 800., "startRPM": 1000.,
            "engVelMax": 12., "engVelBkMax": 4., "engVelRot": 3.,
            "engineInertia": 0.02, "idleChoker": 0.2, "rotationChoker": 1.,
            "rotationByLockChoker": 0.3, "smplEnginePower": 800., "smplEngJoinRatio": 0.05,
            "engineLoses": [0.5, 0.8]});
        let settings = EngineSettings::read(&engine).unwrap();
        assert_eq!(
            settings.losses.points,
            [
                [CONSTRUCTED_MINIMUM_SPEED, 0.5],
                [CONSTRUCTED_TARGET_SPEED, 0.8],
                [CONSTRUCTED_TARGET_SPEED * 3., 0.8_f32 * 6.]
            ]
        );
        let mode = settings.motor_mode();
        assert_eq!(mode.power, 800.);
        assert_eq!(mode.idle_speed, settings.scalars.start_speed);
        assert_ne!(mode.idle_speed, settings.scalars.idle_speed);
        assert_eq!(mode.inertia, 0.02);
        assert_eq!(mode.losses.sample(CONSTRUCTED_TARGET_SPEED), Ok(0.8));
        for bad in [
            json!([0.5]),
            json!([0.5, 0.8, 1.]),
            json!(0.5),
            json!([0.5, "x"]),
        ] {
            engine["engineLoses"] = bad;
            assert_eq!(EngineSettings::read(&engine), Err(Error::MissingMaterial));
        }
        engine["engineLoses"] = json!([0.5, 1e100]);
        assert_eq!(EngineSettings::read(&engine), Err(Error::NonFiniteInput));
        engine.as_object_mut().unwrap().remove("engineLoses");
        assert_eq!(EngineSettings::read(&engine), Err(Error::MissingMaterial));
    }
    #[test]
    fn complete_projected_engine_is_required_without_defaults() {
        let engine = json!({"smplMinRPM": 150., "idleRPM": 800., "startRPM": 1000.,
            "engVelMax": 12., "engVelBkMax": 4., "engVelRot": 3.,
            "engineInertia": 0.02, "idleChoker": 0.2, "rotationChoker": 1.,
            "rotationByLockChoker": 0.3, "smplEnginePower": 800., "smplEngJoinRatio": 0.05});
        let settings = EngineScalars::read(&engine).unwrap();
        assert_eq!(settings.targets, [12., 4., 3.]);
        for key in engine.as_object().unwrap().keys() {
            let mut missing = engine.clone();
            missing.as_object_mut().unwrap().remove(key);
            assert_eq!(EngineScalars::read(&missing), Err(Error::MissingMaterial));
            missing[key] = json!(1e100);
            assert_eq!(EngineScalars::read(&missing), Err(Error::NonFiniteInput));
        }
    }
}
