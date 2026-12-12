//! Original scalar Python helpers, not native rigid-body runtime acceptance.
use serde::Deserialize;
use std::fs::File;
use wot_offline_server::physics::Parameters;

#[derive(Deserialize)]
struct Case {
    mass_kg: f64,
    length: f64,
    clearance: f64,
    compression: f64,
    track_length: f64,
    hard_ratio: f64,
}
#[derive(Deserialize)]
struct References {
    format: String,
    cases: Vec<Case>,
}

#[test]
#[ignore = "requires WOT_0922_PHYSICS_CORPUS with physics.json and physics-references.json"]
fn local_client_scalar_physics_helpers() {
    let root = std::path::PathBuf::from(
        std::env::var_os("WOT_0922_PHYSICS_CORPUS").expect("set WOT_0922_PHYSICS_CORPUS"),
    );
    let parameters = Parameters::read(File::open(root.join("physics.json")).unwrap()).unwrap();
    assert_eq!(parameters.default_tank().as_object().unwrap().len(), 43);
    let references: References =
        serde_json::from_reader(File::open(root.join("physics-references.json")).unwrap()).unwrap();
    assert_eq!(references.format, "wot-physics-helper-reference-v1");
    assert!(!references.cases.is_empty());
    for case in &references.cases {
        let result = parameters
            .scalar_layout(case.mass_kg, case.clearance, case.length)
            .unwrap();
        assert_eq!(result.compression, case.compression);
        assert_eq!(result.track_length, case.track_length);
        assert_eq!(result.hard_ratio, case.hard_ratio);
    }
    eprintln!(
        "Validated {} original #1513 scalar-helper cases",
        references.cases.len()
    );
}
