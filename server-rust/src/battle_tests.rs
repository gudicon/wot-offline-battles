//! Battles of several vehicles: who captures, who sees and hits whom, and how
//! a battle starts and ends.
use super::*;
use crate::{
    geometry::Vec3,
    navigation::tests::corpus,
    projectile::Launch,
    shot_geometry::Pose,
    tank::{
        Definition,
        handling_tests::{flat_scene, wet_scene},
    },
    target::{self, Chord},
};

use crate::box_target;

const PLAYER: u64 = 7;

fn profile() -> Definition {
    let bytes = include_bytes!("../tests/fixtures/controlled-ms1-profile.json");
    Definition::read(bytes.as_slice()).unwrap()
}

fn pose([x, z]: [f64; 2], yaw: f64) -> Pose {
    Pose {
        position: Vec3([x, 0., z]),
        yaw,
        pitch: 0.,
        roll: 0.,
        turret_yaw: 0.,
        gun_pitch: 0.,
    }
}

/// A boxed MS-1; a player's without orders and a crew's with them.
fn entry(team: u8, pose: Pose, orders: Option<Value>) -> Entry {
    let profile = profile();
    let mut armour = box_target::definition(16.);
    armour["map_identity"] = json!(profile.map_identity);
    armour["pose"] = json!(pose);
    // The synthetic plates ride on the controlled machine.
    let selection = &profile.selection;
    let turret = &selection.turrets[0];
    armour["selection"] = json!(selection);
    armour["armor"]["selection"] = json!({"vehicle":selection.vehicle,
        "chassis":selection.chassis, "turret":turret.turret, "gun":turret.gun,
        "engine":selection.engine, "fuel_tank":selection.fuel_tank, "radio":selection.radio});
    let armour = serde_json::to_vec(&armour).unwrap();
    let hull = target::Definition::read(armour.as_slice()).unwrap();
    let hull = hull.build().unwrap();
    Entry {
        team,
        name: format!("team {team}"),
        template: profile.placed(hull.pose()).unwrap().build().unwrap(),
        vehicle: Some(hull),
        skill: Default::default(),
        player: orders.is_none(),
        orders: orders.map(|value| serde_json::from_value(value).unwrap()),
    }
}

fn fit(reload_us: u64) -> Fit {
    serde_json::from_value(json!({"selection":profile().selection,
        "definition":{"shells":[{"id":101,"ammunition":60,"speed":400.,"gravity":9.81,
            "max_distance":720.,"impact":{"kind":"ARMOR_PIERCING","caliber":37.,"damage":30.,
            "devices":30.,"piercing":[60.,60.]}}],"selected":0,"clip_size":1,
            "reload_us":reload_us,"clip_reload_us":1,"burst":{"count":1,"interval_us":0}},
        "spotting":{"view_range":300.,"camouflage":[0.,0.],"shot_factor":0.5},
        "class_tag":"mediumTank"}))
    .unwrap()
}

fn gunnery() -> Gunnery {
    serde_json::from_value(json!({"turret_speed":4.,"gun_speed":2.,
        "yaw_limits":null,"minimum_pitch":[[0.,-0.4],[6.2831855,-0.4]],
        "maximum_pitch":[[0.,0.2],[6.2831855,0.2]],"static_pitch":null,
        "dispersion_angle":0.002,"after_shot":1.5,"after_shot_in_burst":0.5,"turret_factor":0.05,
        "movement_factor":0.1,"rotation_factor":0.1,"aiming_time":1.}))
    .unwrap()
}

fn traits() -> Profile {
    serde_json::from_value(json!({"class_tag":"mediumTank","dominant_role":"brawler",
        "roles":{"brawler":0.46,"flanker":0.4},"desired_range":72.,"fire_range":160.,
        "armor":16.}))
    .unwrap()
}

/// Nobody has a gun yet; the one player already sits in the first place.
fn taken(entries: Vec<Entry>) -> Battle {
    let mut battle = Battle::new(flat_scene(&profile()));
    for entry in entries {
        battle.enlist(entry).unwrap();
    }
    assert_eq!(battle.take(PLAYER, 1, "Player", None, None), Ok(1));
    battle
}

fn arm_crews(battle: &mut Battle, fit: &Fit) {
    let ids = battle.actors.iter().filter(|v| v.entry.orders.is_some());
    let ids: Vec<u32> = ids.map(|v| v.id).collect();
    battle
        .arm_crews(PLAYER, 1, &ids, fit, &gunnery(), Some(&traits()))
        .unwrap();
}

fn run(battle: &mut Battle, ticks: u32) -> Vec<Value> {
    let mut told = Vec::new();
    for _ in 0..ticks {
        let tick = battle.tick + 1;
        battle.advance(tick, tick * 1_000_000 / u64::from(crate::TICK_HZ), 1);
        told.extend(battle.take_messages());
    }
    told
}

