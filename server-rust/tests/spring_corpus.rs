//! Original x86 arithmetic emulation, not native Windows driving acceptance.
use serde::Deserialize;
use std::fs::File;
use wot_offline_server::spring::{self, CompressionGeometry, Spring};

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
    loads: Vec<LoadCase>,
    shares: Vec<SharesCase>,
    compression: Vec<CompressionCase>,
}

#[derive(Deserialize)]
struct LoadCase {
    full_mass_tonnes: f32,
    gravity: f32,
    chassis_mass_fraction: f32,
    chassis_mass_tonnes: f32,
    result_bits: [u32; 2],
}

#[derive(Deserialize)]
struct SharesCase {
    weights: [f32; 5],
    result_bits: [u32; 5],
}

#[derive(Deserialize)]
struct CompressionCase {
    mount_axis: f32,
    reference_axis: f32,
    axis_factor: f32,
    penetration: f32,
    clearance: f32,
    radius: f32,
    rest_compression: f32,
    anchor: [f32; 3],
    wheel_point: [f32; 3],
    axis: [f32; 3],
    result_bits: [u32; 2],
}

#[test]
#[ignore = "requires WOT_0922_SPRING_CORPUS pointing to spring-references.json"]
fn native_spring_arithmetic_bits() {
    let path = std::env::var_os("WOT_0922_SPRING_CORPUS").expect("set WOT_0922_SPRING_CORPUS");
    let references: References = serde_json::from_reader(File::open(path).unwrap()).unwrap();
    assert_eq!(references.format, "wot-native-spring-reference-v2");
    for count in [
        references.r#static.len(),
        references.terms.len(),
        references.loads.len(),
        references.shares.len(),
        references.compression.len(),
    ] {
        assert!(count > 0);
    }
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
    for (i, case) in references.loads.iter().enumerate() {
        let scale = spring::load_scale(
            case.full_mass_tonnes,
            case.gravity,
            case.chassis_mass_fraction,
        )
        .unwrap();
        let mass = spring::wheel_mass(case.chassis_mass_tonnes).unwrap();
        assert_eq!(
            [scale.to_bits(), mass.to_bits()],
            case.result_bits,
            "load case {i}"
        );
    }
    for (i, case) in references.shares.iter().enumerate() {
        let actual = spring::load_shares(case.weights).unwrap();
        assert_eq!(
            actual.map(f32::to_bits),
            case.result_bits,
            "shares case {i}"
        );
    }
    for (i, case) in references.compression.iter().enumerate() {
        let input = CompressionGeometry {
            mount_axis: case.mount_axis,
            reference_axis: case.reference_axis,
            axis_factor: case.axis_factor,
            penetration: case.penetration,
            clearance: case.clearance,
            radius: case.radius,
            rest_compression: case.rest_compression,
            anchor: case.anchor,
            wheel_point: case.wheel_point,
            axis: case.axis,
        };
        let actual = input.compression().unwrap();
        assert_eq!(
            [actual.offset.to_bits(), actual.residual.to_bits()],
            case.result_bits,
            "compression case {i}"
        );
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
    eprintln!(
        "Validated {} load/mass, {} share and {} compression native cases",
        references.loads.len(),
        references.shares.len(),
        references.compression.len()
    );
}
