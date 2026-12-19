use serde::Deserialize;
use serde_json::Value;
use wot_offline_server::vehicle_modes::{self, SelectedModules, SiegeModules};

#[derive(Deserialize)]
struct Modules {
    base: Value,
    detailed: Value,
    engine: String,
    chassis: String,
}

#[derive(Deserialize)]
struct Input {
    default_configuration: Value,
    current_detailed: Value,
    normal: Modules,
    siege: Modules,
    has_siege_mode: bool,
    material_map: Value,
}

#[derive(Deserialize)]
struct Case {
    input: Input,
    result: Value,
}

#[derive(Deserialize)]
struct References {
    format: String,
    cases: Vec<Case>,
}

fn check(references: References) {
    assert_eq!(references.format, "wot-selected-mode-assembly-v1");
    assert!(!references.cases.is_empty());
    for (i, case) in references.cases.into_iter().enumerate() {
        let input = case.input;
        let normal = SelectedModules {
            base: &input.normal.base,
            detailed: &input.normal.detailed,
            engine: &input.normal.engine,
            chassis: &input.normal.chassis,
        };
        let siege = SiegeModules {
            detailed: &input.siege.detailed,
            engine: &input.siege.engine,
            chassis: &input.siege.chassis,
        };
        let result = vehicle_modes::assemble_configuration(
            &input.default_configuration,
            &input.current_detailed,
            &normal,
            Some(&siege),
            input.has_siege_mode,
            &input.material_map,
        )
        .unwrap();
        assert_eq!(
            serde_json::json!({
                "configuration": result.configuration,
                "normal_detailed": result.normal_detailed,
                "siege_detailed": result.siege_detailed,
            }),
            case.result,
            "selected-mode prefix {i}"
        );
        if input.has_siege_mode && input.normal.base.as_object().is_some_and(|v| !v.is_empty()) {
            assert_eq!(
                vehicle_modes::assemble_configuration(
                    &input.default_configuration,
                    &input.current_detailed,
                    &normal,
                    None,
                    true,
                    &input.material_map,
                )
                .unwrap_err(),
                vehicle_modes::Error::InvalidConfiguration
            );
        }
    }
}

#[test]
fn selected_modules_match_original_configure_prefix() {
    check(
        serde_json::from_slice(include_bytes!(
            "fixtures/selected-mode-assembly-reference.json"
        ))
        .unwrap(),
    );
}

#[test]
#[ignore = "requires WOT_0922_SELECTED_MODE_CORPUS from audit_selected_modes_0922.py"]
fn pinned_selected_modules_match_original_configure_prefix() {
    let path = std::env::var_os("WOT_0922_SELECTED_MODE_CORPUS")
        .expect("set WOT_0922_SELECTED_MODE_CORPUS");
    check(serde_json::from_reader(std::fs::File::open(path).unwrap()).unwrap());
}
