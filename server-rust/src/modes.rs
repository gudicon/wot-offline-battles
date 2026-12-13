//! JSON-shaped mode expansion from #1513 physics_shared.__buildConfigurations.
//! Descriptor/module/material assembly and configurePhysicsMode arithmetic are
//! separate producers; these functions do not supply missing physics settings.
use serde_json::{Map, Value};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Error {
    InvalidConfiguration,
    MissingVehicleType,
}

/// Match __deepUpdate's mapping recursion, including its empty-map behavior.
/// A mapping patch over a scalar is an error only when it has entries; an empty
/// mapping returns the scalar unchanged. Arrays and scalars replace as values.
fn deep_update(original: &mut Value, patch: &Value) -> Result<(), Error> {
    let patch = patch.as_object().ok_or(Error::InvalidConfiguration)?;
    if patch.is_empty() {
        return Ok(());
    }
    let original = original
        .as_object_mut()
        .ok_or(Error::InvalidConfiguration)?;
    for (key, value) in patch {
        if value.is_object() {
            let destination = original
                .entry(key.clone())
                .or_insert_with(|| Value::Object(Map::new()));
            deep_update(destination, value)?;
        } else {
            original.insert(key.clone(), value.clone());
        }
    }
    Ok(())
}

/// Expand independent mode copies with the exact reviewed normal/override shape.
/// The input is never changed, including after a nested type conflict. Non-normal
/// modes retain the original `modes` dictionary inside their copies as native
/// Python does; no cleanup or inferred defaults are applied.
pub fn build_configurations(configuration: &Value) -> Result<Value, Error> {
    let object = configuration
        .as_object()
        .ok_or(Error::InvalidConfiguration)?;
    let vehicle_type = object
        .get("vehicleType")
        .ok_or(Error::MissingVehicleType)?
        .clone();
    let mut normal = configuration.clone();
    let mut modes = Map::new();
    modes.insert("normal".into(), normal.clone());
    if let Some(overrides) = object.get("modes").filter(|v| !v.is_null()) {
        let overrides = overrides.as_object().ok_or(Error::InvalidConfiguration)?;
        normal.as_object_mut().unwrap().remove("modes");
        modes.insert("normal".into(), normal);
        for (name, patch) in overrides {
            let mut modified = configuration.clone();
            deep_update(&mut modified, patch)?;
            modes.insert(name.clone(), modified);
        }
    }
    Ok(serde_json::json!({"vehicleType":vehicle_type,"modes":modes}))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    #[test]
    fn modes_are_independent_and_preserve_the_original_python_shape() {
        let input = json!({"vehicleType":7,"engine":{"power":3},"array":[1,2],
            "modes":{"siege":{"engine":{"power":5},"array":[9]},"fast":{"engine":{"rate":2}}}});
        let original = input.clone();
        let result = build_configurations(&input).unwrap();
        assert_eq!(input, original);
        assert!(result["modes"]["normal"].get("modes").is_none());
        assert_eq!(result["modes"]["siege"]["modes"], input["modes"]);
        assert_eq!(
            result["modes"]["fast"]["engine"],
            json!({"power":3,"rate":2})
        );
        assert_eq!(result["modes"]["siege"]["array"], json!([9]));
        assert_eq!(result["modes"]["normal"]["engine"]["power"], 3);
    }
    #[test]
    fn null_modes_and_normal_override_follow_the_native_branch() {
        assert_eq!(
            build_configurations(&json!({"vehicleType":1,"modes":null})).unwrap()["modes"]["normal"]
                ["modes"],
            Value::Null
        );
        let result =
            build_configurations(&json!({"vehicleType":1,"x":1,"modes":{"normal":{"x":2}}}))
                .unwrap();
        assert_eq!(result["modes"]["normal"]["x"], 2);
        assert!(result["modes"]["normal"].get("modes").is_some());
    }
    #[test]
    fn a_nested_conflict_fails_without_changing_the_input() {
        let input = json!({"vehicleType":1,"engine":3,"modes":{"siege":{"engine":{"power":5}}}});
        let original = input.clone();
        assert_eq!(
            build_configurations(&input),
            Err(Error::InvalidConfiguration)
        );
        assert_eq!(input, original);
        let empty = json!({"vehicleType":1,"engine":3,"modes":{"siege":{"engine":{}}}});
        assert_eq!(
            build_configurations(&empty).unwrap()["modes"]["siege"]["engine"],
            3
        );
    }
}
