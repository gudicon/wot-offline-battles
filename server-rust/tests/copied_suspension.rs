use serde::Deserialize;
use wot_offline_server::{
    copied_suspension::Projection, physics::Parameters, vehicle_modes::DescriptorGeometry,
};

#[derive(Deserialize)]
struct Case {
    mass_kg: f64,
    geometry: DescriptorGeometry,
    result: Projection,
}
#[derive(Deserialize)]
struct Corpus {
    format: String,
    cases: Vec<Case>,
}

#[test]
fn existing_working_server_suspension_projection_matches() {
    let corpus: Corpus =
        serde_json::from_slice(include_bytes!("fixtures/copied-suspension-reference.json"))
            .unwrap();
    assert_eq!(corpus.format, "copied-server-suspension-v1");
    let parameters = Parameters::read(include_bytes!("fixtures/physics.json").as_slice()).unwrap();
    for case in corpus.cases {
        let actual = Projection::from_geometry(&parameters, case.mass_kg, &case.geometry).unwrap();
        let actual = serde_json::to_value(actual).unwrap();
        let expected = serde_json::to_value(case.result).unwrap();
        for (key, value) in actual.as_object().unwrap() {
            let flatten = |v: &serde_json::Value| -> Vec<f64> {
                v.as_array().map_or_else(
                    || vec![v.as_f64().unwrap()],
                    |a| a.iter().map(|v| v.as_f64().unwrap()).collect(),
                )
            };
            for (actual, expected) in flatten(value).into_iter().zip(flatten(&expected[key])) {
                assert!(
                    (actual - expected).abs() <= expected.abs().max(1.) * 1e-14,
                    "{key}: {actual} != {expected}"
                );
            }
        }
    }
}

#[test]
fn checked_in_ms1_profile_uses_working_server_parameters() {
    let profile: serde_json::Value =
        serde_json::from_slice(include_bytes!("fixtures/controlled-ms1-profile.json")).unwrap();
    let geometry: serde_json::Value = serde_json::from_slice(include_bytes!(
        "fixtures/ms1-loader-geometry-reference.json"
    ))
    .unwrap();
    let geometry: DescriptorGeometry =
        serde_json::from_value(geometry["cases"][0]["geometry"].clone()).unwrap();
    let parameters = Parameters::read(include_bytes!("fixtures/physics.json").as_slice()).unwrap();
    let projection = Projection::from_geometry(&parameters, 4759., &geometry).unwrap();
    for name in ["mode", "normal_mode"] {
        let configured = projection.configuration(&profile[name]).unwrap();
        assert_eq!(configured["chassis"], profile[name]["chassis"]);
        assert_eq!(
            profile[name]["bodyHeight"],
            serde_json::json!(projection.body_height)
        );
        assert_eq!(
            profile[name]["gravity"],
            serde_json::json!(9.81 * wot_offline_server::copied_suspension::GRAVITY_FACTOR)
        );
    }
}