fn guard(x: f64, z: f64) -> Value {
    json!({"route":[[x, z]], "halt_seconds":600.})
}

fn graph() -> Graph {
    let mut asset = corpus()["graph"].clone();
    asset["map"] = json!(profile().map_identity.map);
    let gates = Graph::read(asset.to_string().as_bytes()).unwrap();
    let gates = gates.lane(2, "lane").unwrap();
    asset["routes"]["1"] = json!([{"id":"back","capacity":5,"waypoints":gates.iter().rev()
        .map(|gate| json!([gate.0[0], gate.0[2], false])).collect::<Vec<_>>()}]);
    Graph::read(asset.to_string().as_bytes()).unwrap()
}

/// One armed tank inside the circle of the other team's base.
fn invader() -> Battle {
    let mut battle = taken(vec![
        entry(1, pose([25., 25.], 0.), None),
        entry(2, pose([150., 150.], 0.), Some(guard(150., 150.))),
    ]);
    battle.bases = Some(Bases::new([Vec3([150., 0., -50.]), Vec3([25., 0., 74.])]));
    run(&mut battle, 30);
    // A battle has not begun before its guns are ready.
    assert_eq!(battle.bases.as_ref().unwrap().status()[1].invaders, 0);
    battle.arm(PLAYER, 1, &fit(1000)).unwrap();
    arm_crews(&mut battle, &fit(1000));
    run(&mut battle, 1);
    battle
}

fn points(battle: &Battle) -> u32 {
    battle.bases.as_ref().unwrap().status()[1].points
}

fn seconds(battle: &mut Battle, count: u32) {
    for _ in 0..count {
        battle.tick = (battle.tick / 30 + 1) * 30;
        battle.advance_capture();
    }
}

#[test]
fn a_capture_is_interrupted_by_damage_and_ends_the_battle_when_full() {
    let mut battle = invader();
    seconds(&mut battle, 40);
    assert_eq!(points(&battle), 40);
    assert_eq!(battle.bases_snapshot().unwrap()["2"]["time_left"], 60.);
    battle.interrupt_capture(1, 0);
    assert_eq!(points(&battle), 0);
    seconds(&mut battle, 99);
    assert!(!battle.finished());
    battle.take_messages();
    seconds(&mut battle, 1);
    let told = battle.take_messages().pop().unwrap();
    assert_eq!(told["type"], "battle_result");
    assert_eq!(told["generation"], 1);
    assert_eq!(
        told["result"],
        json!({"winner":1,"reason":"base captured","base_team":2})
    );
    // The tank stands still from now on and its gun stays silent.
    let trigger = serde_json::from_value(
        json!({"origin":[0.,2.,0.],"direction":[0.,0.,1.],"dispersion_angle":0.}),
    );
    let refused = battle.fire(PLAYER, 1, 3, 0, trigger.unwrap());
    assert_eq!(refused.err(), Some("battle_finished"));
    let _ = battle.input(PLAYER, 1, 1, 1, true);
    let place = |battle: &Battle| battle.body(PLAYER).unwrap().pose().position;
    let before = place(&battle);
    battle.time_us = battle.tick * 1_000_000 / u64::from(crate::TICK_HZ);
    run(&mut battle, 60);
    assert!((place(&battle) - before).length() < 0.05);
    assert_eq!(points(&battle), 100);
    // The next generation fights its own battle.
    battle.release(PLAYER, 1).unwrap();
    assert!(!battle.finished());
    assert_eq!(points(&battle), 0);
    assert_eq!(battle.take(PLAYER, 1, "Player", None, None), Ok(2));
}

#[test]
fn the_clock_starts_with_the_last_gun_and_ends_a_battle_without_a_winner() {
    let mut battle = invader();
    assert_eq!(battle.ends_us, Some(battle.time_us + 900_000_000));
    let shell = Launch {
        position: Vec3([25., 50., 25.]),
        velocity: Vec3([0., 100., 0.]),
        acceleration: Vec3([0., -9.81, 0.]),
        lifetime_us: 5_000_000,
    };
    battle.projectiles.launch(PLAYER, 3, shell).unwrap();
    battle.ends_us = Some(battle.time_us + 100_000);
    run(&mut battle, 1);
    assert!(!battle.finished() && battle.projectiles.snapshot().len() == 1);
    let told = run(&mut battle, 4);
    let told = &told[told.len() - 2..];
    assert_eq!(told[0]["terminal"]["outcome"], "battle_finished");
    assert_eq!(
        told[1]["result"],
        json!({"winner":0,"reason":"battle_timeout","base_team":0})
    );
    assert!(battle.projectiles.snapshot().is_empty());
}

