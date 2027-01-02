//! Selected geometry publication, independent of wheel layout arithmetic.
use serde::Deserialize;
use serde_json::json;
use wot_offline_server::wheel_layout::SelectedGeometry;

#[derive(Deserialize)]
struct Case {
    hull_size: [f64; 3],
    vertical_offset: f64,
    output_bits: [u32; 3],
}
#[derive(Deserialize)]
struct References {
    format: String,
    cases: Vec<Case>,
}
fn check(references: References) {
    assert_eq!(references.format, "wot-selected-wheel-setup-v1");
    assert!(!references.cases.is_empty());
    for case in references.cases {
        let mode = json!({"hullSize": case.hull_size, "hullCOMShiftY": case.vertical_offset});
        let geometry = SelectedGeometry::read(&mode).unwrap();
        assert_eq!(
            [
                geometry.dimensions[0],
                geometry.dimensions[1],
                geometry.vertical_offset
            ]
            .map(f32::to_bits),
            case.output_bits
        );
        for key in ["hullSize", "hullCOMShiftY"] {
            let mut missing = mode.clone();
            missing.as_object_mut().unwrap().remove(key);
            assert!(SelectedGeometry::read(&missing).is_err());
        }
    }
}
#[test]
fn included_selected_geometry_publication() {
    check(serde_json::from_slice(include_bytes!("fixtures/wheel-setup-golden.json")).unwrap());
}
#[test]
#[ignore = "requires WOT_0922_WHEEL_SETUP_CORPUS from audit_native_wheel_setup_0922.py"]
fn original_selected_geometry_publication() {
    let path = std::env::var_os("WOT_0922_WHEEL_SETUP_CORPUS").unwrap();
    check(serde_json::from_reader(std::fs::File::open(path).unwrap()).unwrap());
}
