//! Original Rail callback around explicitly supplied runtime global reads.
use serde::Deserialize;
use wot_offline_server::solver::rail::{Rail, RailMaterial, select_material};
#[derive(Deserialize)]
struct Input {
    blend_start: f32,
    blend_end: f32,
    vehicle_scalar_31c: f32,
    vehicle_word_04: u32,
    vehicle_flag_20: bool,
    vehicle_flag_610: bool,
    projection_vector: [f32; 3],
    projection_axis: [f32; 3],
    owner_mode_44: f32,
    helper_factor_10: f32,
    control_bits: Vec<bool>,
    track_values: Vec<f32>,
    mapped_index: i32,
    material_id: u32,
    category: u32,
    materials: Vec<[[f32; 5]; 3]>,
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
fn material(values: [f32; 5]) -> RailMaterial {
    let [start, first, end, last, fixed] = values;
    RailMaterial {
        start,
        first,
        end,
        last,
        fixed,
    }
}
fn check(references: References) {
    assert_eq!(references.format, "wot-rail-reference-v1");
    assert!(!references.cases.is_empty());
    for (index, case) in references.cases.into_iter().enumerate() {
        let c = case.input;
        let records: Vec<_> = c.materials.into_iter().map(|r| r.map(material)).collect();
        let selected = if c.control_bits.iter().all(|&b| b) {
            Some(
                select_material(
                    &records,
                    if c.material_id > 255 {
                        -1
                    } else {
                        c.mapped_index
                    },
                    c.category,
                )
                .unwrap(),
            )
        } else {
            None
        };
        let helper = Rail {
            constraint: 0,
            blend_start: c.blend_start,
            blend_end: c.blend_end,
            vehicle_scalar_31c: c.vehicle_scalar_31c,
            vehicle_word_04: c.vehicle_word_04,
            vehicle_flag_20: c.vehicle_flag_20,
            vehicle_flag_610: c.vehicle_flag_610,
            projection_vector: c.projection_vector,
            projection_axis: c.projection_axis,
            owner_mode_44: c.owner_mode_44,
            helper_factor_10: c.helper_factor_10,
            material: selected,
            control_bits: c.control_bits,
            track_values: c.track_values,
        };
        let limits = helper.evaluate().unwrap();
        assert_eq!(
            [limits.lower.to_bits(), limits.upper.to_bits()],
            case.limit_bits,
            "Rail case {index}"
        );
    }
}
#[test]
#[ignore = "requires WOT_0922_RAIL_CORPUS from audit_native_rail_0922.py"]
fn native_rail() {
    let path = std::env::var_os("WOT_0922_RAIL_CORPUS").expect("set WOT_0922_RAIL_CORPUS");
    check(serde_json::from_reader(std::fs::File::open(path).unwrap()).unwrap());
}
#[test]
fn included_native_rail() {
    check(serde_json::from_slice(include_bytes!("fixtures/rail-golden.json")).unwrap());
}