#[test]
fn a_countdown_holds_every_vehicle_until_the_battle_starts() {
    let mut battle = taken(vec![
        entry(1, pose([25., 25.], 0.), None),
        entry(2, pose([150., 150.], 0.), Some(guard(150., 150.))),
    ]);
    battle.count_down(2).unwrap();
    battle.arm(PLAYER, 1, &fit(1000)).unwrap();
    run(&mut battle, 60);
    assert!(battle.status()["countdown"].is_null());
    arm_crews(&mut battle, &fit(1000));
    // The key is already down, and a seat left now does not stop the clock.
    battle.input(PLAYER, 1, 1, 1, true).unwrap();
    run(&mut battle, 1);
    let place = |battle: &Battle| battle.body(PLAYER).unwrap().pose().position.0[2];
    let (left, stood) = (
        battle.status()["countdown"].as_f64().unwrap(),
        place(&battle),
    );
    assert!(left > 1.9 && left <= 2., "{left}");
    run(&mut battle, 58);
    assert!((place(&battle) - stood).abs() < 0.05);
    assert_eq!(battle.status()["started"], false);
    let shot = battle.fire(PLAYER, 1, 1, 0, trigger([25., 25.]));
    assert_eq!(shot.err(), Some("battle_not_started"));
    run(&mut battle, 62);
    assert_eq!(battle.status()["started"], true);
    assert!(battle.status()["countdown"].is_null());
    assert!(place(&battle) - stood > 0.5, "{}", place(&battle) - stood);
}

#[test]
fn a_battle_waits_for_every_connected_player_but_not_for_ever() {
    let mut battle = taken(vec![
        entry(1, pose([25., 25.], 0.), None),
        entry(2, pose([150., 150.], 0.), None),
    ]);
    assert_eq!(battle.seats(), [1, 1]);
    assert_eq!(battle.take(8, 1, "Other", None, None), Ok(1));
    assert_eq!(battle.team_of(8), Some(2));
    assert_eq!(
        battle.take(9, 1, "Third", None, None),
        Err("tank_already_owned")
    );
    battle.arm(PLAYER, 1, &fit(1000)).unwrap();
    let wait = |battle: &mut Battle, ticks: u64| {
        for _ in 0..ticks {
            let tick = battle.tick + 1;
            battle.advance(tick, tick * 1_000_000 / u64::from(crate::TICK_HZ), 2);
        }
        battle.ends_us.is_some()
    };
    assert!(!wait(&mut battle, 60));
    let fire = battle.fire(PLAYER, 1, 1, 0, trigger([25., 30.]));
    assert_eq!(fire.err(), Some("battle_not_started"));
    battle.time_us += LOADING_US;
    battle.tick = battle.time_us * u64::from(crate::TICK_HZ) / 1_000_000;
    assert!(wait(&mut battle, 1));
    // The late player arms in the running battle and fights on.
    battle.arm(8, 1, &fit(1000)).unwrap();
    // A player who leaves takes only the own vehicle.
    battle.release(PLAYER, 1).unwrap();
    assert!(battle.body(8).is_some() && battle.body(PLAYER).is_none());
    assert!(wait(&mut battle, 1));
    assert_eq!(battle.result.unwrap().winner, 2);
    battle.leave(8);
    assert!(!battle.running);
}

fn trigger([x, z]: [f64; 2]) -> Trigger {
    serde_json::from_value(json!({"origin":[x,1.5,z],"direction":[0.,0.,1.],
        "dispersion_angle":0.}))
    .unwrap()
}

#[test]
fn a_round_hits_the_first_vehicle_on_its_way_and_never_its_own() {
    let mut battle = taken(vec![
        entry(1, pose([25., 25.], 0.), None),
        entry(1, pose([25., 60.], 0.), Some(guard(25., 60.))),
        entry(2, pose([25., 90.], 0.), Some(guard(25., 90.))),
    ]);
    battle.arm(PLAYER, 1, &fit(1000)).unwrap();
    let mut slow = fit(60_000_000);
    slow.spotting.as_mut().unwrap().view_range = 1.;
    arm_crews(&mut battle, &slow);
    run(&mut battle, 30);
    battle.fire(PLAYER, 1, 1, 0, trigger([25., 20.])).unwrap();
    let told = run(&mut battle, 15);
    let end = told.iter().find(|v| v["type"] == "projectile_terminal");
    let impact = &end.unwrap()["terminal"]["impact"];
    assert_eq!(impact["vehicle_id"], 2);
    let health = |index: usize| battle.actors[index].hull.as_ref().unwrap().health_share();
    assert!(health(0) == 1. && health(1) < 1. && health(2) == 1.);
    // A round into an ally earns nothing but is remembered.
    let row = &battle.tally.rows()[&1];
    assert!(row.shots == 1 && row.ally_damage > 0 && !row.targets.contains_key(&2));
}

