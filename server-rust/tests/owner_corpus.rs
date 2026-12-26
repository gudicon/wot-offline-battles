//! Isolated owner timing/dispatch, not full-world or game acceptance.
use serde::Deserialize;
use wot_offline_server::solver::{owner::OwnerTimeSteps, passes::PassSettings};

#[derive(Deserialize)]
struct Settings {
    dt_bits: u32,
    inverse_dt_bits: u32,
    first: u32,
    second: u32,
}
#[derive(Deserialize)]
struct Case {
    frame_dt: f32,
    substeps: u32,
    first: u32,
    total: u32,
    substep_bits: u32,
    primary: Settings,
    additional: Settings,
    vehicle_dt_bits: u32,
    track_dt_bits: u32,
    object_dt_bits: u32,
    engine_dt_bits: u32,
    post_dt_bits: u32,
}
#[derive(Deserialize)]
struct Reset {
    registration_bits: Vec<u32>,
    counts: Vec<u32>,
    report_members_reset: bool,
    report_sum_bits: u32,
    callbacks_preserved: bool,
    buffers_preserved: bool,
}
#[derive(Deserialize)]
struct References {
    format: String,
    cases: Vec<Case>,
    reset: Reset,
    creation: Creation,
}
#[derive(Deserialize)]
struct Creation {
    substeps: u32,
    first: u32,
    total: u32,
}
fn settings(actual: PassSettings, expected: Settings) {
    assert_eq!(actual.dt().to_bits(), expected.dt_bits);
    assert_eq!(actual.inverse_dt().to_bits(), expected.inverse_dt_bits);
    assert_eq!(actual.iterations(), (expected.first, expected.second));
}
fn check(references: References) {
    assert_eq!(references.format, "wot-owner-reference-v1");
    assert_eq!(
        wot_offline_server::selected_machine::WorldSettings::native_creation(),
        wot_offline_server::selected_machine::WorldSettings::new(
            references.creation.substeps,
            references.creation.first,
            references.creation.total,
        )
        .unwrap()
    );
    assert!(!references.cases.is_empty());
    for case in references.cases {
        let timing =
            OwnerTimeSteps::from_owner(case.frame_dt, case.substeps, case.first, case.total)
                .unwrap();
        assert_eq!(timing.frame_dt().to_bits(), case.frame_dt.to_bits());
        assert_eq!(timing.object_body_dt().to_bits(), case.substep_bits);
        assert_eq!(timing.object_body_dt().to_bits(), case.object_dt_bits);
        assert_eq!(timing.vehicle_body_dt().to_bits(), case.vehicle_dt_bits);
        assert_eq!(timing.track_body_dt().to_bits(), case.track_dt_bits);
        assert_eq!(timing.vehicle_body_dt().to_bits(), case.engine_dt_bits);
        assert_eq!(timing.additional_body_dt().to_bits(), case.post_dt_bits);
        assert_eq!(timing.substeps(), case.substeps);
        assert!(timing.requests_additional_pass(case.substeps - 1).unwrap());
        if case.substeps > 1 {
            assert!(!timing.requests_additional_pass(case.substeps - 2).unwrap());
        }
        settings(timing.primary(), case.primary);
        settings(timing.additional(), case.additional);
    }
    // Native reset is not a force clear or callback-list clear. A future owner
    // driver must perform those separate lifecycle operations at their producers.
    assert_eq!(references.reset.registration_bits, [u32::MAX; 2]);
    assert!(references.reset.counts.into_iter().all(|count| count == 0));
    assert!(references.reset.report_members_reset);
    assert_eq!(references.reset.report_sum_bits, 0);
    assert!(references.reset.callbacks_preserved && references.reset.buffers_preserved);
}

#[test]
#[ignore = "requires WOT_0922_OWNER_CORPUS from audit_native_owner_0922.py"]
fn native_owner_timing_and_body_dispatch() {
    let path = std::env::var_os("WOT_0922_OWNER_CORPUS").expect("set WOT_0922_OWNER_CORPUS");
    check(serde_json::from_reader(std::fs::File::open(path).unwrap()).unwrap());
}

#[test]
fn included_native_owner_timings() {
    check(serde_json::from_slice(include_bytes!("fixtures/owner-golden.json")).unwrap());
}
