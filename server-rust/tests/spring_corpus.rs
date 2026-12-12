//! Original x86 arithmetic emulation, not native Windows driving acceptance.
use serde::Deserialize;
use std::fs::File;
use wot_offline_server::spring::Spring;

#[derive(Deserialize)]
struct StaticCase {
    k0: f32,
    k1: f32,
    factor: f32,
    load_scale: f32,
    load_share: f32,
    result_bits: u32,
}
#[derive(Deserialize)]
struct TermsCase {
    k0: f32,
    k1: f32,
    factor: f32,
    damping: f32,
    compression: f32,
    dt: f32,
    result_bits: [u32; 2],
}
#[derive(Deserialize)]
struct References {
    format: String,
    r#static: Vec<StaticCase>,
    terms: Vec<TermsCase>,
}

#[test]
#[ignore = "requires WOT_0922_SPRING_CORPUS pointing to spring-references.json"]
fn native_spring_arithmetic_bits() {
    let path = std::env::var_os("WOT_0922_SPRING_CORPUS").expect("set WOT_0922_SPRING_CORPUS");
    let references: References = serde_json::from_reader(File::open(path).unwrap()).unwrap();
    assert_eq!(references.format, "wot-native-spring-reference-v1");
    assert!(!references.r#static.is_empty() && !references.terms.is_empty());
    for (i, case) in references.r#static.iter().enumerate() {
        let s = Spring {
            stiffness0: case.k0,
            stiffness1: case.k1,
            factor: case.factor,
        };
        let actual = s
            .static_compression(case.load_scale, case.load_share)
            .unwrap();
        assert_eq!(actual.to_bits(), case.result_bits, "static case {i}");
    }
    for (i, case) in references.terms.iter().enumerate() {
        let s = Spring {
            stiffness0: case.k0,
            stiffness1: case.k1,
            factor: case.factor,
        };
        let actual = s
            .constraint_terms(case.damping, case.compression, case.dt)
            .unwrap();
        assert_eq!(
            [actual.inverse.to_bits(), actual.bias.to_bits()],
            case.result_bits,
            "terms case {i}"
        );
    }
    eprintln!(
        "Validated {} static and {} implicit-term native spring cases",
        references.r#static.len(),
        references.terms.len()
    );
}
