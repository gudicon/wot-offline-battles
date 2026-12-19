use serde::Deserialize;
use std::fs::File;
use wot_offline_server::{
    orientation::{FrameState, Mat3},
    solver::{Limits, passes::PassSettings, prepare::Correction},
    spring::Spring,
    suspension::SpringMount,
};

#[derive(Deserialize)]
struct Frame {
    basis: Mat3,
    center: [f32; 3],
}
#[derive(Deserialize)]
struct Mount {
    local_mount: [f32; 3],
    reference_axis: f32,
    axis_factor: f32,
    penetration: f32,
    clearance: f32,
    radius: f32,
    rest_compression: f32,
    stiffness0: f32,
    stiffness1: f32,
    factor: f32,
    damping: f32,
}
#[derive(Deserialize)]
struct Case {
    frame: Frame,
    mount: Mount,
    wheel_center: [f32; 3],
    cached_impulse: f32,
    dt: f32,
    axis_bits: [u32; 3],
    anchor_a_bits: [u32; 3],
    anchor_b_bits: [u32; 3],
    descriptor_bits: [u32; 10],
    error_bits: u32,
    offset_bits: u32,
    terms_bits: [u32; 2],
}
#[derive(Deserialize)]
struct References {
    format: String,
    profile: Vec<String>,
    cases: Vec<Case>,
}

fn check(refs: References) {
    assert_eq!(refs.format, "wot-spring-producer-reference-v1");
    assert_eq!(
        refs.profile.last().unwrap(),
        "D3DXVec3Transform 3051b 1bd2a9"
    );
    assert!(!refs.cases.is_empty());
    for (i, case) in refs.cases.iter().enumerate() {
        let m = &case.mount;
        let mount = SpringMount {
            local_mount: m.local_mount,
            reference_axis: m.reference_axis,
            axis_factor: m.axis_factor,
            penetration: m.penetration,
            clearance: m.clearance,
            radius: m.radius,
            rest_compression: m.rest_compression,
            spring: Spring {
                stiffness0: m.stiffness0,
                stiffness1: m.stiffness1,
                factor: m.factor,
            },
            damping: m.damping,
        };
        let frame = FrameState {
            basis: case.frame.basis,
            center: case.frame.center,
            local_inverse_inertia: [[1., 0., 0.], [0., 1., 0.], [0., 0., 1.]],
            normalization_count: 1,
        };
        let produced = mount
            .produce(
                0,
                1,
                &frame,
                case.wheel_center,
                case.cached_impulse,
                PassSettings::from_owner(case.dt, 0, 2).unwrap(),
            )
            .unwrap();
        let c = produced.constraint;
        assert_eq!(c.axis.map(f32::to_bits), case.axis_bits, "axis {i}");
        assert_eq!(
            c.anchor_a.map(f32::to_bits),
            case.anchor_a_bits,
            "anchor {i}"
        );
        assert_eq!(
            c.anchor_b.map(f32::to_bits),
            case.anchor_b_bits,
            "wheel {i}"
        );
        assert!(matches!(c.limits, Limits::Unbounded));
        let Correction::Position {
            factor,
            deadzone,
            error,
        } = c.correction
        else {
            panic!("spring must use type 1")
        };
        assert_eq!(error.to_bits(), case.error_bits, "row error {i}");
        assert_eq!(
            produced.compression.offset.to_bits(),
            case.offset_bits,
            "offset {i}"
        );
        assert_eq!(
            [
                produced.terms.inverse.to_bits(),
                produced.terms.bias.to_bits()
            ],
            case.terms_bits,
            "terms {i}"
        );
        assert_eq!(
            [
                (-f32::MAX).to_bits(),
                f32::MAX.to_bits(),
                0,
                1,
                factor.to_bits(),
                deadzone.to_bits(),
                c.cached_impulse.to_bits(),
                c.softness.to_bits(),
                0,
                2
            ],
            case.descriptor_bits,
            "descriptor {i}"
        );
    }
    eprintln!(
        "Validated {} native spring producer descriptors",
        refs.cases.len()
    );
}

#[test]
#[ignore = "requires WOT_0922_SPRING_PRODUCER_CORPUS from audit_native_spring_rows_0922.py"]
fn native_full_spring_producer_bits() {
    let path = std::env::var_os("WOT_0922_SPRING_PRODUCER_CORPUS")
        .expect("set WOT_0922_SPRING_PRODUCER_CORPUS");
    check(serde_json::from_reader(File::open(path).unwrap()).unwrap());
}

#[test]
fn included_native_spring_producer_descriptors() {
    check(serde_json::from_slice(include_bytes!("fixtures/spring-producer-native.json")).unwrap());
}
