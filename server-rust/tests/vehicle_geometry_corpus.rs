//! Real resource coverage and mounted-module composition, not native bbox parity.
use serde::Deserialize;
use std::fs::File;
use wot_offline_server::{
    physics::Parameters,
    vehicle::{Catalogue, Selection},
    vehicle_geometry::GeometryCatalogue,
};
#[derive(Deserialize)]
struct Case {
    selection: Selection,
    mass_kg: f64,
}
#[derive(Deserialize)]
struct References {
    cases: Vec<Case>,
}

#[test]
#[ignore = "requires WOT_0922_VEHICLE_CORPUS with vehicle geometry, physics and mass references"]
fn local_client_chassis_geometry_coverage() {
    let root = std::path::PathBuf::from(
        std::env::var_os("WOT_0922_VEHICLE_CORPUS").expect("set WOT_0922_VEHICLE_CORPUS"),
    );
    let catalogue = Catalogue::read(File::open(root.join("vehicles.json")).unwrap()).unwrap();
    let geometry =
        GeometryCatalogue::read(File::open(root.join("vehicle-geometry.json")).unwrap()).unwrap();
    let parameters = Parameters::read(File::open(root.join("physics.json")).unwrap()).unwrap();
    let references: References =
        serde_json::from_reader(File::open(root.join("vehicle-mass-references.json")).unwrap())
            .unwrap();
    assert!(!references.cases.is_empty());
    let mut ready = 0;
    let mut unavailable = 0;
    let mut seen = std::collections::BTreeSet::new();
    for case in &references.cases {
        seen.insert(&case.selection.vehicle);
        match geometry.resolve(&catalogue, &case.selection) {
            Ok(resolved) => {
                assert_eq!(resolved.mass_kg, case.mass_kg);
                let layout = parameters
                    .geometry(resolved.mass_kg, resolved.input)
                    .unwrap();
                assert!(layout.spring_length > 0. && layout.track_length > 0.);
                ready += 1;
            }
            Err(reason) => {
                assert!(
                    matches!(
                        reason,
                        "vehicle_geometry_unavailable"
                            | "hull_geometry_unavailable"
                            | "chassis_geometry_unavailable"
                    ),
                    "{reason}"
                );
                unavailable += 1;
            }
        }
    }
    assert_eq!(seen.len(), catalogue.available_len());
    assert!(ready > 0 && unavailable > 0);
    eprintln!(
        "Resolved {ready} mounted BSP geometry cases; contained {unavailable} unavailable cases across {} definitions",
        seen.len()
    );
}
