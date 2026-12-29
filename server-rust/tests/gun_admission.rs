use serde::Deserialize;
use wot_offline_server::{
    collision::CollisionScene,
    geometry::{Vec3, World},
    gun::Definition,
    projectile::{Launch, MAX_ACTIVE_PROJECTILES, Projectiles},
};

fn launch() -> Launch {
    Launch {
        position: Vec3([0., 10., 0.]),
        velocity: Vec3([0., 0., 100.]),
        acceleration: Vec3([0., -9.81, 0.]),
        lifetime_us: 1000,
    }
}

#[derive(Deserialize)]
struct Step {
    kind: String,
    elapsed_us: u64,
    fired: Option<bool>,
    ammunition: Vec<u32>,
    selected: usize,
    clip: u32,
    remaining_us: u64,
}
#[derive(Deserialize)]
struct Case {
    definition: Definition,
    trace: Vec<Step>,
}
#[derive(Deserialize)]
struct Corpus {
    cases: Vec<Case>,
}

fn corpus() -> Corpus {
    serde_json::from_slice(include_bytes!("fixtures/gun-admission-reference.json")).unwrap()
}

#[test]
fn reload_clips_and_shell_exhaustion_match_working_python_source() {
    for case in corpus().cases {
        let mut state = case.definition.build().unwrap();
        let mut flights = Projectiles::default();
        for (request, step) in case.trace.into_iter().enumerate() {
            if step.kind == "tick" {
                state.advance(step.elapsed_us);
            } else {
                let selected = state.selected();
                let result = state.fire(&mut flights, 7, 1, request as u64 + 1, selected, launch());
                assert_eq!(result.is_ok(), step.fired.unwrap());
                if let Ok((flight, shell)) = result {
                    assert_eq!(shell, case.definition.shell_ids[selected]);
                    assert_eq!(flight.request_id, request as u64 + 1);
                }
            }
            let snapshot = serde_json::to_value(&state).unwrap();
            assert_eq!(snapshot["ammunition"], serde_json::json!(step.ammunition));
            assert_eq!(snapshot["selected"], step.selected);
            assert_eq!(snapshot["clip"], step.clip);
            assert_eq!(snapshot["remaining_us"], step.remaining_us);
        }
    }
}

#[test]
fn rejected_launches_and_capacity_leave_ammo_unchanged_while_terminal_retains_debit() {
    let definition = corpus().cases.remove(0).definition;
    let mut state = definition.build().unwrap();
    state.advance(definition.reload_us);
    let before = serde_json::to_value(&state).unwrap();
    let mut flights = Projectiles::default();
    let mut invalid = launch();
    invalid.velocity = Vec3([f64::NAN, 0., 0.]);
    assert!(state.fire(&mut flights, 7, 1, 1, 0, invalid).is_err());
    assert!(state.fire(&mut flights, 7, 1, 1, 1, launch()).is_err());
    assert_eq!(serde_json::to_value(&state).unwrap(), before);
    assert!(flights.snapshot().is_empty());
    for request in 0..MAX_ACTIVE_PROJECTILES {
        flights.launch(8, request as u64, launch()).unwrap();
    }
    assert!(state.fire(&mut flights, 7, 1, 1, 0, launch()).is_err());
    assert_eq!(serde_json::to_value(&state).unwrap(), before);
    let scene = CollisionScene::new(World::new(vec![]).unwrap(), None).unwrap();
    flights.advance(1000, &scene);
    let (accepted, _) = state.fire(&mut flights, 7, 1, 1, 0, launch()).unwrap();
    assert_eq!(flights.snapshot()[0].round, accepted.round);
    let after = serde_json::to_value(&state).unwrap();
    let terminal = flights.advance(1000, &scene);
    assert_eq!(terminal.len(), 1);
    assert_eq!(terminal[0].id, accepted.id);
    assert_eq!(terminal[0].outcome, "expired");
    assert_eq!(terminal[0].round, accepted.round);
    assert_eq!(terminal[0].round.unwrap().shell_id, definition.shell_ids[0]);
    assert_eq!(serde_json::to_value(&state).unwrap(), after);
    assert!(flights.advance(1000, &scene).is_empty());
}

#[test]
fn malformed_explicit_gun_data_is_not_replaced_with_defaults() {
    let original = corpus().cases.remove(0).definition;
    for mutate in 0..6 {
        let mut definition = original.clone();
        match mutate {
            0 => definition.clip_size = 0,
            1 => definition.reload_us = 0,
            2 => definition.selected = 2,
            3 => definition.shell_ids[0] = 0,
            4 => definition.shell_ids[1] = definition.shell_ids[0],
            _ => definition.ammunition.clear(),
        }
        assert!(definition.build().is_err());
    }
}
