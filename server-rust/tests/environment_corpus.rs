//! Optional local audit against emulated #1513 point-height/point-hole kernels.
//! This does not establish complete native collision traversal or vehicle physics parity.
use serde::Deserialize;
use std::collections::BTreeMap;
use std::fs::File;
use wot_offline_server::environment::Environment;

#[derive(Deserialize)]
struct Case {
    map: String,
    x: f64,
    z: f64,
    height: Option<f64>,
    height_bits: Option<u32>,
    status: String,
    water_surface: Option<f64>,
    water_depth: Option<f64>,
}

#[derive(Deserialize)]
struct References {
    format: String,
    cases: Vec<Case>,
}

fn close(actual: Option<f64>, expected: Option<f64>, case: &Case) {
    match (actual, expected) {
        (Some(a), Some(b)) => assert!(
            (a - b).abs() < 1e-8,
            "{} ({},{}): {a} != {b}",
            case.map,
            case.x,
            case.z
        ),
        _ => assert_eq!(actual, expected, "{} ({},{})", case.map, case.x, case.z),
    }
}

#[test]
#[ignore = "requires WOT_0922_ENVIRONMENT_CORPUS with audit_native_terrain_0922.py references"]
fn local_client_environment_corpus() {
    let root = std::path::PathBuf::from(
        std::env::var_os("WOT_0922_ENVIRONMENT_CORPUS").expect("set WOT_0922_ENVIRONMENT_CORPUS"),
    );
    let references: References =
        serde_json::from_reader(File::open(root.join("references.json")).unwrap()).unwrap();
    assert!(!references.cases.is_empty());
    assert_eq!(
        references.format, "wot-native-terrain-reference-v1",
        "regenerate native reference queries"
    );
    let mut environments = BTreeMap::new();
    for case in &references.cases {
        if !environments.contains_key(&case.map) {
            let environment =
                Environment::read(File::open(root.join(format!("{}.json", case.map))).unwrap())
                    .unwrap();
            assert_eq!(environment.identity().map, case.map);
            environments.insert(case.map.clone(), environment);
        }
        let sample = environments[&case.map].query(case.x, case.z).unwrap();
        assert_eq!(
            sample.status, case.status,
            "{} ({},{})",
            case.map, case.x, case.z
        );
        assert_eq!(
            sample.terrain.as_ref().map(|v| (v.height as f32).to_bits()),
            case.height_bits,
            "native height bits: {} ({},{})",
            case.map,
            case.x,
            case.z
        );
        close(sample.terrain.map(|v| v.height), case.height, case);
        close(sample.water_surface, case.water_surface, case);
        close(sample.water_depth, case.water_depth, case);
    }
    println!(
        "Validated {} emulated #1513 kernel queries across {} maps",
        references.cases.len(),
        environments.len()
    );
}
