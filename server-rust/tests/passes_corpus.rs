//! Exact-client callback-free one/two-body pass sequences, not full-world acceptance.
use serde::Deserialize;
use std::fs::File;
use wot_offline_server::{
    body::lifecycle::ForceBuffers,
    solver::{BodyAccumulator, Limits, Row, passes::PassSettings, surface::SurfaceRow},
};

#[derive(Deserialize)]
struct NativeRow {
    body_a: usize,
    body_b: usize,
    velocity_coefficients: [f32; 12],
    impulse_response: [f32; 12],
    rhs: f32,
    feedback: f32,
    impulse: f32,
    limits: Option<[f32; 2]>,
}
#[derive(Deserialize)]
struct NativeSurface {
    body: usize,
    velocity_coefficients: [f32; 6],
    impulse_response: [f32; 6],
    rhs: f32,
    feedback: f32,
    impulse: f32,
    lower: f32,
    upper: f32,
}
#[derive(Deserialize)]
struct Input {
    requested_dt: f32,
    first: u32,
    total: u32,
    rows: Vec<NativeRow>,
    #[serde(default)]
    surfaces: Vec<NativeSurface>,
    accumulators: Vec<[f32; 6]>,
    split_accumulators: Vec<[f32; 6]>,
    buffers: Vec<[f32; 18]>,
}
#[derive(Deserialize)]
struct Settings {
    dt_bits: u32,
    inverse_dt_bits: u32,
    first: u32,
    second: u32,
}
#[derive(Deserialize)]
struct Boundary {
    main_bits: Vec<[u32; 6]>,
    impulse_bits: Vec<u32>,
}
#[derive(Deserialize)]
struct Case {
    input: Input,
    settings: Settings,
    boundary: Option<Boundary>,
    impulse_bits: Vec<u32>,
    accumulator_bits: Vec<[u32; 6]>,
    buffer_bits: Vec<[u32; 18]>,
}
#[derive(Deserialize)]
struct Header {
    requested_dt: f32,
    first: u32,
    total: u32,
    result: Settings,
}
#[derive(Deserialize)]
struct References {
    format: String,
    cases: Vec<Case>,
    headers: Vec<Header>,
}

fn accumulator(values: [f32; 6]) -> BodyAccumulator {
    BodyAccumulator {
        linear: values[..3].try_into().unwrap(),
        angular: values[3..].try_into().unwrap(),
    }
}
fn bits(values: BodyAccumulator) -> [u32; 6] {
    std::array::from_fn(|i| {
        if i < 3 {
            values.linear[i]
        } else {
            values.angular[i - 3]
        }
        .to_bits()
    })
}
fn check_settings(actual: PassSettings, expected: &Settings) {
    assert_eq!(actual.dt().to_bits(), expected.dt_bits);
    assert_eq!(actual.inverse_dt().to_bits(), expected.inverse_dt_bits);
    assert_eq!(actual.iterations(), (expected.first, expected.second));
}

#[test]
#[ignore = "requires WOT_0922_PASSES_CORPUS from audit_native_passes_0922.py"]
fn native_callback_free_two_body_passes() {
    let path = std::env::var_os("WOT_0922_PASSES_CORPUS").expect("set WOT_0922_PASSES_CORPUS");
    let refs: References = serde_json::from_reader(File::open(path).unwrap()).unwrap();
    check(refs);
}

#[test]
fn included_native_mixed_passes() {
    check(serde_json::from_slice(include_bytes!("fixtures/passes-golden.json")).unwrap());
}

fn check(refs: References) {
    assert_eq!(refs.format, "wot-passes-reference-v1");
    assert!(!refs.cases.is_empty() && !refs.headers.is_empty());
    for header in &refs.headers {
        check_settings(
            PassSettings::from_owner(header.requested_dt, header.first, header.total).unwrap(),
            &header.result,
        );
    }
    for (index, case) in refs.cases.iter().enumerate() {
        let input = &case.input;
        let settings =
            PassSettings::from_owner(input.requested_dt, input.first, input.total).unwrap();
        check_settings(settings, &case.settings);
        let mut surfaces: Vec<_> = input
            .surfaces
            .iter()
            .map(|r| SurfaceRow {
                body: r.body,
                velocity_coefficients: r.velocity_coefficients,
                impulse_response: r.impulse_response,
                rhs: r.rhs,
                feedback: r.feedback,
                impulse: r.impulse,
                lower: r.lower,
                upper: r.upper,
            })
            .collect();
        let mut rows: Vec<_> = input
            .rows
            .iter()
            .map(|r| Row {
                body_a: r.body_a,
                body_b: r.body_b,
                velocity_coefficients: r.velocity_coefficients,
                impulse_response: r.impulse_response,
                rhs: r.rhs,
                feedback: r.feedback,
                impulse: r.impulse,
                limits: r
                    .limits
                    .map_or(Limits::Unbounded, |[lower, upper]| Limits::Bounded {
                        lower,
                        upper,
                    }),
            })
            .collect();
        let mut accumulators: Vec<_> = input
            .accumulators
            .iter()
            .copied()
            .map(accumulator)
            .collect();
        let split: Vec<_> = input
            .split_accumulators
            .iter()
            .copied()
            .map(accumulator)
            .collect();
        let mut buffers: Vec<_> = input
            .buffers
            .iter()
            .map(|b| ForceBuffers {
                force: b[..3].try_into().unwrap(),
                torque: b[3..6].try_into().unwrap(),
                main: accumulator(b[6..12].try_into().unwrap()),
                split: accumulator(b[12..].try_into().unwrap()),
            })
            .collect();
        let report = settings
            .solve_with_surfaces_without_callbacks(
                &mut surfaces,
                &mut rows,
                &mut accumulators,
                &split,
                &mut buffers,
                1000,
            )
            .unwrap();
        match (&report.first_boundary, &case.boundary) {
            (Some(actual), Some(expected)) => {
                assert_eq!(
                    actual.main.iter().copied().map(bits).collect::<Vec<_>>(),
                    expected.main_bits,
                    "prepublication batch {index}"
                );
                assert_eq!(
                    actual
                        .surface_impulses
                        .iter()
                        .chain(actual.impulses.iter())
                        .map(|x| x.to_bits())
                        .collect::<Vec<_>>(),
                    expected.impulse_bits,
                    "precache batch {index}"
                );
            }
            (None, None) => {}
            _ => panic!("first-boundary mismatch in batch {index}"),
        }
        assert_eq!(
            surfaces
                .iter()
                .map(|r| r.impulse.to_bits())
                .chain(rows.iter().map(|r| r.impulse.to_bits()))
                .collect::<Vec<_>>(),
            case.impulse_bits,
            "impulses batch {index}"
        );
        assert_eq!(
            accumulators.iter().copied().map(bits).collect::<Vec<_>>(),
            case.accumulator_bits,
            "accumulators batch {index}"
        );
        for (i, (actual, expected)) in buffers.iter().zip(&case.buffer_bits).enumerate() {
            let actual: Vec<_> = actual
                .force
                .into_iter()
                .chain(actual.torque)
                .chain(actual.main.linear)
                .chain(actual.main.angular)
                .chain(actual.split.linear)
                .chain(actual.split.angular)
                .map(f32::to_bits)
                .collect();
            assert_eq!(&actual, expected, "body buffers batch {index}, body {i}");
        }
    }
    eprintln!(
        "Validated {} native solver batches and {} owner headers",
        refs.cases.len(),
        refs.headers.len()
    );
}
