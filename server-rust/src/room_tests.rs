//! The room's battle: who captures, what interrupts it and how it ends.
use super::*;
use crate::{
    capture::Bases,
    tank::{Definition, handling_tests::flat_scene},
};

fn profile() -> Definition {
    let bytes = include_bytes!("../tests/fixtures/controlled-ms1-profile.json").as_slice();
    let pose = crate::shot_geometry::Pose {
        position: Vec3([25., 0., 25.]),
        yaw: 0.,
        pitch: 0.,
        roll: 0.,
        turret_yaw: 0.,
        gun_pitch: 0.,
    };
    Definition::read(bytes).unwrap().placed(pose).unwrap()
}

/// One armed tank inside the circle of the other team's base.
fn battle() -> (Room, Peer) {
    let profile = profile();
    // One far triangle without a map of its own; the room takes the scene below.
    let mut bytes = b"WOTCOLL4".to_vec();
    bytes.extend(1u64.to_le_bytes());
    let identity = serde_json::to_vec(&profile.map_identity).unwrap();
    bytes.extend((identity.len() as u32).to_le_bytes());
    bytes.extend(identity);
    for value in [500f32, -10., 500., 501., -10., 500., 500., -10., 501.] {
        bytes.extend(value.to_le_bytes());
    }
    bytes.extend([1u32, 0].map(u32::to_le_bytes).concat());
    let world = World::read(bytes.as_slice()).unwrap();
    let mut room = Room::new(world, None, None, None, None).unwrap();
    room.scene = flat_scene(&profile);
    room.tank_template = Some(profile.build().unwrap());
    let peer = Peer::default();
    let command = |value: Value| serde_json::from_value::<Command>(value).unwrap();
    room.command(
        7,
        &peer,
        command(json!({"type":"hello","protocol":PROTOCOL_VERSION,
            "client_build":CLIENT_BUILD,"name":"Invader"})),
    );
    room.command(
        7,
        &peer,
        command(json!({"type":"take_tank","request_id":1})),
    );
    let tank = room.tank.as_ref().unwrap();
    let place = tank.pose().position;
    room.bases = Some(Bases::new([
        place + Vec3([300., 0., 0.]),
        place + Vec3([0., 0., 49.]),
    ]));
    let selection = tank.snapshot()["selection"].clone();
    for _ in 0..crate::TICK_HZ {
        room.tick();
    }
    // A battle has not begun before its gun is ready.
    assert_eq!(room.bases.as_ref().unwrap().status()[1].invaders, 0);
    room.command(
        7,
        &peer,
        command(
            json!({"type":"tank_gun","request_id":2,"generation":1,"selection":selection,
            "definition":{"shells":[{"id":101,"ammunition":6,"speed":400.,"gravity":9.81,
                "max_distance":720.,"impact":{"kind":"ARMOR_PIERCING","caliber":37.,"damage":30.,
                "devices":30.,"piercing":[60.,60.]}}],"selected":0,"clip_size":1,"reload_us":1000,
                "clip_reload_us":1,"burst":{"count":1,"interval_us":0}}}),
        ),
    );
    let reply = peer.waiting().pop().unwrap();
    assert_eq!(reply["ok"], true, "{:?}", peer.waiting());
    (room, peer)
}

fn seconds(room: &mut Room, count: u32) {
    for _ in 0..count {
        room.tick = (room.tick / 30 + 1) * 30;
        room.advance_capture();
    }
}

#[test]
fn a_capture_is_interrupted_by_damage_and_ends_the_battle_when_full() {
    let (mut room, peer) = battle();
    seconds(&mut room, 40);
    assert_eq!(room.bases.as_ref().unwrap().status()[1].points, 40);
    assert_eq!(room.bases_snapshot().unwrap()["2"]["time_left"], 60.);
    room.interrupt_capture(OWN_ID);
    assert_eq!(room.bases.as_ref().unwrap().status()[1].points, 0);
    seconds(&mut room, 99);
    assert!(room.result.is_none());
    seconds(&mut room, 1);
    let result = json!(room.result);
    let told = peer.waiting().pop().unwrap();
    assert_eq!(told["type"], "battle_result");
    assert_eq!((&told["generation"], &told["result"]), (&json!(1), &result));
    assert_eq!(
        result,
        json!({"winner":1,"reason":"base captured","base_team":2})
    );
    // The tank stands still from now on and its gun stays silent.
    let fire = json!({"type":"tank_fire","request_id":3,"generation":1,"selected":0,
        "trigger":{"origin":[0.,2.,0.],"direction":[0.,0.,1.],"dispersion_angle":0.}});
    room.command(7, &peer, serde_json::from_value(fire).unwrap());
    assert!(room.projectiles.snapshot().is_empty());
    assert_eq!(peer.waiting().pop().unwrap()["code"], "battle_finished");
    let input = json!({"type":"tank_input","request_id":4,"generation":1,"sequence":1,
        "signals":1,"engine_enabled":true});
    room.command(7, &peer, serde_json::from_value(input).unwrap());
    let before = room.tank.as_ref().unwrap().pose().position;
    for _ in 0..60 {
        room.tick();
    }
    let moved = room.tank.as_ref().unwrap().pose().position - before;
    assert!(moved.length() < 0.05, "{moved:?}");
    assert_eq!(room.bases.as_ref().unwrap().status()[1].points, 100);
    // The next generation fights its own battle.
    let release = json!({"type":"release_tank","request_id":5,"generation":1});
    room.command(7, &peer, serde_json::from_value(release).unwrap());
    assert!(room.result.is_none());
    assert_eq!(room.bases.as_ref().unwrap().status()[1].points, 0);
}

#[test]
fn the_clock_starts_with_the_gun_and_ends_a_battle_without_a_winner() {
    let (mut room, peer) = battle();
    assert_eq!(room.ends_us, Some(room.time_us + 900_000_000));
    let shell = Launch {
        position: Vec3([25., 50., 25.]),
        velocity: Vec3([0., 100., 0.]),
        acceleration: Vec3([0., -9.81, 0.]),
        lifetime_us: 5_000_000,
    };
    room.projectiles.launch(7, 3, shell).unwrap();
    room.ends_us = Some(room.time_us + 100_000);
    room.tick();
    assert!(room.result.is_none() && room.projectiles.snapshot().len() == 1);
    for _ in 0..4 {
        room.tick();
    }
    let told = peer.waiting();
    let told = &told[told.len() - 2..];
    assert_eq!(told[0]["terminal"]["outcome"], "battle_finished");
    assert_eq!(
        told[1]["result"],
        json!({"winner":0,"reason":"battle_timeout","base_team":0})
    );
    assert!(room.projectiles.snapshot().is_empty());
}
