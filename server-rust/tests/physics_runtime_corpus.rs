use serde::Deserialize;
use serde_json::Value;
use wot_offline_server::physics_runtime::{Error, Override, RuntimeParameters};

#[derive(Deserialize)]
struct Groups {
    groups: Vec<Vec<u32>>,
    native_result: String,
    group_count: Option<u32>,
    mapping: Option<Vec<i32>>,
    lookup: Option<Vec<i32>>,
}
#[derive(Deserialize)]
struct Scalar {
    input_bits: u64,
    result_bits: u32,
    finite: bool,
}
#[derive(Deserialize)]
struct Corpus {
    format: String,
    initial: Value,
    groups: Vec<Groups>,
    scalars: Vec<Scalar>,
}
fn check(bytes: &[u8]) {
    let corpus: Corpus = serde_json::from_slice(bytes).unwrap();
    assert_eq!(corpus.format, "wot-physics-runtime-reference-v1");
    assert!(!corpus.groups.is_empty() && !corpus.scalars.is_empty());
    let initial =
        RuntimeParameters::read_initial(serde_json::to_vec(&corpus.initial).unwrap().as_slice())
            .unwrap();
    assert_eq!(
        initial.rail_blend_range().map(f32::to_bits),
        [0x3f000000, 0]
    );
    assert_eq!(initial.group_count(), 1);
    for case in corpus.groups {
        let mut state = initial.clone();
        let result = state.apply_overrides(&[Override::GroundMaterialGroups(case.groups)]);
        if case.native_result == "invalid_id_branch" {
            assert_eq!(result, Err(Error::InvalidMaterialId));
            // Rust preserves state instead of native destructive recovery.
            assert_eq!(state, initial);
            continue;
        }
        assert_eq!(case.native_result, "accepted");
        result.unwrap();
        assert_eq!(Some(state.group_count()), case.group_count);
        let mapping: Vec<_> = (0..256).map(|id| state.mapped_material(id)).collect();
        assert_eq!(Some(mapping), case.mapping);
        let lookup: Vec<_> = (0..256)
            .chain([256, u32::MAX])
            .map(|id| state.mapped_material(id))
            .collect();
        assert_eq!(Some(lookup), case.lookup);
    }
    for case in corpus.scalars {
        let mut state = initial.clone();
        let input = f64::from_bits(case.input_bits);
        let result = state.apply_overrides(&[Override::RailSlopeFactorArgOne(input)]);
        if case.finite {
            result.unwrap();
            assert_eq!(state.rail_blend_range()[0].to_bits(), case.result_bits);
        } else {
            assert_eq!(result, Err(Error::NonFiniteInput));
            assert_eq!(state, initial);
        }
    }
}
#[test]
fn included_native_runtime_parameters() {
    check(include_bytes!("fixtures/physics-runtime-golden.json"));
}
#[test]
#[ignore = "requires WOT_0922_PHYSICS_RUNTIME_CORPUS from native audit"]
fn native_runtime_parameters() {
    let path = std::env::var_os("WOT_0922_PHYSICS_RUNTIME_CORPUS").expect("set corpus path");
    check(&std::fs::read(path).unwrap());
}
