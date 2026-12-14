use serde::Deserialize;
use wot_offline_server::collision::accepts_bsp_without_destructibles;

#[derive(Deserialize)]
struct Corpus {
    format: String,
    cases: Vec<Case>,
}
#[derive(Deserialize)]
struct Case {
    flags: u32,
    accepts: bool,
}

fn check(bytes: &[u8]) {
    let corpus: Corpus = serde_json::from_slice(bytes).unwrap();
    assert_eq!(corpus.format, "wot-bsp-mask-reference-v1");
    assert!(!corpus.cases.is_empty());
    for case in corpus.cases {
        assert_eq!(
            accepts_bsp_without_destructibles(case.flags),
            case.accepts,
            "flags={:#x}",
            case.flags
        );
    }
}

#[test]
fn included_native_bsp_admission_decisions() {
    check(include_bytes!("fixtures/bsp-mask-golden.json"));
}

#[test]
#[ignore = "requires WOT_0922_BSP_MASK_CORPUS from audit_native_bsp_mask_0922.py"]
fn native_bsp_admission_decisions() {
    let path = std::env::var("WOT_0922_BSP_MASK_CORPUS").unwrap();
    check(&std::fs::read(path).unwrap());
}
