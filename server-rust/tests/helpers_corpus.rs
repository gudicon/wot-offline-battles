//! Native Vehicle helper kernels with explicit synthetic inputs.
use serde::Deserialize;
use wot_offline_server::solver::helpers::Anchor;

#[derive(Deserialize)]
struct Input {
    active: bool,
    bound: bool,
    factor: f32,
    gain: f32,
    offset: f32,
    cap: f32,
    loads: Vec<f32>,
}
#[derive(Deserialize)]
struct Case {
    input: Input,
    limit_bits: [u32; 2],
}
#[derive(Deserialize)]
struct References {
    format: String,
    anchors: Vec<Case>,
}
fn check(references: References) {
    assert_eq!(references.format, "wot-helpers-reference-v1");
    assert!(!references.anchors.is_empty());
    for (index, case) in references.anchors.into_iter().enumerate() {
        let c = case.input;
        let anchor = Anchor {
            active: c.active,
            constraint: if c.bound { Some(0) } else { None },
            factor: c.factor,
            gain: c.gain,
            offset: c.offset,
            cap: c.cap,
        };
        let limits = anchor
            .evaluate(&c.loads)
            .unwrap()
            .map_or([-17., 19.], |v| [v.lower, v.upper]);
        assert_eq!(limits.map(f32::to_bits), case.limit_bits, "anchor {index}");
    }
}
#[test]
#[ignore = "requires WOT_0922_HELPERS_CORPUS from audit_native_helpers_0922.py"]
fn native_helpers() {
    let path = std::env::var_os("WOT_0922_HELPERS_CORPUS").expect("set WOT_0922_HELPERS_CORPUS");
    check(serde_json::from_reader(std::fs::File::open(path).unwrap()).unwrap());
}
#[test]
fn included_native_helpers() {
    check(serde_json::from_slice(include_bytes!("fixtures/helpers-golden.json")).unwrap());
}
