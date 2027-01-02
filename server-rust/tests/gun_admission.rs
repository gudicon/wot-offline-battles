use serde::Deserialize;
use wot_offline_server::{
    collision::CollisionScene,
    dispersion::{Sample, scatter},
    geometry::{Vec3, World},
    gun::{Burst, Definition, Issuer, Setting, Shot, State, Trigger},
    projectile::{Launch, MAX_ACTIVE_PROJECTILES, Projectiles},
};

const CENTRE: Sample = Sample {
    normal: 0.,
    redistributed: 0.,
    azimuth: 0.,
    penetration: 1.,
    damage: 1.,
    critical: 0,
};

fn trigger() -> Trigger {
    Trigger {
        origin: Vec3([0., 10., 0.]),
        direction: Vec3([0., 0., 2.]),
        dispersion_angle: 0.01,
    }
}

fn fire(
    state: &mut State,
    flights: &mut Projectiles,
    request: u64,
    selected: usize,
    trigger: Trigger,
) -> Result<Shot, &'static str> {
    state.fire(
        flights,
        Issuer {
            owner: 7,
            generation: 1,
            request_id: request,
        },
        selected,
        trigger,
        CENTRE,
        trigger.origin,
    )
}

#[derive(Deserialize)]
struct Step {
    kind: String,
    value: u64,
    rounds: usize,
    /// Loader intuition had the changed shell ready.
    #[serde(default)]
    instant: bool,
    /// Next round and size of a running burst.
    burst: Option<[u32; 2]>,
    ammunition: Vec<u32>,
    selected: usize,
    pending: Option<usize>,
    clip: u32,
    remaining_us: u64,
    reload_us: u64,
}
#[derive(Deserialize)]
struct Case {
    definition: Definition,
    trace: Vec<Step>,
}
#[derive(Deserialize)]
struct Scatter {
    direction: Vec3,
    angle: f64,
    normal: f64,
    redistributed: f64,
    azimuth: f64,
    result: Vec3,
}
#[derive(Deserialize)]
struct Corpus {
    cases: Vec<Case>,
    scatter: Vec<Scatter>,
}

fn corpus() -> Corpus {
    serde_json::from_slice(include_bytes!("fixtures/gun-admission-reference.json")).unwrap()
}

#[test]
fn reload_clips_bursts_shell_changes_and_exhaustion_match_working_python_source() {
    for case in corpus().cases {
        let mut state = case.definition.build().unwrap();
        let mut flights = Projectiles::default();
        for (request, step) in case.trace.into_iter().enumerate() {
            let selected = step.value as usize;
            let mut rounds = 0;
            match step.kind.as_str() {
                "tick" => {
                    state.advance(step.value);
                    while state
                        .fire_due(&mut flights, CENTRE, Vec3::default())
                        .is_some()
                    {
                        rounds += 1;
                    }
                }
                "broken" => state.impair(1., step.value == 1),
                "next_shell" => drop(state.apply(Setting::NextShell { selected }, true).unwrap()),
                "current_shell" => {
                    let used = state.apply(Setting::CurrentShell { selected }, false);
                    assert!(!used.unwrap());
                }
                "intuition" => {
                    let used = state.apply(Setting::CurrentShell { selected }, true);
                    assert_eq!(used.unwrap(), step.instant);
                }
                // GunState reports a refused partial reload as False.
                "reload_clip" => drop(state.apply(Setting::ReloadClip, false)),
                "fire" => {
                    let selected = state.selected();
                    let result = fire(
                        &mut state,
                        &mut flights,
                        request as u64 + 1,
                        selected,
                        trigger(),
                    );
                    if let Ok(shot) = result {
                        rounds += 1;
                        assert_eq!(shot.shell_id, case.definition.shells[selected].id);
                        assert_eq!(shot.flight.request_id, request as u64 + 1);
                    }
                }
                other => panic!("{other}"),
            }
            assert_eq!(
                rounds, step.rounds,
                "{} {request} {}",
                case.definition.clip_size, step.kind
            );
            let snapshot = serde_json::to_value(&state).unwrap();
            let burst = step
                .burst
                .map(|[next, count]| serde_json::json!({"next":next,"count":count}));
            assert_eq!(snapshot["burst"], serde_json::json!(burst));
            assert_eq!(snapshot["ammunition"], serde_json::json!(step.ammunition));
            assert_eq!(snapshot["selected"], step.selected);
            assert_eq!(snapshot["pending"], serde_json::json!(step.pending));
            assert_eq!(snapshot["clip"], step.clip);
            assert_eq!(snapshot["remaining_us"], step.remaining_us);
            assert_eq!(snapshot["reload_us"], step.reload_us);
        }
    }
}

