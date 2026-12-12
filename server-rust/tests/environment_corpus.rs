//! Optional local interoperability audit against exported #1513 data and Python reference queries.
//! These references prove the resource/sampling contract, not native physics parity.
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
    status: String,
    water_surface: Option<f64>,
    water_depth: Option<f64>,
}

#[derive(Deserialize)]
struct References {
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
#[ignore = "requires WOT_0922_ENVIRONMENT_CORPUS exported with bake_environment_0922.py --all"]
fn local_client_environment_corpus() {
    let root = std::path::PathBuf::from(
        std::env::var_os("WOT_0922_ENVIRONMENT_CORPUS").expect("set WOT_0922_ENVIRONMENT_CORPUS"),
    );
    let references: References =
        serde_json::from_reader(File::open(root.join("references.json")).unwrap()).unwrap();
    assert!(!references.cases.is_empty());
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
        close(sample.terrain.map(|v| v.height), case.height, case);
        close(sample.water_surface, case.water_surface, case);
        close(sample.water_depth, case.water_depth, case);
    }
    println!(
        "Validated {} Python reference queries across {} maps",
        references.cases.len(),
        environments.len()
    );
}
