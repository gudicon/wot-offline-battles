//! Same-host native body/alignment composition, including history and buffers.
use serde::Deserialize;
use std::fs::File;
use wot_offline_server::{
    body::lifecycle::{ForceBuffers, RigidBody},
    orientation::{FrameState, Mat3},
    solver::BodyAccumulator,
    track,
};

#[derive(Deserialize)]
struct Initial {
    basis: Mat3,
    center: [f32; 3],
    local_inverse_inertia: Mat3,
    normalization_count: u32,
    inverse_mass: f32,
    linear_velocity: [f32; 3],
    angular_velocity: [f32; 3],
    record_history: bool,
}
#[derive(Deserialize)]
struct Case {
    initial: Initial,
    core_axis: [f32; 3],
    squared_threshold: f32,
    dt: f32,
    buffers: [f32; 18],
    result_bits: Vec<u32>,
    normalization_count: u32,
    next_slot: usize,
}
#[derive(Deserialize)]
struct References {
    format: String,
    profile: Vec<String>,
    cases: Vec<Case>,
}

fn result(body: &RigidBody) -> Vec<u32> {
    let b = &body.buffers;
    let mut values: Vec<_> = body
        .frame
        .basis
        .into_iter()
        .flatten()
        .chain(body.frame.center)
        .chain(
            body.frame
                .world_inverse_inertia()
                .unwrap()
                .into_iter()
                .flatten(),
        )
        .chain(body.linear_velocity)
        .chain(body.angular_velocity)
        .chain(b.force)
        .chain(b.torque)
        .chain(b.main.linear)
        .chain(b.main.angular)
        .chain(b.split.linear)
        .chain(b.split.angular)
        .chain([body.last_dt().unwrap()])
        .map(f32::to_bits)
        .collect();
    if let Some(history) = body.history() {
        for entry in history.entries() {
            values.extend(
                entry
                    .basis
                    .into_iter()
                    .flatten()
                    .chain(entry.center)
                    .chain(entry.linear_velocity)
                    .chain(entry.angular_velocity)
                    .map(f32::to_bits),
            );
        }
    }
    values
}

#[test]
#[ignore = "requires WOT_0922_TRACK_MOTION_CORPUS generated with same-host D3DX helper"]
fn native_track_body_motion_and_alignment_bits() {
    let path =
        std::env::var_os("WOT_0922_TRACK_MOTION_CORPUS").expect("set WOT_0922_TRACK_MOTION_CORPUS");
    let refs: References = serde_json::from_reader(File::open(path).unwrap()).unwrap();
    assert_eq!(refs.format, "wot-track-motion-profile-v1");
    assert_eq!(&refs.profile[..2], ["fpcw 639", "mxcsr_control 8064"]);
    assert!(!refs.cases.is_empty());
    for (i, case) in refs.cases.iter().enumerate() {
        let initial = &case.initial;
        let mut body = RigidBody::new(
            FrameState {
                basis: initial.basis,
                center: initial.center,
                local_inverse_inertia: initial.local_inverse_inertia,
                normalization_count: initial.normalization_count,
            },
            initial.inverse_mass,
            initial.linear_velocity,
            initial.angular_velocity,
            initial.record_history,
        )
        .unwrap();
        let v = |offset| std::array::from_fn(|j| case.buffers[offset + j]);
        body.buffers = ForceBuffers {
            force: v(0),
            torque: v(3),
            main: BodyAccumulator {
                linear: v(6),
                angular: v(9),
            },
            split: BodyAccumulator {
                linear: v(12),
                angular: v(15),
            },
        };
        track::advance(&mut body, case.dt, case.core_axis, case.squared_threshold).unwrap();
        assert_eq!(result(&body), case.result_bits, "track body {i}");
        assert_eq!(body.frame.normalization_count, case.normalization_count);
        assert_eq!(body.history().map_or(0, |h| h.next_slot()), case.next_slot);
    }
    eprintln!(
        "Validated {} native body/alignment updates",
        refs.cases.len()
    );
}
