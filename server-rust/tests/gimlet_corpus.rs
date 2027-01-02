//! Original #1513 Gimlet callback, using the audited PC53 projection profile.
use serde::Deserialize;
use wot_offline_server::solver::gimlet::Gimlet;
#[derive(Deserialize)]
struct Input {
    bound: bool,
    coefficients: [f32; 13],
    vehicle_flags: [bool; 5],
    vehicle_word_04: u32,
    vehicle_scalar_08: f32,
    projection_vector: [f32; 3],
    projection_axis: [f32; 3],
    owner_mode_3c: f32,
    chassis_flag_111: bool,
    chassis_scalar_118: f32,
    chassis_mode_1cc: f32,
    chassis_mode_1bc: f32,
    loads: Vec<f32>,
    track_factors: Vec<f32>,
    control_bits: Vec<bool>,
}
#[derive(Deserialize)]
struct Case {
    input: Input,
    limit_bits: [u32; 2],
}
#[derive(Deserialize)]
struct References {
    format: String,
    cases: Vec<Case>,
}
fn check(references: References) {
    assert_eq!(references.format, "wot-gimlet-reference-v1");
    assert!(!references.cases.is_empty());
    for (index, case) in references.cases.into_iter().enumerate() {
        let c = case.input;
        let helper = Gimlet {
            constraint: if c.bound { Some(0) } else { None },
            coefficients: c.coefficients,
            vehicle_flags: c.vehicle_flags,
            vehicle_word_04: c.vehicle_word_04,
            vehicle_scalar_08: c.vehicle_scalar_08,
            projection_vector: c.projection_vector,
            projection_axis: c.projection_axis,
            owner_mode_3c: c.owner_mode_3c,
            chassis_flag_111: c.chassis_flag_111,
            chassis_scalar_118: c.chassis_scalar_118,
            chassis_mode_1cc: c.chassis_mode_1cc,
            chassis_mode_1bc: c.chassis_mode_1bc,
            track_factors: c.track_factors,
            control_bits: c.control_bits,
        };
        let limits = helper
            .evaluate(&c.loads)
            .unwrap()
            .map_or([-17., 19.], |v| [v.lower, v.upper]);
        assert_eq!(
            limits.map(f32::to_bits),
            case.limit_bits,
            "Gimlet case {index}"
        );
    }
}
#[test]
#[ignore = "requires WOT_0922_GIMLET_CORPUS from audit_native_gimlet_0922.py"]
fn native_gimlet() {
    let path = std::env::var_os("WOT_0922_GIMLET_CORPUS").expect("set WOT_0922_GIMLET_CORPUS");
    check(serde_json::from_reader(std::fs::File::open(path).unwrap()).unwrap());
}
#[test]
fn included_native_gimlet() {
    check(serde_json::from_slice(include_bytes!("fixtures/gimlet-golden.json")).unwrap());
}
