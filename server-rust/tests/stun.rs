//! The stun law of the working adapter's stun_mechanics.py on synthetic shells;
//! see tools/audit_rust_stun.py.
use serde::Deserialize;
use wot_offline_server::stun::{Effects, Shell, State, Stun};

#[derive(Deserialize)]
struct Outcome {
    seconds: f64,
    effects: Effects,
}

#[derive(Deserialize)]
struct Case {
    shell: Shell,
    damage: f64,
    nominal: f64,
    distance: f64,
    resistance: [f64; 2],
    result: Option<Outcome>,
}

#[derive(Deserialize)]
struct Reference {
    cases: Vec<Case>,
}

fn cases() -> Vec<Case> {
    let bytes = include_bytes!("fixtures/stun-reference.json");
    serde_json::from_slice::<Reference>(bytes).unwrap().cases
}

#[test]
fn durations_and_effects_match_the_python_source() {
    let (mut stunned, mut missed) = (0, 0);
    for case in cases() {
        assert!(case.shell.valid());
        let stun = case
            .shell
            .hit(case.damage, case.nominal, case.distance, case.resistance);
        let (Some(stun), Some(expected)) = (stun, &case.result) else {
            assert!(stun.is_none() && case.result.is_none());
            missed += 1;
            continue;
        };
        stunned += 1;
        assert!((stun.remaining_us as f64 / 1e6 - expected.seconds).abs() < 1e-6);
        // The source publishes its factors with six decimals.
        let values = |effects: &Effects| match serde_json::to_value(effects).unwrap() {
            serde_json::Value::Object(map) => map
                .into_iter()
                .map(|(_, value)| value.as_f64().unwrap())
                .collect::<Vec<_>>(),
            _ => unreachable!(),
        };
        for (own, source) in values(&stun.effects)
            .into_iter()
            .zip(values(&expected.effects))
        {
            assert!((own - source).abs() < 1e-6, "{own} {source}");
        }
    }
    assert!(stunned > 40 && missed > 10, "{stunned} {missed}");
}

#[test]
fn only_a_longer_stun_replaces_the_present_one() {
    let stun = |seconds: u64| Stun {
        remaining_us: seconds * 1_000_000,
        ..cases()
            .into_iter()
            .find_map(|case| case.shell.hit(1., 1., 0., [0.; 2]))
            .unwrap()
    };
    let number = |state: &State| serde_json::to_value(state.status()).unwrap()["id"].clone();
    let mut state = State::default();
    assert!(state.status().is_none());
    state.add(stun(10));
    state.advance(4_000_000);
    let first = number(&state);
    state.add(stun(6));
    assert_eq!(number(&state), first);
    state.add(stun(7));
    assert_ne!(number(&state), first);
    state.advance(6_999_999);
    assert!(state.present().is_some());
    state.advance(1);
    assert!(state.present().is_none());
}