#[test]
fn the_result_names_what_each_vehicle_did() {
    let mut battle = taken(vec![
        entry(1, pose([25., 25.], 0.), None),
        entry(2, pose([25., 60.], 0.), Some(guard(25., 60.))),
    ]);
    let mut slow = fit(60_000_000);
    slow.spotting.as_mut().unwrap().view_range = 1.;
    arm_crews(&mut battle, &slow);
    battle.arm(PLAYER, 1, &fit(1000)).unwrap();
    run(&mut battle, 30);
    let mut told = Vec::new();
    for request in 1..40 {
        if battle.finished() {
            break;
        }
        let _ = battle.fire(PLAYER, 1, request, 0, trigger([25., 20.]));
        told.extend(run(&mut battle, 15));
    }
    let end = told.iter().find(|v| v["type"] == "battle_result").unwrap();
    assert_eq!(end["result"]["winner"], 1);
    let told = battle.statistics();
    assert_eq!(told["result"], end["result"]);
    assert_eq!(told["health"]["2"][0], 0);
    let (own, enemy) = (&told["statistics"]["1"], &told["statistics"]["2"]);
    let deed = &own["targets"]["2"];
    assert_eq!(deed["damage"], enemy["received"]);
    assert_eq!(
        (&deed["killed"], &enemy["death"]),
        (&json!("shot"), &json!("shot"))
    );
    assert_eq!(enemy["killer"], 1);
    assert_eq!(deed["spotted"], true);
    assert!(own["shots"].as_u64() >= deed["hits"].as_u64());
    assert_eq!(own["shells"].as_object().unwrap().len(), 1);
}

#[test]
fn a_named_place_belongs_to_one_player() {
    let mut battle = Battle::new(flat_scene(&profile()));
    for x in [25., 60.] {
        battle.enlist(entry(1, pose([x, 25.], 0.), None)).unwrap();
    }
    assert_eq!(battle.take(PLAYER, 1, "Player", None, Some(2)), Ok(1));
    let taken = battle.take(8, 1, "Other", None, Some(2));
    assert_eq!(taken, Err("tank_already_owned"));
    assert_eq!(battle.take(8, 1, "Other", None, Some(1)), Ok(1));
}

#[test]
fn one_spotter_shows_an_enemy_to_its_whole_team_and_allies_are_always_known() {
    let mut battle = taken(vec![
        entry(1, pose([25., -80.], 0.), None),
        entry(1, pose([25., 60.], 0.), Some(guard(25., 60.))),
        entry(2, pose([25., 140.], 0.), Some(guard(25., 140.))),
    ]);
    let mut near = fit(60_000_000);
    near.spotting.as_mut().unwrap().view_range = 100.;
    battle.arm(PLAYER, 1, &near).unwrap();
    arm_crews(&mut battle, &near);
    run(&mut battle, 20);
    let spotted = |team: u8| {
        let value = battle.vehicles(team);
        let value = value.as_array().unwrap();
        Vec::from_iter(value.iter().map(|v| v["spotted"] == true))
    };
    assert_eq!(spotted(1), [true, true, true]);
    // The enemy crew sees the near ally and not the far player.
    assert_eq!(spotted(2), [false, true, true]);
}

#[test]
fn designated_targets_and_the_last_report_of_a_lost_crew_stay_known_longer() {
    let known_for = |talents: Value, yaw: f64, dies: bool| {
        let mut battle = taken(vec![
            entry(1, pose([25., 60.], yaw), None),
            entry(1, pose([25., -80.], 0.), Some(guard(25., -80.))),
            entry(2, pose([25., 140.], 0.), Some(guard(25., 140.))),
        ]);
        let mut own = fit(60_000_000);
        own.talents = serde_json::from_value(talents).unwrap();
        own.spotting.as_mut().unwrap().view_range = 100.;
        battle.arm(PLAYER, 1, &own).unwrap();
        let mut blind = fit(60_000_000);
        blind.spotting.as_mut().unwrap().view_range = 50.;
        arm_crews(&mut battle, &blind);
        run(&mut battle, 30);
        assert!(battle.actors[2].contact.known(battle.seconds()));
        assert_eq!(battle.own(PLAYER).unwrap()["observed"], false);
        if dies {
            battle.actors[0].hull.as_mut().unwrap().fall(99.).unwrap();
        } else {
            battle.actors[0].vision.as_mut().unwrap().view_range = 50.;
        }
        let started = battle.seconds();
        while battle.actors[2].contact.known(battle.seconds()) {
            run(&mut battle, 1);
        }
        battle.seconds() - started
    };
    let near = |seconds: f64, expected: f64| {
        assert!((seconds - expected).abs() < 0.6, "{seconds} {expected}");
    };
    let designation = json!({"designation":{"carriers":["gunner1Health"],
        "seconds":2., "half_angle":5_f64.to_radians()}});
    near(known_for(json!({}), 0., false), 9.7);
    near(known_for(designation.clone(), 0., false), 11.7);
    near(known_for(designation, 0.2, false), 9.7);
    let report = json!({"last_effort":{"carriers":["radioman1Health"], "value":2.}});
    near(known_for(json!({}), 0., true), 9.7);
    near(known_for(report, 0., true), 12.);
}

