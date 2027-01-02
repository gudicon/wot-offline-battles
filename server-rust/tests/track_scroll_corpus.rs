use serde::Deserialize;
use wot_offline_server::track_scroll;

#[derive(Deserialize)]
struct Case {
    axis: [f32; 3],
    angular_velocities: [[f32; 3]; 10],
    radius: f32,
    result_bits: [u32; 2],
}

#[derive(Deserialize)]
struct Corpus {
    format: String,
    cases: Vec<Case>,
}

fn check(bytes: &[u8]) {
    let corpus: Corpus = serde_json::from_slice(bytes).unwrap();
    assert_eq!(corpus.format, "wot-track-scroll-v1");
    for (index, case) in corpus.cases.into_iter().enumerate() {
        let actual = track_scroll::speeds(case.axis, case.angular_velocities, case.radius);
        assert_eq!(actual.map(f32::to_bits), case.result_bits, "case {index}");
    }
}

#[test]
fn original_native_track_scroll_samples() {
    check(include_bytes!("fixtures/track-scroll-native.json"));
}

#[test]
#[ignore = "requires WOT_0922_TRACK_SCROLL_CORPUS from audit_native_track_scroll_0922.py"]
fn full_original_native_track_scroll_corpus() {
    check(&std::fs::read(std::env::var("WOT_0922_TRACK_SCROLL_CORPUS").unwrap()).unwrap());
}
