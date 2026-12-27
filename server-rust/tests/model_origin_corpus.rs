//! Original configurePhysics constructor arguments and native origin negation.
use serde::Deserialize;
use serde_json::Value;
use wot_offline_server::model_origin;

#[derive(Deserialize)]
struct Case {
    normal: Value,
    selected: Value,
    model_origin_bits: [u32; 3],
}

#[derive(Deserialize)]
struct References {
    format: String,
    cases: Vec<Case>,
}

fn check(references: References) {
    assert_eq!(references.format, "wot-model-origin-v1");
    assert!(!references.cases.is_empty());
    for (index, case) in references.cases.into_iter().enumerate() {
        let result = model_origin::from_configured_modes(&case.normal, &case.selected).unwrap();
        assert_eq!(
            result.map(f32::to_bits),
            case.model_origin_bits,
            "case {index}"
        );
    }
}

#[test]
fn included_configured_model_origins() {
    check(serde_json::from_slice(include_bytes!("fixtures/model-origin-native.json")).unwrap());
}

#[test]
#[ignore = "requires WOT_0922_MODEL_ORIGIN_CORPUS from audit_native_model_origin_0922.py"]
fn original_configured_model_origins() {
    let path = std::env::var_os("WOT_0922_MODEL_ORIGIN_CORPUS").unwrap();
    check(serde_json::from_reader(std::fs::File::open(path).unwrap()).unwrap());
}
