//! The ordinary captures allow D3DX reciprocal-profile rounding across hosts.
//! The opt-in full corpus requires exact bits on its reviewed capture host.
use serde::Deserialize;
use serde_json::json;
use wot_offline_server::{
    orientation::{FrameState, Mat3},
    solver::Error,
    wheel_mass::WheelMass,
};

#[derive(Deserialize)]
struct Input {
    chassis_mass: f32,
    radius: f32,
    inertia_factor: f32,
    forward_inertia_factor: f32,
    basis: Mat3,
}
#[derive(Deserialize)]
struct Case {
    input: Input,
    mass_bits: [u32; 2],
    local_bits: [u32; 9],
    world_bits: [u32; 9],
}
#[derive(Deserialize)]
struct References {
    format: String,
    profile: Vec<String>,
    cases: Vec<Case>,
}

fn check(bytes: &[u8], exact: bool) {
    let references: References = serde_json::from_slice(bytes).unwrap();
    assert_eq!(references.format, "wot-wheel-mass-reference-v1");
    assert_eq!(references.profile[0], "fpcw 639");
    assert_eq!(references.profile[1], "mxcsr_control 8064");
    assert!(!references.cases.is_empty());
    for (index, case) in references.cases.iter().enumerate() {
        let input = &case.input;
        // Exercise the configured-mode reader, not only pre-narrowed arithmetic.
        let wheel = WheelMass::from_mode(&json!({"chassis": {
            "chassisMass": input.chassis_mass,
            "wheelRadius": input.radius,
            "wheelInertiaFactor": input.inertia_factor,
            "wheelFwdInertiaFactor": input.forward_inertia_factor,
        }}))
        .unwrap();
        assert_eq!(
            [wheel.mass.to_bits(), wheel.inverse_mass.to_bits()],
            case.mass_bits,
            "mass {index}"
        );
        let frame = FrameState {
            basis: input.basis,
            center: [0.; 3],
            local_inverse_inertia: wheel.local_inverse_inertia,
            normalization_count: 0,
        };
        for (name, actual, expected) in [
            ("local", wheel.local_inverse_inertia, case.local_bits),
            (
                "world",
                frame.world_inverse_inertia().unwrap(),
                case.world_bits,
            ),
        ] {
            for (axis, (actual, word)) in actual.into_iter().flatten().zip(expected).enumerate() {
                if exact {
                    assert_eq!(actual.to_bits(), word, "{name} {index} {axis}");
                } else {
                    let expected = f32::from_bits(word);
                    // Refined RCPSS can differ by a few ulps. Keep a small
                    // absolute allowance for rotated off-diagonal cancellation.
                    let tolerance = expected.abs().max(actual.abs()) * 2e-6 + 1e-7;
                    assert!(
                        (actual - expected).abs() <= tolerance,
                        "{name} {index} {axis}: {actual} != {expected}"
                    );
                }
            }
        }
    }
    eprintln!(
        "Validated {} native wheel mass/tensor applications",
        references.cases.len()
    );
}

#[test]
fn included_original_wheel_mass_and_tensors() {
    check(include_bytes!("fixtures/wheel-mass-golden.json"), false);
}

#[test]
#[ignore = "requires WOT_0922_WHEEL_MASS_CORPUS from audit_native_wheel_mass_0922.py on the reviewed D3DX capture host"]
fn full_original_wheel_mass_and_tensors() {
    let path =
        std::env::var_os("WOT_0922_WHEEL_MASS_CORPUS").expect("set WOT_0922_WHEEL_MASS_CORPUS");
    check(&std::fs::read(path).unwrap(), true);
}

#[test]
fn selected_wheel_mass_requires_all_fields_and_keeps_the_independent_mass_owner() {
    let mode = json!({"fullMass": 40., "chassis": {
        "chassisMassFraction": 0.25, "chassisMass": 1.234567,
        "wheelRadius": 0.4, "wheelInertiaFactor": 1.5, "wheelFwdInertiaFactor": 3.,
    }});
    let wheel = WheelMass::from_mode(&mode).unwrap();
    assert_eq!(wheel.mass, 1.234567_f32 / 10.);
    assert_ne!(wheel.mass, (40_f32 * 0.25) / 10.);
    assert!(wheel.local_inverse_inertia[0][0] < wheel.local_inverse_inertia[1][1]);
    assert_eq!(
        wheel.local_inverse_inertia[1][1],
        wheel.local_inverse_inertia[2][2]
    );
    for key in [
        "chassisMass",
        "wheelRadius",
        "wheelInertiaFactor",
        "wheelFwdInertiaFactor",
    ] {
        let mut missing = mode.clone();
        missing["chassis"].as_object_mut().unwrap().remove(key);
        assert_eq!(
            WheelMass::from_mode(&missing),
            Err(Error::MissingMaterial),
            "{key}"
        );
        let mut invalid = mode.clone();
        invalid["chassis"][key] = json!(1e100);
        assert_eq!(
            WheelMass::from_mode(&invalid),
            Err(Error::NonFiniteInput),
            "{key}"
        );
        invalid["chassis"][key] = json!(0.);
        assert!(WheelMass::from_mode(&invalid).is_err(), "{key}");
    }
}
