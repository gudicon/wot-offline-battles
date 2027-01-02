use serde_json::{Value, json};
use wot_offline_server::{
    selected_chassis::{LOAD_DIVISOR, Settings},
    solver::Error,
};

fn check(corpus: Value) {
    assert_eq!(corpus["format"], "wot-selected-chassis-v1");
    for (index, case) in corpus["cases"].as_array().unwrap().iter().enumerate() {
        let input = &case["input"];
        let mode = json!({"gravity":input["gravity"],"fullMass":input["fullMass"],"chassis":{
            "wheelDryFrictionFactor":input["wheelDryFrictionFactor"],
            "wheelSinkageResistFactor":input["wheelSinkageResistFactor"]}});
        let settings = Settings::read(&mode).unwrap();
        let expected: [u32; 5] = serde_json::from_value(case["field_bits"].clone()).unwrap();
        assert_eq!(
            [
                settings.gravity.to_bits(),
                settings.full_mass.to_bits(),
                settings.impulse_gain.to_bits(),
                settings.load_gain.to_bits(),
                LOAD_DIVISOR
            ],
            expected,
            "reader {index}"
        );
        let forces = settings
            .gravity_forces(
                input["core_mass"].as_f64().unwrap() as f32,
                serde_json::from_value(input["wheel_masses"].clone()).unwrap(),
            )
            .unwrap();
        let expected: Vec<[u32; 3]> = serde_json::from_value(case["force_bits"].clone()).unwrap();
        let actual: Vec<_> = forces[..11].iter().map(|v| v.map(f32::to_bits)).collect();
        assert_eq!(actual, expected, "forces {index}");
        assert_eq!(forces.len(), 13);
        assert_eq!(forces[11..], [[0.; 3]; 2]);
    }
}

#[test]
fn included_selected_fields_and_gravity_match_original_instructions() {
    check(serde_json::from_slice(include_bytes!("fixtures/selected-chassis-golden.json")).unwrap());
}

#[test]
fn missing_and_overflowing_selected_fields_are_explicit_errors() {
    let mode = json!({"gravity":9.81,"fullMass":10.,"chassis":{
        "wheelDryFrictionFactor":0.5,"wheelSinkageResistFactor":0.1}});
    for (owner, key) in [
        (None, "gravity"),
        (None, "fullMass"),
        (Some("chassis"), "wheelDryFrictionFactor"),
        (Some("chassis"), "wheelSinkageResistFactor"),
    ] {
        let mut missing = mode.clone();
        let target = match owner {
            None => &mut missing,
            Some(owner) => &mut missing[owner],
        };
        target.as_object_mut().unwrap().remove(key);
        assert_eq!(Settings::read(&missing), Err(Error::MissingMaterial));
    }
    let mut overflowing = mode;
    overflowing["gravity"] = json!(1e100);
    assert_eq!(Settings::read(&overflowing), Err(Error::NonFiniteInput));
    overflowing["gravity"] = json!(f32::MAX as f64);
    assert_eq!(
        Settings::read(&overflowing)
            .unwrap()
            .gravity_forces(100., [1.; 10]),
        Err(Error::UndefinedResult)
    );
}

#[test]
#[ignore = "requires WOT_0922_SELECTED_CHASSIS_CORPUS from original reader/gravity audit"]
fn full_selected_fields_and_gravity_match_original_instructions() {
    let path = std::env::var_os("WOT_0922_SELECTED_CHASSIS_CORPUS").unwrap();
    check(serde_json::from_reader(std::fs::File::open(path).unwrap()).unwrap());
}
