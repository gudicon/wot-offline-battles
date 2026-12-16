//! Scalar portion of #1513 Engine mode reader 0xf7ecd0.
//! Loss-curve construction precedes these writes and remains a separate owner.
use crate::solver::Error;
use serde_json::Value;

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

fn scalar(engine: &Value, key: &str) -> Result<f32, Error> {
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
