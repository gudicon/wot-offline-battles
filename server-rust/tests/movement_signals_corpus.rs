use serde::Deserialize;
use wot_offline_server::chassis::MovementSignals;

#[derive(Deserialize)]
struct Case {
    previous: u32,
    requested: u32,
    core_mode: u32,
    turn_time: f32,
    engine_speed: f32,
    idle_speed: f32,
    bytes: [u8; 13],
    turn_time_bits: u32,
    engine_speed_bits: u32,
}
#[derive(Deserialize)]
struct Corpus {
    format: String,
    cases: Vec<Case>,
}
fn check(bytes: &[u8]) {
    let corpus: Corpus = serde_json::from_slice(bytes).unwrap();
    assert_eq!(corpus.format, "wot-movement-signals-v1");
    assert!(!corpus.cases.is_empty());
    for (index, c) in corpus.cases.iter().enumerate() {
        let transition = MovementSignals::transition(
            c.previous,
            c.requested,
            c.core_mode,
            c.turn_time,
            c.engine_speed,
            c.idle_speed,
        )
        .unwrap();
        assert_eq!(
            transition.signals.native_bytes(),
            c.bytes,
            "signals {index}"
        );
        assert_eq!(
            transition.turn_time.to_bits(),
            c.turn_time_bits,
            "turn timer {index}"
        );
        assert_eq!(
            transition
                .restart_motor_at
                .unwrap_or(c.engine_speed)
                .to_bits(),
            c.engine_speed_bits,
            "motor restart {index}"
        );
    }
}
#[test]
fn included_raw_controls_match_original_native_decoder() {
    check(include_bytes!("fixtures/movement-signals-golden.json"));
}
#[test]
#[ignore = "requires WOT_0922_MOVEMENT_SIGNALS_CORPUS from audit_native_movement_signals_0922.py"]
fn full_raw_controls_match_original_native_decoder() {
    check(&std::fs::read(std::env::var("WOT_0922_MOVEMENT_SIGNALS_CORPUS").unwrap()).unwrap());
}