#[test]
fn scatter_matches_working_python_cone_and_rejects_invalid_rays() {
    let cases = corpus().scatter;
    assert!(cases.iter().any(|case| case.normal.abs() > 2.));
    for case in cases {
        let sample = Sample {
            normal: case.normal,
            redistributed: case.redistributed,
            azimuth: case.azimuth,
            ..CENTRE
        };
        let shot = scatter(case.direction, case.angle, sample).unwrap();
        assert!((shot - case.result).length() < 1e-12);
    }
    let ahead = Vec3([0., 0., 1.]);
    assert!(scatter(Vec3::default(), 0.1, CENTRE).is_err());
    assert!(scatter(Vec3([f64::NAN, 0., 1.]), 0.1, CENTRE).is_err());
    for angle in [-0.1, f64::NAN, 4.] {
        assert!(scatter(ahead, angle, CENTRE).is_err());
    }
}

#[test]
fn revisions_separate_every_reload_even_when_snapshots_are_coalesced() {
    let definition = corpus().cases.remove(0).definition;
    let mut state = definition.build().unwrap();
    let mut flights = Projectiles::default();
    let read = |state: &State| {
        let value = serde_json::to_value(state).unwrap();
        (value["revision"].as_u64(), value["reload_cycle"].as_u64())
    };
    assert_eq!(read(&state), (Some(1), Some(1)));
    state.advance(1);
    assert_eq!(read(&state), (Some(1), Some(1)));
    state.advance(definition.reload_us);
    assert_eq!(read(&state), (Some(2), Some(1)));
    fire(&mut state, &mut flights, 1, 0, trigger()).unwrap();
    assert_eq!(read(&state), (Some(3), Some(2)));
    state
        .apply(Setting::NextShell { selected: 1 }, false)
        .unwrap();
    assert_eq!(read(&state), (Some(4), Some(2)));
    state
        .apply(Setting::CurrentShell { selected: 1 }, false)
        .unwrap();
    assert_eq!(read(&state), (Some(5), Some(3)));
    for invalid in [
        Setting::NextShell { selected: 2 },
        // A single-round gun has no partial clip.
        Setting::ReloadClip,
    ] {
        assert!(state.apply(invalid, false).is_err());
        assert_eq!(read(&state), (Some(5), Some(3)));
    }
}

