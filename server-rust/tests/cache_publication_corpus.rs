use serde::Deserialize;
use wot_offline_server::solver::{cache, passes::ConstraintRow, surface::SurfaceRow};

#[derive(Deserialize)]
struct Item {
    present: bool,
    old: f32,
    published: f32,
}
#[derive(Deserialize)]
struct Input {
    vehicle: Vec<Item>,
    wheel: Vec<Item>,
}
#[derive(Deserialize)]
struct Output {
    vehicle: Vec<[u32; 2]>,
    wheel: Vec<[u32; 2]>,
}
#[derive(Deserialize)]
struct Case {
    input: Input,
    result: Output,
}
#[derive(Deserialize)]
struct Corpus {
    format: String,
    cases: Vec<Case>,
}
fn check(bytes: &[u8]) {
    let corpus: Corpus = serde_json::from_slice(bytes).unwrap();
    assert_eq!(corpus.format, "wot-cache-publication-v1");
    for case in corpus.cases {
        for (items, expected) in [
            (case.input.vehicle, case.result.vehicle),
            (case.input.wheel, case.result.wheel),
        ] {
            for (item, expected) in items.into_iter().zip(expected) {
                let rows = [ConstraintRow::Surface(SurfaceRow {
                    body: 0,
                    velocity_coefficients: [0.; 6],
                    impulse_response: [0.; 6],
                    rhs: 0.,
                    feedback: 0.,
                    impulse: item.published,
                    lower: 0.,
                    upper: 0.,
                })];
                let actual = cache::publish(&rows, item.present.then_some(0)).unwrap();
                assert_eq!([actual.to_bits(), u32::MAX], expected);
                if !item.present {
                    assert_ne!(actual, item.old);
                }
            }
        }
    }
}
#[test]
fn included_original_cache_publication() {
    check(include_bytes!("fixtures/cache-publication-native.json"));
}
#[test]
#[ignore = "requires WOT_0922_CACHE_PUBLICATION_CORPUS from audit_native_cache_publication_0922.py"]
fn full_original_cache_publication() {
    check(&std::fs::read(std::env::var("WOT_0922_CACHE_PUBLICATION_CORPUS").unwrap()).unwrap());
}
