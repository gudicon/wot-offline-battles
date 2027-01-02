//! Vehicle-owned hull-aiming descriptors, audited against the original reader.
use serde_json::Value;
use wot_offline_server::vehicle_modes::{Error, ModeDescriptor};

fn check(resource: Value) {
    for case in resource["cases"].as_array().unwrap() {
        let vehicle = case["vehicle"].as_str().unwrap();
        let bytes = serde_json::to_vec(case).unwrap();
        let descriptor =
            ModeDescriptor::from_hull_aiming_resource(vehicle, 4759., false, bytes.as_slice())
                .unwrap();
        assert_eq!(descriptor.hull_aiming, case["hull_aiming"]);
        assert_eq!(descriptor.vehicle_name, vehicle);
        assert_eq!(descriptor.weight_kg, 4759.);
        assert!(!descriptor.has_siege_mode);
        assert!(
            ModeDescriptor::from_hull_aiming_resource(
                "other:vehicle",
                4759.,
                false,
                bytes.as_slice()
            )
            .is_err()
        );
    }
}

#[test]
fn descriptors_match_installed_ms1_and_all_hull_aiming_vehicle_types() {
    check(serde_json::from_slice(include_bytes!("fixtures/hull-aiming-descriptors.json")).unwrap());
}

#[test]
fn resource_import_rejects_missing_fields_wrong_build_and_invalid_units() {
    let good: Value =
        serde_json::from_slice(include_bytes!("fixtures/ms1-hull-aiming.json")).unwrap();
    for (key, value) in [
        ("format", Value::from("unknown")),
        ("client_build", Value::from("unknown")),
    ] {
        let mut bad = good.clone();
        bad[key] = value;
        assert!(
            ModeDescriptor::from_hull_aiming_resource(
                "ussr:R11_MS-1",
                4759.,
                false,
                serde_json::to_vec(&bad).unwrap().as_slice()
            )
            .is_err()
        );
    }
    let mut bad = good.clone();
    bad["hull_aiming"]["pitch"]
        .as_object_mut()
        .unwrap()
        .remove("isAvailable");
    assert!(
        ModeDescriptor::from_hull_aiming_resource(
            "ussr:R11_MS-1",
            4759.,
            false,
            serde_json::to_vec(&bad).unwrap().as_slice()
        )
        .is_err()
    );
    let mut bad = good.clone();
    bad["hull_aiming"]["pitch"]["wheelsCorrectionSpeed"] = Value::from(-1.);
    assert!(matches!(
        ModeDescriptor::from_hull_aiming_resource(
            "ussr:R11_MS-1",
            4759.,
            false,
            serde_json::to_vec(&bad).unwrap().as_slice()
        ),
        Err(Error::InvalidNumber)
    ));
    assert!(matches!(
        ModeDescriptor::from_hull_aiming_resource(
            "ussr:R11_MS-1",
            f64::INFINITY,
            false,
            serde_json::to_vec(&good).unwrap().as_slice()
        ),
        Err(Error::InvalidNumber)
    ));
}

#[test]
#[ignore = "requires WOT_0922_HULL_AIMING_CORPUS audited from installed vehicle definitions"]
fn full_installed_descriptor_corpus() {
    let path = std::env::var_os("WOT_0922_HULL_AIMING_CORPUS").unwrap();
    check(serde_json::from_reader(std::fs::File::open(path).unwrap()).unwrap());
}
