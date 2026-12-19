//! Original core mass and inertia setup composed with the system-D3DX profile.
use serde::Deserialize;
use std::fs::File;
use wot_offline_server::{
    core_mass::CoreMass,
    orientation::{FrameState, Mat3},
    solver::Error,
};

#[derive(Deserialize)]
struct Input {
    full_mass: f32,
    chassis_mass_fraction: f32,
    inertia_factors: [f32; 3],
    hull_size: [f32; 3],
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

fn bits(matrix: Mat3) -> Vec<u32> {
    matrix.into_iter().flatten().map(f32::to_bits).collect()
}

#[test]
#[ignore = "requires WOT_0922_CORE_MASS_CORPUS generated with the reviewed x86 system-D3DX helper"]
fn original_core_mass_bits() {
    let path =
        std::env::var_os("WOT_0922_CORE_MASS_CORPUS").expect("set WOT_0922_CORE_MASS_CORPUS");
    let refs: References = serde_json::from_reader(File::open(path).unwrap()).unwrap();
    assert_eq!(refs.format, "wot-core-mass-reference-v1");
    assert_eq!(refs.profile[0], "fpcw 639");
    assert_eq!(refs.profile[1], "mxcsr_control 8064");
    assert!(!refs.cases.is_empty());
    for (i, case) in refs.cases.iter().enumerate() {
        let input = &case.input;
        let core = CoreMass::read(
            input.full_mass,
            input.chassis_mass_fraction,
            input.inertia_factors,
            input.hull_size,
        )
        .unwrap();
        assert_eq!(
            [core.mass.to_bits(), core.inverse_mass.to_bits()],
            case.mass_bits,
            "mass {i}"
        );
        assert_eq!(
            bits(core.local_inverse_inertia),
            case.local_bits,
            "local {i}"
        );
        let frame = FrameState {
            basis: input.basis,
            center: [0.; 3],
            local_inverse_inertia: core.local_inverse_inertia,
            normalization_count: 0,
        };
        assert_eq!(
            bits(frame.world_inverse_inertia().unwrap()),
            case.world_bits,
            "world {i}"
        );
    }
    eprintln!(
        "Validated {} original core mass applications",
        refs.cases.len()
    );
}

#[test]
fn hull_share_and_axis_pairing_are_explicit_and_degenerate_inputs_fail() {
    let core = CoreMass::read(40., 0.25, [1., 1., 2.], [2., 1., 4.]).unwrap();
    assert_eq!(core.mass, 30.);
    assert_eq!(core.inverse_mass, 1. / 30_f32);
    // Axis sums are yy+zz, xx+zz and xx+yy; the last factor doubles Z inertia.
    let expected = [17_f32, 20., 5. * 2.].map(|sum| 1. / (sum * 30. / 12.));
    for (axis, value) in expected.into_iter().enumerate() {
        let actual = core.local_inverse_inertia[axis][axis];
        assert!((actual - value).abs() < value * 1e-6, "{axis}");
    }
    assert_eq!(
        CoreMass::read(40., 1., [1.; 3], [2., 1., 4.]),
        Err(Error::UndefinedResult)
    );
    assert_eq!(
        CoreMass::read(40., 0.25, [1., 0., 1.], [2., 1., 4.]),
        Err(Error::UndefinedResult)
    );
    assert_eq!(
        CoreMass::read(f32::NAN, 0.25, [1.; 3], [2., 1., 4.]),
        Err(Error::NonFiniteInput)
    );
}