#[test]
fn rejected_triggers_and_capacity_leave_ammo_unchanged_while_terminal_retains_debit() {
    let definition = corpus().cases.remove(0).definition;
    let mut state = definition.build().unwrap();
    state.advance(definition.reload_us);
    let before = serde_json::to_value(&state).unwrap();
    let mut flights = Projectiles::default();
    let mut invalid = trigger();
    invalid.origin = Vec3([f64::NAN, 0., 0.]);
    assert!(fire(&mut state, &mut flights, 1, 0, invalid).is_err());
    invalid = trigger();
    invalid.direction = Vec3::default();
    assert!(fire(&mut state, &mut flights, 1, 0, invalid).is_err());
    assert!(fire(&mut state, &mut flights, 1, 1, trigger()).is_err());
    assert_eq!(serde_json::to_value(&state).unwrap(), before);
    assert!(flights.snapshot().is_empty());
    let filler = Launch {
        position: Vec3([0., 10., 0.]),
        velocity: Vec3([0., 0., 100.]),
        acceleration: Vec3::default(),
        lifetime_us: 1000,
    };
    for request in 0..MAX_ACTIVE_PROJECTILES {
        flights.launch(8, request as u64, filler.clone()).unwrap();
    }
    assert!(fire(&mut state, &mut flights, 1, 0, trigger()).is_err());
    assert_eq!(serde_json::to_value(&state).unwrap(), before);
    let mut scene = CollisionScene::new(World::new(vec![]).unwrap(), None).unwrap();
    flights.advance(1000, &mut scene);
    let accepted = fire(&mut state, &mut flights, 1, 0, trigger())
        .unwrap()
        .flight;
    assert_eq!(accepted.velocity, Vec3([0., 0., 100.]));
    assert_eq!(accepted.acceleration, Vec3([0., -9.81, 0.]));
    // One metre at 100 m/s, not the shared time limit.
    assert_eq!(accepted.lifetime_us, 10_000);
    assert_eq!(flights.snapshot()[0].round, accepted.round);
    let after = serde_json::to_value(&state).unwrap();
    let terminal = flights.advance(10_000, &mut scene);
    assert_eq!(terminal.len(), 1);
    assert_eq!(terminal[0].id, accepted.id);
    assert_eq!(terminal[0].outcome, "expired");
    assert_eq!(terminal[0].round, accepted.round);
    assert_eq!(terminal[0].round.unwrap().shell_id, definition.shells[0].id);
    assert_eq!(serde_json::to_value(&state).unwrap(), after);
    assert!(flights.advance(1000, &mut scene).is_empty());
}

#[test]
fn malformed_explicit_gun_data_is_not_replaced_with_defaults() {
    let original = corpus().cases.remove(0).definition;
    for mutate in 0..12 {
        let mut definition = original.clone();
        match mutate {
            0 => definition.clip_size = 0,
            1 => definition.reload_us = 0,
            2 => definition.selected = 2,
            3 => definition.shells[0].id = 0,
            4 => definition.shells[1].id = definition.shells[0].id,
            5 => definition.shells[0].speed = 0.,
            6 => definition.shells[1].gravity = f64::NAN,
            7 => definition.shells[1].max_distance = -1.,
            8 => definition.burst.count = 0,
            9 => definition.burst.count = 65,
            10 => definition.burst.count = 2,
            _ => definition.shells.clear(),
        }
        assert!(definition.build().is_err());
    }
}

#[test]
fn module_and_crew_losses_rescale_a_running_reload_and_silence_a_broken_gun() {
    let mut definition = corpus().cases.remove(0).definition;
    definition.clip_size = 1;
    definition.reload_us = 4_000_000;
    let mut state = definition.build().unwrap();
    let read = |state: &State| {
        let value = serde_json::to_value(state).unwrap();
        ["remaining_us", "reload_us", "reload_cycle"].map(|name| value[name].as_u64().unwrap())
    };
    state.advance(1_000_000);
    state.impair(2., false);
    assert_eq!(read(&state), [6_000_000, 8_000_000, 2]);
    state.impair(2., false);
    assert_eq!(read(&state), [6_000_000, 8_000_000, 2]);
    state.impair(1., false);
    assert_eq!(read(&state), [3_000_000, 4_000_000, 3]);
    state.advance(3_000_000);
    state.impair(2., true);
    assert!(!state.ready());
    let mut flights = Projectiles::default();
    let selected = state.selected();
    let refused = fire(&mut state, &mut flights, 1, selected, trigger());
    assert_eq!(refused.unwrap_err(), "gun_destroyed");
    state.impair(2., false);
    fire(&mut state, &mut flights, 2, selected, trigger()).unwrap();
    assert_eq!(read(&state)[..2], [8_000_000, 8_000_000]);
}

