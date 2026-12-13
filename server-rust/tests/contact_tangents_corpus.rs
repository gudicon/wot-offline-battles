use serde::Deserialize;
use wot_offline_server::solver::contact::tangents;

#[derive(Deserialize)]
struct Case {
    forward: [f32; 3],
    normal: [f32; 3],
    result_bits: [u32; 6],
}
#[derive(Deserialize)]
struct Corpus {
    format: String,
    cases: Vec<Case>,
}
fn check(data: &[u8]) {
    let corpus: Corpus = serde_json::from_slice(data).unwrap();
    assert_eq!(corpus.format, "wot-contact-tangents-v1");
    assert!(!corpus.cases.is_empty());
    for (index, case) in corpus.cases.into_iter().enumerate() {
        let result = tangents(case.forward, case.normal).unwrap();
        let bits: Vec<_> = result
            .tangent_374
            .into_iter()
            .chain(result.tangent_380)
            .map(f32::to_bits)
            .collect();
        assert_eq!(bits, case.result_bits, "contact tangent case {index}");
    }
}
#[test]
fn included_native_tangents() {
    check(include_bytes!("fixtures/contact-tangents-golden.json"));
}
#[test]
#[ignore = "requires WOT_0922_CONTACT_TANGENTS_CORPUS from native audit"]
fn native_tangents() {
    let path = std::env::var_os("WOT_0922_CONTACT_TANGENTS_CORPUS").expect("set corpus path");
    check(&std::fs::read(path).unwrap());
}