#[test]
fn a_crew_holds_its_fire_while_an_ally_stands_before_its_gun() {
    let shots = |ally: [f64; 2]| {
        let mut battle = taken(vec![
            entry(1, pose([25., 150.], 0.), None),
            entry(2, pose([25., 25.], 0.), Some(guard(25., 25.))),
            entry(2, pose(ally, 0.), Some(guard(ally[0], ally[1]))),
        ]);
        battle.arm(PLAYER, 1, &fit(60_000_000)).unwrap();
        let mut blind = fit(60_000_000);
        arm_crews_of(&mut battle, &[2], &fit(500_000));
        // The ally itself never fires.
        blind.definition.reload_us = 600_000_000;
        arm_crews_of(&mut battle, &[3], &blind);
        let told = run(&mut battle, 240);
        let crew = opponent::owner(2);
        let launched = |v: &&Value| v["projectile"]["owner_id"] == crew;
        told.iter().filter(launched).count()
    };
    assert_eq!(shots([25., 45.]), 0);
    assert!(shots([60., 45.]) > 3);
}

#[test]
fn a_crew_does_not_waste_its_rounds_on_a_wreck_before_its_enemy() {
    let shots = |wreck: [f64; 2]| {
        let mut dead = entry(1, pose(wreck, 0.), None);
        dead.player = false;
        let mut battle = taken(vec![
            entry(1, pose([25., 150.], 0.), None),
            entry(2, pose([25., 25.], 0.), Some(guard(25., 25.))),
            dead,
        ]);
        let fit = fit(500_000);
        battle.arm(PLAYER, 1, &fit).unwrap();
        arm_crews_of(&mut battle, &[2, 3], &fit);
        battle.actors[2].hull.as_mut().unwrap().rammed(100_000, 1.);
        let told = run(&mut battle, 240);
        assert_eq!(battle.status()["started"], true);
        let launched = |v: &&Value| v["projectile"]["owner_id"] == opponent::owner(2);
        told.iter().filter(launched).count()
    };
    assert_eq!(shots([25., 45.]), 0);
    assert!(shots([60., 45.]) > 1);
}

fn arm_crews_of(battle: &mut Battle, ids: &[u32], fit: &Fit) {
    battle
        .arm_crews(PLAYER, 1, ids, fit, &gunnery(), Some(&traits()))
        .unwrap();
}

#[test]
fn hostile_hulls_ram_each_other_and_allies_only_push() {
    for (team, hurt) in [(2, true), (1, false)] {
        let mut other = entry(team, pose([25., 40.], 0.), None);
        other.player = false;
        let mut battle = taken(vec![entry(1, pose([25., 25.], 0.), None), other]);
        battle.input(PLAYER, 1, 1, 1, true).unwrap();
        let told = run(&mut battle, 180);
        let rams = told.iter().filter(|v| v["type"] == "vehicle_ram").count();
        assert_eq!(rams > 0, hurt);
        let pushed = battle.actors[1].body.as_ref().unwrap().pose().position;
        assert!(pushed.0[2] > 40.5, "{pushed:?}");
    }
}

#[test]
fn the_battle_ends_with_the_last_vehicle_of_a_team() {
    let mut battle = taken(vec![
        entry(1, pose([25., 25.], 0.), None),
        entry(2, pose([25., 60.], 0.), Some(guard(25., 60.))),
        entry(2, pose([45., 60.], 0.), Some(guard(45., 60.))),
    ]);
    battle.arm(PLAYER, 1, &fit(100_000)).unwrap();
    let mut slow = fit(600_000_000);
    slow.spotting.as_mut().unwrap().view_range = 1.;
    arm_crews(&mut battle, &slow);
    run(&mut battle, 30);
    let mut request = 0;
    for (x, last) in [(25., false), (45., true)] {
        for _ in 0..8 {
            request += 1;
            let _ = battle.fire(PLAYER, 1, request, 0, trigger([x, 40.]));
            run(&mut battle, 10);
        }
        assert_eq!(battle.finished(), last);
    }
    let result = battle.result.unwrap();
    assert_eq!((result.winner, result.reason), (1, "team_eliminated"));
}

