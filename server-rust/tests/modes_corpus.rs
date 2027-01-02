//! Exact CPython 2.7 mode copying/merging, not native settings-reader parity.
use serde::Deserialize;
use serde_json::Value;
use wot_offline_server::modes::build_configurations;
#[derive(Deserialize)]
struct Case {
    input: Value,
    result: Value,
    failed: bool,
}
#[derive(Deserialize)]
struct References {
    format: String,
    cases: Vec<Case>,
}
fn check(references: References) {
    assert_eq!(references.format, "wot-mode-assembly-reference-v1");
    assert!(!references.cases.is_empty());
    for (index, case) in references.cases.into_iter().enumerate() {
        let original = case.input.clone();
        let result = build_configurations(&case.input);
        assert_eq!(case.input, original, "input mutation {index}");
        if case.failed {
            assert!(result.is_err(), "expected failure {index}");
        } else {
            assert_eq!(result.unwrap(), case.result, "mode assembly {index}");
        }
    }
}
#[test]
#[ignore = "requires WOT_0922_MODES_CORPUS from audit_mode_assembly_0922.py"]
fn original_mode_assembly() {
    let path = std::env::var_os("WOT_0922_MODES_CORPUS").expect("set WOT_0922_MODES_CORPUS");
    check(serde_json::from_reader(std::fs::File::open(path).unwrap()).unwrap());
}
#[test]
fn included_original_mode_assembly() {
    check(serde_json::from_slice(include_bytes!("fixtures/modes-golden.json")).unwrap());
}
