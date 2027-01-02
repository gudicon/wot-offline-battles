use serde::Deserialize;
use wot_offline_server::{
    body::lifecycle::RigidBody, orientation::FrameState, slip::Parameters,
    solver::contact::Tangents,
};
#[derive(Deserialize)]
struct Input {
    #[serde(flatten)]
    parameters: Parameters,
    center: [f32; 3],
    point: [f32; 3],
    angular_velocity: [f32; 3],
    linear_velocity: [f32; 3],
    tangent_374: [f32; 3],
    tangent_380: [f32; 3],
}
#[derive(Deserialize)]
struct Case {
    input: Input,
    bits: [u32; 2],
}
#[derive(Deserialize)]
struct Corpus {
    format: String,
    cases: Vec<Case>,
}
fn check(bytes: &[u8]) {
    let corpus: Corpus = serde_json::from_slice(bytes).unwrap();
    assert_eq!(corpus.format, "wot-slip-scales-v1");
    let identity = [[1., 0., 0.], [0., 1., 0.], [0., 0., 1.]];
    for (index, case) in corpus.cases.into_iter().enumerate() {
        let c = case.input;
        let body = RigidBody::new(
            FrameState {
                basis: identity,
                center: c.center,
                local_inverse_inertia: identity,
                normalization_count: 100,
            },
            1.,
            c.linear_velocity,
            c.angular_velocity,
            false,
        )
        .unwrap();
        let actual = c
            .parameters
            .scales(
                &body,
                c.point,
                Tangents {
                    tangent_374: c.tangent_374,
                    tangent_380: c.tangent_380,
                },
            )
            .unwrap();
        assert_eq!(
            actual.map(f32::to_bits),
            case.bits,
            "native slip case {index}"
        );
    }
}
#[test]
fn included_native_contact_slip_scales() {
    check(include_bytes!("fixtures/slip-native.json"));
}
#[test]
#[ignore = "requires WOT_0922_SLIP_CORPUS from audit_native_slip_0922.py"]
fn full_native_contact_slip_scales() {
    check(&std::fs::read(std::env::var("WOT_0922_SLIP_CORPUS").unwrap()).unwrap());
}