#[test]
fn a_sunken_tank_cannot_fire_and_drowns_after_ten_seconds() {
    for (surface, drowns) in [(5., true), (0.2, false)] {
        let mut battle = Battle::new(wet_scene(&profile(), surface));
        battle.enlist(entry(1, pose([25., 25.], 0.), None)).unwrap();
        // Its enemy stands on dry ground.
        battle
            .enlist(entry(2, pose([25., 95.], 0.), Some(guard(25., 95.))))
            .unwrap();
        battle.take(PLAYER, 1, "Player", None, None).unwrap();
        // Nobody drowns while others still load.
        run(&mut battle, 330);
        battle.arm(PLAYER, 1, &fit(1000)).unwrap();
        let mut blind = fit(600_000_000);
        blind.spotting.as_mut().unwrap().view_range = 1.;
        arm_crews(&mut battle, &blind);
        run(&mut battle, 3);
        let shot = battle.fire(PLAYER, 1, 1, 0, trigger([25., 90.]));
        assert_eq!(shot.err(), drowns.then_some("tank_submerged"));
        let condition = battle.own(PLAYER).unwrap()["condition"].clone();
        assert_eq!(condition["drowning_us"].is_u64(), drowns);
        let told = run(&mut battle, 290);
        assert!(!battle.finished());
        assert!(!told.iter().any(|v| v["type"] == "vehicle_critical"));
        let told = run(&mut battle, 30);
        assert_eq!(battle.finished(), drowns);
        if drowns {
            let loss = told.iter().find(|v| v["type"] == "vehicle_critical");
            let loss = loss.unwrap();
            assert_eq!(loss["attacker_id"], 0);
            assert_eq!(loss["aftermath"]["cause"], "drowning");
            assert_eq!(loss["aftermath"]["health"], 0);
            assert_eq!(battle.result.unwrap().winner, 2);
            let row = &battle.statistics()["statistics"]["1"];
            assert_eq!(
                (&row["death"], &row["killer"]),
                (&json!("drowning"), &json!(0))
            );
        }
    }
}

#[test]
fn a_fall_hurts_once_the_battle_runs() {
    for started in [true, false] {
        let mut high = pose([25., 25.], 0.);
        high.position.0[1] = 10.;
        let mut battle = taken(vec![
            entry(1, high, None),
            entry(2, pose([25., 95.], 0.), Some(guard(25., 95.))),
        ]);
        if started {
            battle.arm(PLAYER, 1, &fit(1000)).unwrap();
            arm_crews(&mut battle, &fit(600_000_000));
        }
        let told = run(&mut battle, 90);
        let falls = told.iter().filter(|v| v["aftermath"]["cause"] == "fall");
        let falls: Vec<_> = falls.map(|v| &v["aftermath"]["damage"]).collect();
        assert_eq!(falls.len(), usize::from(started), "{falls:?}");
        if started {
            let health = battle.actors[0].hull.as_ref().unwrap().max_health();
            let share = falls[0].as_f64().unwrap() / f64::from(health);
            assert!((0.13..0.2).contains(&share), "{share}");
        }
    }
}

#[test]
fn an_exploded_rack_throws_the_turret_which_then_stops_shells_and_hulls() {
    (0..6).for_each(throw_and_meet_turret);
}

fn throw_and_meet_turret(seed: u64) {
    let mut battle = taken(vec![
        entry(1, pose([25., 25.], 0.), None),
        entry(2, pose([25., 60.], 0.), Some(guard(25., 60.))),
        entry(2, pose([85., 95.], 0.), Some(guard(85., 95.))),
    ]);
    run(&mut battle, 30);
    battle.random = Random::seeded(seed);
    let wreck = battle.actors[1].hull.as_mut().unwrap();
    let whole = wreck.center();
    let over = |at: Vec3| Chord {
        start: at + Vec3([0., 20., 0.]),
        direction: Vec3([0., -1., 0.]),
        length: 40.,
    };
    let roof = wreck.first_contact(over(wreck.turret_ring())).unwrap();
    wreck.detonate();
    let thrown = |told: &[Value]| -> Vec<Value> {
        let turrets = told.iter().filter(|v| v["type"] == "vehicle_turret");
        turrets.map(|v| v["turret"].clone()).collect()
    };
    let told = thrown(&run(&mut battle, 1));
    let [throw] = &told[..] else {
        panic!("{told:?}");
    };
    assert_eq!(throw["vehicle_id"], 2);
    assert_eq!(throw["flight"]["landed"], true);
    let wreck = battle.actors[1].hull.as_ref().unwrap();
    assert!(wreck.condition()["critical"]["ammo_rack"] == true);
    // The hull has no turret any more, and nothing blocks the way in the air.
    assert!((wreck.center() - whole).length() < 0.1);
    let hull = wreck.first_contact(over(wreck.turret_ring()));
    assert!(hull.is_none_or(|distance| distance > roof + 0.1));
    assert!(wreck.debris().is_empty());
    let seconds = throw["flight"]["duration"].as_f64().unwrap();
    assert!(thrown(&run(&mut battle, (seconds * 30.) as u32 + 2)).is_empty());

    let wreck = battle.actors[1].hull.as_ref().unwrap();
    let [turret, _] = wreck.debris() else {
        panic!("no landed turret");
    };
    let turret = *turret;
    let middle = Vec3(turret.position);
    assert!((middle - whole).length() < 15. && middle.0[1] - turret.shape.upper < 0.5);
    assert!(wreck.first_contact(over(middle)).is_some());
    // A hull which drives at it from beside the wreck stops there.
    let shape = battle.actors[0].hull.as_ref().unwrap().shape();
    let away = (middle - whole) * (1. / (middle - whole).length());
    let yaw = (-away.0[0]).atan2(-away.0[2]);
    let start = middle + away * 9.;
    battle.actors[0].entry = entry(1, pose([start.0[0], start.0[2]], yaw), None);
    battle.actors[0].spawn(PLAYER, 1, None).unwrap();
    battle.input(PLAYER, 1, 1, 1, true).unwrap();
    let mut touched = false;
    for _ in 0..240 {
        run(&mut battle, 1);
        let body = battle.actors[0].body.as_ref().unwrap();
        let hull = crate::hull_contact::Body {
            position: body.pose().position.0,
            yaw: body.pose().yaw,
            velocity: [0.; 2],
            mass: 1.,
            shape,
        };
        if let Some([push, _]) = crate::hull_contact::resolve(&hull, &turret) {
            touched = true;
            let depth = push.correction[0].hypot(push.correction[1]);
            assert!(depth < 0.1, "{depth}");
        }
    }
    assert!(touched);
}

