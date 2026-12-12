//! Optional mass-composition audit, not native dynamics or field-reader parity.
use serde::Deserialize;
use std::fs::File;
use wot_offline_server::vehicle::{Catalogue, Selection};

#[derive(Deserialize)]
struct Case {
    selection: Selection,
    mass_kg: f64,
    max_load_kg: f64,
}
#[derive(Deserialize)]
struct References {
    format: String,
    cases: Vec<Case>,
}

#[test]
#[ignore = "requires WOT_0922_VEHICLE_CORPUS with vehicles.json and vehicle-mass-references.json"]
fn local_client_bare_mass_composer_corpus() {
    let root = std::path::PathBuf::from(
        std::env::var_os("WOT_0922_VEHICLE_CORPUS").expect("set WOT_0922_VEHICLE_CORPUS"),
    );
    let catalogue = Catalogue::read(File::open(root.join("vehicles.json")).unwrap()).unwrap();
    let references: References =
        serde_json::from_reader(File::open(root.join("vehicle-mass-references.json")).unwrap())
            .unwrap();
    assert_eq!(references.format, "wot-bare-mass-reference-v1");
    assert!(!references.cases.is_empty());
    let mut covered = std::collections::BTreeSet::new();
    for case in &references.cases {
        let drive = catalogue.resolve(&case.selection).unwrap();
        let projection = catalogue.resolve_client_physics(&case.selection).unwrap();
        assert!(projection.smpl_engine_power.is_finite());
        assert!(!projection.ground_rolling_friction.is_empty());
        assert_eq!(drive.mass_kg, case.mass_kg, "{:?}", case.selection);
        assert_eq!(drive.max_load_kg, case.max_load_kg);
        covered.insert(&case.selection.vehicle);
    }
    assert_eq!(covered.len(), catalogue.available_len());
    eprintln!(
        "Validated {} selections across {} vehicle definitions against the #1513 mass composer",
        references.cases.len(),
        covered.len()
    );
}
