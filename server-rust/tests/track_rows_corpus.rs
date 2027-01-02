use serde::Deserialize;
use wot_offline_server::{
    chassis::{ContactCaches, ContactMaterial, NativeContact},
    simulation::Constraint,
    solver::{Limits, prepare::Correction},
};

#[derive(Deserialize)]
struct Corpus {
    format: String,
    cases: Vec<Case>,
}
#[derive(Deserialize)]
struct Case {
    point_a: [f32; 3],
    point_b: [f32; 3],
    normal: [f32; 3],
    forward: [f32; 3],
    factor: f32,
    deadzone: f32,
    split: bool,
    track_axis: bool,
    pair: bool,
    caches: [f32; 3],
    rows: Vec<NativeRow>,
}
#[derive(Deserialize)]
struct NativeRow {
    axis_bits: [u32; 3],
    anchor_a_bits: [u32; 3],
    anchor_b_bits: [u32; 3],
    body_a: usize,
    body_b: usize,
    limits_bits: [u32; 2],
    kind: u32,
    correction_bits: [u32; 2],
    cache_bits: u32,
    softness_bits: u32,
    error_bits: u32,
}

fn check(bytes: &[u8], exact: bool) {
    let corpus: Corpus = serde_json::from_slice(bytes).unwrap();
    assert_eq!(corpus.format, "wot-track-row-producer-v1");
    for (case_index, c) in corpus.cases.into_iter().enumerate() {
        let rows = NativeContact {
            point_a: c.point_a,
            point_b: c.point_b,
            normal: c.normal,
            other_body: if c.pair { Some(1) } else { None },
        }
        .rows(
            0,
            c.forward,
            ContactMaterial {
                correction_factor: c.factor,
                correction_deadzone: c.deadzone,
                split_position: c.split,
                lateral_uses_track_axis: c.track_axis,
            },
            ContactCaches {
                normal: c.caches[0],
                tangent_374: c.caches[1],
                tangent_380: c.caches[2],
            },
        )
        .unwrap();
        for (row_index, (row, native)) in rows.constraints.into_iter().zip(c.rows).enumerate() {
            let is_split = matches!(row, Constraint::SplitPair(_));
            let (
                axis,
                anchor_a,
                anchor_b,
                body_a,
                body_b,
                lower,
                upper,
                cache,
                softness,
                correction,
                split,
            ) = match row {
                Constraint::Surface(c) => (
                    c.axis,
                    c.anchor,
                    None,
                    c.body,
                    None,
                    c.lower,
                    c.upper,
                    c.cached_impulse,
                    c.softness,
                    c.correction,
                    false,
                ),
                Constraint::SplitSurface(c) => (
                    c.axis,
                    c.anchor,
                    None,
                    c.body,
                    None,
                    c.lower,
                    c.upper,
                    c.cached_impulse,
                    c.softness,
                    c.correction,
                    true,
                ),
                Constraint::Pair(c) | Constraint::SplitPair(c) => {
                    let Limits::Bounded { lower, upper } = c.limits else {
                        panic!("bounded row required")
                    };
                    (
                        c.axis,
                        c.anchor_a,
                        Some(c.anchor_b),
                        c.body_a,
                        Some(c.body_b),
                        lower,
                        upper,
                        c.cached_impulse,
                        c.softness,
                        c.correction,
                        is_split,
                    )
                }
                _ => panic!("ordinary contact rows must not become friction wrappers"),
            };
            if exact {
                assert_eq!(
                    axis.map(f32::to_bits),
                    native.axis_bits,
                    "case {case_index} row {row_index} axis"
                );
            } else {
                for (a, b) in axis.into_iter().zip(native.axis_bits.map(f32::from_bits)) {
                    assert!(
                        (a - b).abs() <= 2e-6 * (1. + b.abs()),
                        "case {case_index} row {row_index} axis"
                    );
                }
            }
            assert_eq!(anchor_a.map(f32::to_bits), native.anchor_a_bits);
            if let Some(anchor) = anchor_b {
                assert_eq!(anchor.map(f32::to_bits), native.anchor_b_bits);
            }
            assert_eq!(body_a, native.body_a);
            if let Some(other) = body_b {
                assert_eq!(other, native.body_b);
            }
            assert_eq!([lower.to_bits(), upper.to_bits()], native.limits_bits);
            assert_eq!(cache.to_bits(), native.cache_bits);
            assert_eq!(softness.to_bits(), native.softness_bits);
            match correction {
                Correction::None => assert_eq!(native.kind, 0),
                Correction::Position {
                    factor,
                    deadzone,
                    error,
                } => {
                    assert_eq!(native.kind, if split { 2 } else { 1 });
                    assert_eq!(
                        [factor.to_bits(), deadzone.to_bits()],
                        native.correction_bits
                    );
                    assert_eq!(error.to_bits(), native.error_bits);
                }
            }
        }
    }
}

#[test]
fn included_contact_row_producers() {
    check(include_bytes!("fixtures/track-rows-native.json"), false);
}

#[test]
#[ignore = "requires WOT_0922_TRACK_ROWS_CORPUS from audit_native_track_rows_0922.py on capture host"]
fn native_contact_row_producer_bits() {
    check(
        &std::fs::read(std::env::var("WOT_0922_TRACK_ROWS_CORPUS").unwrap()).unwrap(),
        true,
    );
}