#[test]
fn crews_without_a_lane_divide_those_of_their_team_when_the_battle_starts() {
    let graph = graph();
    let start = graph.lane(1, "back").unwrap()[0].0;
    let mut battle = Battle::new(flat_scene(&profile()));
    battle.navigate(graph).unwrap();
    let place = |step: f64| pose([start[0], start[2] + step], 0.);
    battle.enlist(entry(1, place(0.), None)).unwrap();
    battle
        .enlist(entry(1, place(12.), Some(json!({"team":1}))))
        .unwrap();
    let wrong = entry(2, place(50.), Some(json!({"team":2,"lane":"none"})));
    assert!(battle.enlist(wrong).is_err());
    battle
        .enlist(entry(2, place(300.), Some(json!({"team":2,"lane":"lane"}))))
        .unwrap();
    battle.take(PLAYER, 1, "Player", None, None).unwrap();
    battle.arm(PLAYER, 1, &fit(1000)).unwrap();
    arm_crews(&mut battle, &fit(1000));
    assert_eq!(battle.actors[1].lane, None);
    run(&mut battle, 1);
    assert_eq!(battle.actors[1].lane, Some(0));
    assert_eq!(battle.actors[2].lane, Some(0));
    assert!(battle.actors[1].crew.as_ref().unwrap().order().is_some());
}

#[test]
fn a_crew_answers_the_call_of_a_player_of_its_team_until_the_call_ends() {
    let graph = graph();
    let start = graph.lane(1, "back").unwrap()[0].0;
    let mut battle = Battle::new(flat_scene(&profile()));
    battle.navigate(graph).unwrap();
    let place = |step: f64| pose([start[0], start[2] + step], 0.);
    battle.enlist(entry(1, place(0.), None)).unwrap();
    let crew = |team: u8, lane: &str| Some(json!({"team":team, "lane":lane}));
    battle
        .enlist(entry(1, place(12.), crew(1, "back")))
        .unwrap();
    battle
        .enlist(entry(2, place(300.), crew(2, "lane")))
        .unwrap();
    battle.take(PLAYER, 1, "Player", None, None).unwrap();
    battle.arm(PLAYER, 1, &fit(1000)).unwrap();
    arm_crews(&mut battle, &fit(1000));
    let call = |command: &str, crew: u32| {
        serde_json::from_value::<Call>(json!({"command":command, "issuer":1, "crews":[crew]}))
            .unwrap()
    };
    let refused = Err("crew_not_called_by_its_team");
    assert_eq!(battle.answer_calls(vec![call("STOP", 3)]), refused);
    assert_eq!(battle.answer_calls(vec![call("STOP", 1)]), refused);
    let mode = |battle: &Battle| battle.statistics()["vehicles"]["2"]["mode"].clone();
    for (command, wanted) in [
        ("STOP", "team_stop"),
        ("FOLLOWME", "team_follow"),
        ("TURNBACK", "team_turnback"),
        ("ATTACK", "team_attack"),
    ] {
        battle.answer_calls(vec![call(command, 2)]).unwrap();
        run(&mut battle, 60);
        assert_eq!(mode(&battle), wanted);
    }
    battle.answer_calls(Vec::new()).unwrap();
    run(&mut battle, 60);
    assert!(!mode(&battle).as_str().unwrap().starts_with("team_"));
}