/// Three rounds per trigger from a loaded clip of five.
fn burst_gun() -> State {
    let mut definition = corpus().cases.remove(0).definition;
    definition.shells[0].ammunition = 20;
    definition.clip_size = 5;
    definition.burst = Burst {
        count: 3,
        interval_us: 200_000,
    };
    let mut state = definition.build().unwrap();
    state.advance(definition.reload_us);
    state
}

#[test]
fn every_burst_round_is_a_projectile_along_the_present_ray_and_keeps_its_group() {
    let (mut state, mut flights) = (burst_gun(), Projectiles::default());
    let first = fire(&mut state, &mut flights, 9, 0, trigger()).unwrap();
    assert_eq!((first.burst_index, first.burst_count), (0, 3));
    assert!(!state.ready());
    let refused = fire(&mut state, &mut flights, 10, 0, trigger());
    assert_eq!(refused.unwrap_err(), "gun_burst_active");
    state.advance(199_999);
    assert!(!state.burst_due());
    let mut turned = trigger();
    turned.origin = Vec3([3., 10., 0.]);
    turned.direction = Vec3([1., 0., 0.]);
    state.follow(turned);
    state.advance(1);
    let muzzle = Vec3([3., 9., 0.]);
    let second = state.fire_due(&mut flights, CENTRE, muzzle).unwrap();
    assert_eq!(second.flight.position, turned.origin);
    assert_eq!(second.flight.velocity, Vec3([100., 0., 0.]));
    assert!(state.fire_due(&mut flights, CENTRE, muzzle).is_none());
    // A queued shell waits for the whole clip, not for the end of the group.
    state
        .apply(Setting::NextShell { selected: 1 }, false)
        .unwrap();
    state.advance(200_000);
    let third = state.fire_due(&mut flights, CENTRE, muzzle).unwrap();
    assert!(third.last() && !second.last());
    let rounds = [&first, &second, &third];
    assert!(rounds.iter().all(|shot| shot.shell_id == first.shell_id
        && shot.flight.request_id == 9
        && shot.flight.owner_id == 7));
    assert_eq!(flights.snapshot().len(), 3);
    assert!(!state.burst_due() && !state.ready());
}

#[test]
fn a_burst_ends_with_its_reload_when_the_tail_cannot_leave() {
    let read = |state: &State| {
        let value = serde_json::to_value(state).unwrap();
        assert!(value["burst"].is_null());
        ["clip", "remaining_us"].map(|name| value[name].as_u64().unwrap())
    };
    let started = || {
        let (mut state, mut flights) = (burst_gun(), Projectiles::default());
        fire(&mut state, &mut flights, 1, 0, trigger()).unwrap();
        (state, flights)
    };
    let (mut state, _) = started();
    let interval = corpus().cases[0].definition.clip_reload_us;
    state.cancel_burst();
    assert_eq!(read(&state), [4, interval]);
    state.cancel_burst();
    assert_eq!(read(&state), [4, interval]);

    // Another shell or a clip change empties the gun with its tail.
    let full = corpus().cases[0].definition.reload_us;
    for setting in [Setting::CurrentShell { selected: 1 }, Setting::ReloadClip] {
        let (mut state, _) = started();
        state.apply(setting, false).unwrap();
        assert_eq!(read(&state), [0, full]);
    }

    // A launch which the projectile owner refuses cannot retry forever.
    let (mut state, mut flights) = started();
    let mut invalid = trigger();
    invalid.direction = Vec3::default();
    state.follow(invalid);
    state.advance(400_000);
    assert!(
        state
            .fire_due(&mut flights, CENTRE, Vec3::default())
            .is_none()
    );
    assert_eq!(read(&state), [4, interval]);
    assert_eq!(flights.snapshot().len(), 1);
}
