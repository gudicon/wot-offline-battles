//! Accepted state transitions, composed with the explicit installed math profile.
use serde::Deserialize;
use std::fs::File;
use wot_offline_server::{
    body::lifecycle::{ForceBuffers, RigidBody},
    orientation::{FrameState, Mat3},
    solver::BodyAccumulator,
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
#[serde(tag = "kind", rename_all = "snake_case")]
enum Action {
    Step { dt: f32, buffers: [f32; 18] },
    Clear { buffers: [f32; 18] },
    Rewind { steps: u32 },
}
#[derive(Deserialize)]
struct Transition {
    action: Action,
    result_bits: Vec<u32>,
    normalization_count: u32,
    next_slot: usize,
}
#[derive(Deserialize)]
struct Case {
    initial: Initial,
    actions: Vec<Transition>,
}
#[derive(Deserialize)]
struct References {
    format: String,
    profile: Vec<String>,
    cases: Vec<Case>,
}

fn buffers(values: &[f32; 18]) -> ForceBuffers {
    let v = |offset| std::array::from_fn(|i| values[offset + i]);
    ForceBuffers {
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
    }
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
#[ignore = "requires WOT_0922_LIFECYCLE_CORPUS with same-host native/math references"]
fn native_accepted_body_transitions() {
    let path =
        std::env::var_os("WOT_0922_LIFECYCLE_CORPUS").expect("set WOT_0922_LIFECYCLE_CORPUS");
    let refs: References = serde_json::from_reader(File::open(path).unwrap()).unwrap();
    assert_eq!(refs.format, "wot-lifecycle-profile-reference-v1");
    assert_eq!(&refs.profile[..2], ["fpcw 639", "mxcsr_control 8064"]);
    assert!(!refs.cases.is_empty());
    let mut count = 0;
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
        assert!(!case.actions.is_empty());
        for (j, transition) in case.actions.iter().enumerate() {
            match &transition.action {
                Action::Step {
                    dt,
                    buffers: values,
                } => {
                    body.buffers = buffers(values);
                    body.advance(*dt).unwrap();
                }
                Action::Clear { buffers: values } => {
                    body.buffers = buffers(values);
                    body.buffers.clear_forces_and_main();
                }
                Action::Rewind { steps } => {
                    body.rewind(*steps).unwrap();
                }
            }
            assert_eq!(
                result(&body),
                transition.result_bits,
                "sequence {i}, action {j}"
            );
            assert_eq!(
                body.frame.normalization_count,
                transition.normalization_count
            );
            assert_eq!(
                body.history().map_or(0, |h| h.next_slot()),
                transition.next_slot
            );
            count += 1;
        }
    }
    eprintln!(
        "Validated {} native sequences, {count} state transitions",
        refs.cases.len()
    );
}