#[test]
fn a_named_enemy_draws_the_gun_which_reaches_it() {
    let mut battle = taken(vec![
        entry(1, pose([0., -20.], 0.), None),
        entry(1, pose([0., 0.], 0.), Some(guard(0., 0.))),
        entry(2, pose([-10., 60.], 0.), Some(guard(-10., 60.))),
        entry(2, pose([10., 60.], 0.), Some(guard(10., 60.))),
    ]);
    battle.arm(PLAYER, 1, &fit(60_000_000)).unwrap();
    arm_crews(&mut battle, &fit(60_000_000));
    run(&mut battle, 60);
    let focus = |battle: &Battle| battle.actors[1].crew.as_ref().unwrap().focus();
    let other = 7 - focus(&battle).unwrap();
    let call = json!([{"command":"ATTACKENEMY", "issuer":1, "crews":[2], "target":other}]);
    battle
        .answer_calls(serde_json::from_value(call).unwrap())
        .unwrap();
    run(&mut battle, 30);
    assert_eq!(focus(&battle), Some(other));
}

/// What a whole battle costs and whether its crews get anywhere.
#[test]
#[ignore = "requires WOT_0922_BATTLE, WOT_0922_COLLISION, WOT_0922_ENVIRONMENT and WOT_0922_NAVIGATION"]
fn two_full_teams_fight_over_an_exported_map() {
    let path = |name: &str| std::env::var(name).unwrap();
    let open = |name: &str| std::fs::File::open(path(name)).unwrap();
    let world = crate::geometry::World::read(open("WOT_0922_COLLISION")).unwrap();
    let environment = crate::environment::Environment::read(open("WOT_0922_ENVIRONMENT"));
    let scene = CollisionScene::new(world, Some(environment.unwrap())).unwrap();
    let graph = Graph::read(open("WOT_0922_NAVIGATION")).unwrap();
    let roster = crate::manifest::battle(path("WOT_0922_BATTLE").as_ref(), Some(&graph)).unwrap();
    let mut battle = Battle::new(scene);
    battle.navigate(graph).unwrap();
    for entry in roster {
        battle.enlist(entry).unwrap();
    }
    battle.take(PLAYER, 1, "Player", None, None).unwrap();
    let mut gun = fit(3_000_000);
    gun.selection = battle.actors[0].entry.template.selection.clone();
    gun.spotting.as_mut().unwrap().camouflage = [0.25, 0.3];
    battle.arm(PLAYER, 1, &gun).unwrap();
    let crews: Vec<u32> = (2..=battle.actors.len() as u32).collect();
    for (place, role) in ["brawler", "flanker", "sniper", "scout"]
        .into_iter()
        .enumerate()
    {
        let mut traits = json!(traits());
        traits["dominant_role"] = json!(role);
        traits["roles"] = json!({(role):0.9, "support":0.4});
        let traits: Profile = serde_json::from_value(traits).unwrap();
        let ids: Vec<u32> = crews.iter().copied().skip(place).step_by(4).collect();
        battle
            .arm_crews(PLAYER, 1, &ids, &gun, &gunnery(), Some(&traits))
            .unwrap();
    }
    let seconds: u64 = path("WOT_0922_SECONDS").parse().unwrap();
    let (mut slowest, mut fired, mut hit) = (0., 0, 0);
    let started = std::time::Instant::now();
    for second in 0..seconds {
        let places = |battle: &Battle| -> Vec<Vec3> {
            let bodies = battle.actors.iter().map(|v| v.body.as_ref().unwrap());
            bodies.map(|body| body.pose().position).collect()
        };
        let before = places(&battle);
        for _ in 0..crate::TICK_HZ {
            let tick = std::time::Instant::now();
            for event in run(&mut battle, 1) {
                fired += usize::from(event["type"] == "projectile_launch");
                hit += usize::from(event["terminal"]["outcome"] == "vehicle");
                if event["type"] == "tank_fault" {
                    eprintln!("{event}");
                }
            }
            slowest = f64::max(slowest, tick.elapsed().as_secs_f64() * 1e3);
        }
        if second % 20 == 0 || battle.finished() {
            let after = places(&battle);
            eprintln!(
                "{second} s, {:.1} s spent, slowest tick {slowest:.1} ms, shots {fired}, hits {hit}",
                started.elapsed().as_secs_f64()
            );
            slowest = 0.;
            for (index, actor) in battle.actors.iter().enumerate() {
                let order = actor.crew.as_ref().and_then(|crew| crew.order());
                let moved = (after[index] - before[index]).length();
                let place = after[index].0;
                eprintln!(
                    "  {:2} team {} hp {:3.0}% ({:6.1} {:6.1}) {moved:4.1} m/s lane {:?} {} focus {:?}",
                    actor.id,
                    actor.entry.team,
                    actor.hull.as_ref().unwrap().health_share() * 100.,
                    place[0],
                    place[2],
                    actor.lane,
                    order.map_or("-".into(), |v| format!(
                        "{}{}",
                        v.mode.name(),
                        if v.hold { " hold" } else { "" }
                    )),
                    order.and_then(|v| v.target)
                );
            }
        }
        if battle.finished() {
            eprintln!("{:?}", battle.result);
            return;
        }
    }
}
