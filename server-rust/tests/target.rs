//! A synthetic box vehicle: known plates for flight, damage and ricochet ownership.
#[path = "support/box_target.rs"]
mod box_target;
use box_target::definition;
use serde_json::json;
use wot_offline_server::{
    armor::Verdict,
    collision::CollisionScene,
    critical::Extra,
    equipment::{Equipment, Kind, Kit},
    geometry::{Triangle, Vec3, World},
    projectile::{Event, Launch, Projectiles, RoundIdentity, Terminal, Warhead},
    talent::Talents,
    target::{Definition, Target},
};

fn target(armor: f64) -> Target {
    Definition::read(serde_json::to_vec(&definition(armor)).unwrap().as_slice())
        .unwrap()
        .build()
        .unwrap()
}

fn warhead(kind: &str) -> Warhead {
    let mut shell =
        json!({"kind":kind,"caliber":37.,"damage":30.,"devices":20.,"piercing":[34.,27.]});
    if kind == "HIGH_EXPLOSIVE" {
        shell["explosion"] = json!({"radius":2.,"damage_factor":0.5,
            "absorption_factor":0.5,"edge_damage_factor":0.15});
    }
    Warhead {
        shell: serde_json::from_value(shell).unwrap(),
        max_distance: 720.,
        max_lifetime_us: 20_000_000,
        range_origin: Vec3::default(),
        penetration_factor: 1.,
        rolled_damage: 30.9,
        critical_seed: 1,
    }
}

fn wall(z: f64) -> CollisionScene {
    let vertices = [
        Vec3([-90., -90., z]),
        Vec3([90., -90., z]),
        Vec3([0., 90., z]),
    ];
    let triangle = Triangle {
        vertices,
        instance_id: 1,
        material_flags: 0,
    };
    CollisionScene::new(World::new(vec![triangle]).unwrap(), None).unwrap()
}

fn launch(projectiles: &mut Projectiles, origin: [f64; 3], velocity: [f64; 3], warhead: Warhead) {
    projectiles
        .launch_round(
            1,
            1,
            Launch {
                position: Vec3(origin),
                velocity: Vec3(velocity),
                acceleration: Vec3::default(),
                lifetime_us: 1_800_000,
            },
            RoundIdentity {
                generation: 1,
                shell_id: 10,
            },
            warhead,
        )
        .unwrap();
}

fn fly(
    scene: &mut CollisionScene,
    target: &mut Target,
    origin: [f64; 3],
    velocity: [f64; 3],
    warhead: Warhead,
    step_us: u64,
) -> Vec<Event> {
    let mut projectiles = Projectiles::default();
    launch(&mut projectiles, origin, velocity, warhead);
    let mut events = Vec::new();
    while !projectiles.snapshot().is_empty() {
        events.extend(projectiles.advance_against(step_us, scene, &mut [target]));
    }
    events
}

fn terminal(events: &[Event]) -> &Terminal {
    let Some(Event::Terminal(terminal)) = events.last() else {
        panic!("no terminal")
    };
    terminal
}

const AHEAD: [f64; 3] = [0., 0., 400.];

#[test]
fn penetrations_damage_once_until_the_wreck_only_stops_shells() {
    let mut scene = wall(200.);
    let mut target = target(16.);
    let mut revisions = Vec::new();
    for expected in [70, 40, 10, 0] {
        let events = fly(
            &mut scene,
            &mut target,
            [0., 2., 0.],
            AHEAD,
            warhead("ARMOR_PIERCING"),
            33_333,
        );
        assert_eq!(events.len(), 1);
        let end = terminal(&events);
        assert_eq!(end.outcome, "vehicle");
        let impact = end.impact.as_ref().unwrap();
        assert_eq!(impact.verdict, Verdict::Pierced);
        assert_eq!(impact.component_name, "vehicleHull");
        assert_eq!(impact.armor, Some(16.));
        assert_eq!(impact.health, expected);
        assert_eq!(impact.damage, if expected == 0 { 10 } else { 30 });
        assert!((end.position.0[2] - 48.).abs() < 1e-9);
        assert!((end.age_us - 120_000.).abs() < 1e-3);
        revisions.push(impact.revision);
    }
    assert!(revisions.windows(2).all(|pair| pair[0] < pair[1]));
    assert!(!target.alive());
    let events = fly(
        &mut scene,
        &mut target,
        [0., 2., 0.],
        AHEAD,
        warhead("ARMOR_PIERCING"),
        33_333,
    );
    let impact = terminal(&events).impact.as_ref().unwrap();
    assert!(impact.wreck);
    assert_eq!((impact.damage, impact.health), (0, 0));
    target.reset();
    assert_eq!(target.snapshot()["health"], 100);
    // A shell which misses the vehicle still reaches the scenery behind it.
    let events = fly(
        &mut scene,
        &mut target,
        [5., 2., 0.],
        AHEAD,
        warhead("ARMOR_PIERCING"),
        33_333,
    );
    assert_eq!(terminal(&events).outcome, "hit");
    assert!(terminal(&events).impact.is_none());
}

#[test]
fn only_a_fixed_turret_may_have_no_collision_of_its_own() {
    let without = |name: &str| {
        let mut value = definition(16.);
        value["armor"]["components"][name]["triangles"] = json!([]);
        Definition::read(serde_json::to_vec(&value).unwrap().as_slice())
            .unwrap()
            .build()
    };
    for name in ["chassis", "hull", "gun"] {
        assert!(without(name).is_err(), "{name}");
    }
    let mut target = without("turret").unwrap();
    fly(
        &mut wall(200.),
        &mut target,
        [0., 2., 0.],
        AHEAD,
        warhead("ARMOR_PIERCING"),
        33_333,
    );
    assert_eq!(target.health(), 70);
}

#[test]
fn nearer_scenery_and_thick_or_out_of_range_plates_keep_the_health() {
    let mut protected = target(16.);
    let events = fly(
        &mut wall(40.),
        &mut protected,
        [0., 2., 0.],
        AHEAD,
        warhead("ARMOR_PIERCING"),
        100_000,
    );
    assert_eq!(terminal(&events).outcome, "hit");
    let mut thick = target(35.);
    let events = fly(
        &mut wall(200.),
        &mut thick,
        [0., 2., 0.],
        AHEAD,
        warhead("ARMOR_PIERCING"),
        1_000_000,
    );
    let impact = terminal(&events).impact.as_ref().unwrap();
    assert_eq!(impact.verdict, Verdict::Resisted);
    // Straight range falls from the frozen source vehicle, not the muzzle.
    let mut far = warhead("ARMOR_PIERCING");
    far.range_origin = Vec3([0., 2., -452.]);
    let mut medium = target(30.);
    let events = fly(
        &mut wall(200.),
        &mut medium,
        [0., 2., 0.],
        AHEAD,
        far,
        33_333,
    );
    let impact = terminal(&events).impact.as_ref().unwrap();
    assert_eq!(impact.verdict, Verdict::Resisted);
    assert!((impact.piercing.unwrap() - 27.).abs() < 1e-9);
    for snapshot in [protected, thick, medium].map(|t| t.snapshot()) {
        assert_eq!(snapshot["health"], 100);
    }
}

#[test]
fn a_track_spends_penetration_before_the_hull_behind_it() {
    // From the side: 5 mm track, then the hull plate at a right angle.
    let side = [400., 0., 0.];
    for (armor, expected) in [(28., Verdict::Pierced), (30., Verdict::Resisted)] {
        let mut target = target(armor);
        let events = fly(
            &mut wall(200.),
            &mut target,
            [-50., 1.5, 50.],
            side,
            warhead("ARMOR_PIERCING"),
            33_333,
        );
        // Above the track: the full 34 mm reach the hull.
        let open = terminal(&events).impact.as_ref().unwrap();
        assert_eq!((open.component, open.verdict), (1, Verdict::Pierced));
        let mut shell = warhead("ARMOR_PIERCING");
        shell.shell.caliber = 60.; // Ten calibres span the 0.5 m to the hull.
        // Rises from the track's outer face at y < 1 to the hull above it.
        let mut low = Projectiles::default();
        launch(&mut low, [-50., 0.4975, 50.], [400., 4.12, 0.], shell);
        let mut events = Vec::new();
        while events.is_empty() {
            events = low.advance_against(33_333, &mut wall(200.), &mut [&mut target]);
        }
        let impact = terminal(&events).impact.as_ref().unwrap();
        assert_eq!((impact.component, impact.verdict), (1, expected));
        assert!((impact.piercing.unwrap() - 29.).abs() < 1e-2);
    }
}

#[test]
fn one_ricochet_reflects_the_shell_and_retains_its_identity() {
    let mut scene = wall(200.);
    // The hull side is 80 degrees off the shell; 37 mm does not overmatch 16.
    let angle = 80f64.to_radians();
    let mut results = Vec::new();
    for step in [33_333, 1_000_000] {
        let mut target = target(16.);
        let velocity = [400. * angle.cos(), 0., 400. * angle.sin()];
        let origin = [-1. - 48. * angle.cos(), 2.5, 50. - 48. * angle.sin()];
        let events = fly(
            &mut scene,
            &mut target,
            origin,
            velocity,
            warhead("ARMOR_PIERCING"),
            step,
        );
        assert_eq!(events.len(), 2);
        let Event::Ricochet(ricochet) = &events[0] else {
            panic!("no ricochet")
        };
        assert_eq!(ricochet.impact.verdict, Verdict::Ricochet);
        assert_eq!(ricochet.impact.damage, 0);
        assert_eq!(ricochet.projectile.id, terminal(&events).id);
        let reflected = ricochet.projectile.velocity;
        assert!((reflected.0[0] + velocity[0]).abs() < 1e-9);
        assert!((reflected.0[2] - velocity[2]).abs() < 1e-9);
        assert_eq!(terminal(&events).outcome, "hit");
        let position = terminal(&events).position;
        assert!((position.0[2] - 200.).abs() < 1e-9);
        assert!((position.0[0] + 1. + 150. * angle.cos() / angle.sin()).abs() < 0.01);
        assert_eq!(target.snapshot()["health"], 100);
        results.push(position);
    }
    // The late update cannot change the continuation.
    assert!((results[0] - results[1]).length() < 1e-3);
}

#[test]
fn explosive_shells_damage_by_plate_and_by_reachable_blast() {
    let mut scene = wall(200.);
    let strike = |armor, origin, velocity, scene: &mut CollisionScene| {
        let mut target = target(armor);
        let events = fly(
            scene,
            &mut target,
            origin,
            velocity,
            warhead("HIGH_EXPLOSIVE"),
            33_333,
        );
        terminal(&events).clone()
    };
    let through = strike(20., [0., 2., 0.], AHEAD, &mut scene);
    assert_eq!(through.impact.unwrap().damage, 30);
    // Not pierced: 30 * 0.5 - 40 * 0.5 is absorbed; 20 mm less piercing leaves 5.
    let absorbed = strike(40., [0., 2., 0.], AHEAD, &mut scene).impact.unwrap();
    assert_eq!((absorbed.verdict, absorbed.damage), (Verdict::Resisted, 0));
    let mut weak = warhead("HIGH_EXPLOSIVE");
    weak.penetration_factor = 0.5;
    let mut soft = target(20.);
    let events = fly(&mut scene, &mut soft, [0., 2., 0.], AHEAD, weak, 33_333);
    assert_eq!(terminal(&events).impact.as_ref().unwrap().damage, 5);
    // A liner of 1.3 absorbs 13 of the 15 instead of 10.
    let mut lined = target(20.);
    lined.trust(Talents {
        spall: 1.3,
        ..Default::default()
    });
    let events = fly(&mut scene, &mut lined, [0., 2., 0.], AHEAD, weak, 33_333);
    assert_eq!(terminal(&events).impact.as_ref().unwrap().damage, 2);
    // Past the hull into a wall one metre behind it: the burst faces the rear.
    let behind = strike(2., [0.9, 3.05, 0.], AHEAD, &mut wall(53.));
    assert_eq!(behind.outcome, "hit");
    let splash = behind.impact.unwrap();
    assert!(splash.splash);
    assert!((1..=8).contains(&splash.damage), "{}", splash.damage);
    // The same burst distance on the far side of a wall is shielded by it.
    assert!(
        strike(2., [0., 2., 0.], AHEAD, &mut wall(47.))
            .impact
            .is_none()
    );
    assert!(
        strike(2., [0., 2., 0.], AHEAD, &mut wall(40.))
            .impact
            .is_none()
    );
}

/// A closed box of one interior device in component-local metres.
fn zone(extra: &str, component: &str, low: [f64; 3], high: [f64; 3]) -> serde_json::Value {
    let corner = |i: usize| -> [f64; 3] {
        std::array::from_fn(|axis| if (i >> axis) & 1 == 1 { high } else { low }[axis])
    };
    json!({"extra":extra,"component":component,"chances":[1.,1.],"pieces":[{
        "vertices":(0..8).map(corner).collect::<Vec<_>>(),
        // Outward faces, so every sign is the same.
        "triangles":[[0,2,3],[0,3,1],[4,5,7],[4,7,6],[0,1,5],[0,5,4],
            [2,6,7],[2,7,3],[0,4,6],[0,6,2],[1,3,7],[1,7,5]],
        "orientations":vec![1; 12]}]})
}

fn target_with(armor: f64, zones: &[serde_json::Value]) -> Target {
    let mut value = definition(armor);
    value["armor"]["internals"]["zones"] = json!(zones);
    Definition::read(serde_json::to_vec(&value).unwrap().as_slice())
        .unwrap()
        .build()
        .unwrap()
}

fn shoot(target: &mut Target, origin: [f64; 3], kind: &str) -> wot_offline_server::target::Impact {
    let events = fly(
        &mut wall(200.),
        target,
        origin,
        AHEAD,
        warhead(kind),
        33_333,
    );
    let Some(Event::Terminal(end)) = events.into_iter().last() else {
        panic!("no terminal")
    };
    end.impact.unwrap()
}

#[test]
fn only_a_shell_which_got_through_reaches_the_crew_within_ten_calibres() {
    // The front plate is at z = 48; the shell is spent 0.37 m behind it.
    let near = zone("driverHealth", "hull", [-0.5, 0.5, -1.9], [0.5, 1.5, -1.7]);
    let deep = zone("engineHealth", "hull", [-0.5, 0.5, -1.5], [0.5, 1.5, -1.]);
    let zones = [near, deep];
    let mut open = target_with(16., &zones);
    let impact = shoot(&mut open, [0., 2., 0.], "ARMOR_PIERCING");
    assert_eq!(
        json!(impact.critical),
        json!([{"kind":"crew","name":"driverHealth","out":true}])
    );
    let state = open.condition();
    assert_eq!(state["critical"]["crew_out"], json!(["driverHealth"]));
    assert_eq!(open.factors().mobility, 0.57 / (0.57 + 0.43 * 1.1));
    // Food and ventilation leave with him: he still works at 0.57 of the norm.
    open.raise_crew(15.);
    let raised = 0.57 / (0.57 + 0.43 * 1.1 * 1.15);
    assert!((open.factors().mobility - raised).abs() < 1e-12);
    let published = &open.condition()["critical"]["factors"]["mobility"];
    assert!((published.as_f64().unwrap() - raised).abs() < 1e-12);
    assert_eq!(open.twin(1, 1).factors().mobility, 1.);
    // Without the commander the gunner keeps the increase but not his tenth.
    let commander = zone(
        "commanderHealth",
        "hull",
        [-0.5, 0.5, -1.9],
        [0.5, 1.5, -1.7],
    );
    let mut led = target_with(16., &[commander]);
    led.raise_crew(15.);
    shoot(&mut led, [0., 2., 0.], "ARMOR_PIERCING");
    let expected = (0.57 + 0.43 * 1.15) / (0.57 + 0.43 * 1.1 * 1.15);
    assert!((led.factors().mobility - expected).abs() < 1e-12);
    // The same crewman is not knocked out twice.
    let again = shoot(&mut open, [0., 2., 0.], "ARMOR_PIERCING");
    assert!(again.critical.is_empty());
    for (armor, kind) in [(35., "ARMOR_PIERCING"), (60., "HOLLOW_CHARGE")] {
        let mut shut = target_with(armor, &zones);
        assert!(shoot(&mut shut, [0., 2., 0.], kind).critical.is_empty());
    }
    // A burst enters from the plate it reached, also without piercing it.
    let mut blasted = target_with(20., &zones);
    let impact = shoot(&mut blasted, [0., 2., 0.], "HIGH_EXPLOSIVE");
    assert!(impact.damage > 0 && impact.critical.len() == 1);
}

#[test]
fn interior_crew_turns_with_the_turret() {
    // Just behind the turret plate which faces the shooter at yaw zero.
    let man = zone(
        "commanderHealth",
        "turret",
        [-0.1, 0.2, -0.45],
        [0.1, 0.8, -0.2],
    );
    for (yaw, struck) in [(0., true), (std::f64::consts::FRAC_PI_2, false)] {
        let mut target = target_with(16., std::slice::from_ref(&man));
        target.lay([yaw, 0.]);
        let impact = shoot(&mut target, [0., 3.5, 0.], "ARMOR_PIERCING");
        assert_eq!(impact.component_name, "vehicleTurret");
        assert_eq!(impact.critical.len(), usize::from(struck), "{yaw}");
    }
}

#[test]
fn a_detonated_rack_destroys_the_vehicle_and_leaves_nothing_burning() {
    let rack = zone("ammoBayHealth", "hull", [-0.5, 0.5, -1.9], [0.5, 1.5, -1.7]);
    let mut value = definition(16.);
    value["armor"]["max_health"] = json!(5000);
    value["armor"]["internals"]["zones"] = json!([rack]);
    value["armor"]["internals"]["devices"]["ammoBayHealth"] =
        json!({"max_health":40,"regen_health":20});
    let mut target = Definition::read(serde_json::to_vec(&value).unwrap().as_slice())
        .unwrap()
        .build()
        .unwrap();
    let mut seen = Vec::new();
    while target.alive() {
        let impact = shoot(&mut target, [0., 2., 0.], "ARMOR_PIERCING");
        seen.extend(impact.critical.iter().map(|change| json!(change)));
        if !target.alive() {
            assert!(impact.damage > 4000);
        }
    }
    assert_eq!(seen.last().unwrap(), &json!({"kind":"ammo_rack"}));
    let state = target.condition();
    assert_eq!(state["critical"]["burning"], false);
    assert_eq!(state["critical"]["crew_out"].as_array().unwrap().len(), 2);
    assert!(target.recover(60_000_000).is_empty());
    target.reset();
    assert_eq!(target.condition()["critical"]["destroyed"], json!([]));
}

#[test]
fn a_burning_tank_loses_health_each_second_until_the_fire_dies() {
    let tank = zone(
        "fuelTankHealth",
        "hull",
        [-0.5, 0.5, -1.9],
        [0.5, 1.5, -1.7],
    );
    let mut value = definition(16.);
    value["armor"]["max_health"] = json!(1000);
    value["armor"]["internals"]["zones"] = json!([tank]);
    value["armor"]["internals"]["devices"]["fuelTankHealth"] =
        json!({"max_health":10,"regen_health":5});
    let mut target = Definition::read(serde_json::to_vec(&value).unwrap().as_slice())
        .unwrap()
        .build()
        .unwrap();
    let impact = shoot(&mut target, [0., 2., 0.], "ARMOR_PIERCING");
    assert_eq!(
        json!(impact.critical)[1],
        json!({"kind":"fire","burning":true})
    );
    let health = impact.health;
    let mut losses = Vec::new();
    for _ in 0..24 {
        losses.extend(target.recover(500_000));
    }
    let burned: u32 = losses.iter().map(|loss| loss.damage).sum();
    assert_eq!(burned, 10 * 50);
    let last = losses.last().unwrap();
    assert_eq!((last.cause, last.health), ("fire", health - burned));
    assert_eq!(
        json!(last.critical),
        json!([{"kind":"device","name":"fuelTankHealth","old_state":"destroyed",
            "state":"critical"},{"kind":"fire","burning":false}])
    );
}

fn kit(id: u32, kind: Kind) -> Kit {
    Kit {
        id,
        kind,
        uses: Some(1),
        cooldown_us: 90_000_000,
        automatic: false,
        whole: false,
        bonus: 0.,
        fire_chance: 1.,
        power: 1.,
        engine_wear: 0.,
        stun_resistance: [0.; 2],
    }
}

#[test]
fn a_toolbox_and_conscious_repairmen_shorten_a_repair_and_its_bar() {
    use wot_offline_server::critical::{Extra, Repair};
    let radio = zone("radioHealth", "hull", [-0.5, 0.5, -1.9], [0.5, 1.5, -1.8]);
    let man = zone("driverHealth", "hull", [-0.5, 0.5, -1.8], [0.5, 1.5, -1.7]);
    let wounded = |zones: &[serde_json::Value], repair: Repair| {
        let mut value = definition(16.);
        value["armor"]["max_health"] = json!(5000);
        value["armor"]["internals"]["zones"] = json!(zones);
        value["armor"]["internals"]["devices"]["radioHealth"] =
            json!({"max_health":10,"regen_health":5});
        let mut target = Definition::read(serde_json::to_vec(&value).unwrap().as_slice())
            .unwrap()
            .build()
            .unwrap();
        target.repair_with(repair);
        shoot(&mut target, [0., 2., 0.], "ARMOR_PIERCING");
        target
    };
    let skilled = Repair {
        device: 1.25,
        skill: [(Extra::Driver, 0.2), (Extra::Commander, 0.4)].into(),
    };
    skilled.validate().unwrap();
    let radio_only = [radio.clone()];
    let both = [radio, man];
    // A knocked out driver takes only his own share of the skill along.
    for (zones, repair, speed) in [
        (&radio_only[..], Repair::default(), 1.),
        (&radio_only[..], skilled.clone(), 1.25 * 1.6),
        (&both[..], skilled, 1.25 * 1.4),
    ] {
        let mut target = wounded(zones, repair);
        let left = |target: &Target| {
            target.condition()["critical"]["repairs"]["radioHealth"][1]
                .as_f64()
                .unwrap()
        };
        assert!((left(&target) - 21.6 / speed).abs() < 1e-9);
        assert!(target.recover(5_000_000).is_empty());
        assert!((left(&target) - (21.6 / speed - 5.)).abs() < 1e-9);
        let rest = ((21.6 / speed - 5.) * 1e6) as u64;
        assert!(target.recover(rest - 1_000).is_empty());
        assert_eq!(target.recover(2_000)[0].cause, "repair");
    }
    for (device, share) in [(0.5, 0.1), (1., 1.5), (f64::NAN, 0.1)] {
        let repair = Repair {
            device,
            skill: [(Extra::Driver, share)].into(),
        };
        assert_eq!(repair.validate(), Err("invalid_repair"));
    }
}

#[test]
fn an_armorer_and_an_eagle_eye_work_with_damaged_modules() {
    let gun = zone("gunHealth", "hull", [-0.5, 0.5, -1.9], [0.5, 1.5, -1.8]);
    let optics = zone(
        "surveyingDeviceHealth",
        "hull",
        [-0.5, 0.5, -1.8],
        [0.5, 1.5, -1.7],
    );
    let mut value = definition(16.);
    value["armor"]["max_health"] = json!(5000);
    value["armor"]["internals"]["zones"] = json!([gun, optics]);
    let devices = &mut value["armor"]["internals"]["devices"];
    devices["gunHealth"] = json!({"max_health":28,"regen_health":20});
    devices["surveyingDeviceHealth"] = json!({"max_health":10,"regen_health":5});
    let bytes = serde_json::to_vec(&value).unwrap();
    let mut target = Definition::read(bytes.as_slice()).unwrap().build().unwrap();
    target.trust(Talents {
        gunsmith: [(Extra::Gunner1, 0.8)].into(),
        optics: [(Extra::Commander, 1.2)].into(),
        ..Default::default()
    });
    let whole = target.factors();
    assert_eq!((whole.dispersion, whole.vision), (1., 1.));
    shoot(&mut target, [0., 2., 0.], "ARMOR_PIERCING");
    let state = &target.condition()["critical"];
    assert_eq!(state["critical"], json!(["gunHealth"]));
    assert_eq!(state["destroyed"], json!(["surveyingDeviceHealth"]));
    let skilled = target.factors();
    target.trust(Talents::default());
    let plain = target.factors();
    assert!(plain.dispersion > 1. && plain.vision < 1.);
    assert!((skilled.dispersion / plain.dispersion - 0.8).abs() < 1e-12);
    assert!((skilled.vision / plain.vision - 1.2).abs() < 1e-12);
}

#[test]
fn a_reinforced_module_outlives_the_same_hit_on_the_own_vehicle_only() {
    use wot_offline_server::critical::Extra;
    let radio = zone("radioHealth", "hull", [-0.5, 0.5, -1.9], [0.5, 1.5, -1.8]);
    let mut value = definition(16.);
    value["armor"]["max_health"] = json!(5000);
    value["armor"]["internals"]["zones"] = json!([radio]);
    value["armor"]["internals"]["devices"]["radioHealth"] =
        json!({"max_health":10,"regen_health":5});
    let bytes = serde_json::to_vec(&value).unwrap();
    let target = Definition::read(bytes.as_slice()).unwrap().build().unwrap();
    let mut own = target.twin(1, 7);
    own.reinforce(&[(Extra::Radio, 10.)].into());
    for (mut vehicle, broken) in [(target, true), (own, false)] {
        shoot(&mut vehicle, [0., 2., 0.], "ARMOR_PIERCING");
        let repairs = &vehicle.condition()["critical"]["repairs"];
        assert_eq!(repairs["radioHealth"].is_array(), broken, "{repairs}");
    }
}

#[test]
fn a_first_aid_kit_returns_the_chosen_crewman_once() {
    let man = zone("driverHealth", "hull", [-0.5, 0.5, -1.9], [0.5, 1.5, -1.7]);
    let mut target = target_with(16., &[man]);
    let driver = Some(Extra::Driver);
    assert_eq!(
        target.use_equipment(7, driver, None).unwrap_err(),
        "equipment_not_mounted"
    );
    target.equip(Equipment::new(&[kit(7, Kind::Medkit)]).unwrap());
    assert_eq!(
        target.use_equipment(7, driver, None).unwrap_err(),
        "equipment_not_needed"
    );
    shoot(&mut target, [0., 2., 0.], "ARMOR_PIERCING");
    for missing in [None, Some(Extra::Commander)] {
        assert_eq!(
            target.use_equipment(7, missing, None).unwrap_err(),
            "equipment_not_needed"
        );
    }
    let used = target.use_equipment(7, driver, None).unwrap();
    assert_eq!((used.cause, used.damage), ("equipment", 0));
    assert_eq!(
        json!(used.critical),
        json!([{"kind":"crew","name":"driverHealth","out":false}])
    );
    assert_eq!(target.factors().mobility, 1.);
    assert_eq!(
        target.condition()["equipment"],
        json!([{"id":7,"uses":0,"cooldown_us":90_000_000,"active":false}])
    );
    shoot(&mut target, [0., 2., 0.], "ARMOR_PIERCING");
    assert_eq!(
        target.use_equipment(7, driver, None).unwrap_err(),
        "equipment_not_ready"
    );
    while target.alive() {
        shoot(&mut target, [0., 2., 0.], "ARMOR_PIERCING");
    }
    assert_eq!(
        target.use_equipment(7, driver, None).unwrap_err(),
        "tank_destroyed"
    );
    target.reset();
    assert_eq!(target.condition()["equipment"], json!([]));
}

#[test]
fn an_automatic_extinguisher_stops_a_fire_before_it_costs_health() {
    let tank = zone(
        "fuelTankHealth",
        "hull",
        [-0.5, 0.5, -1.9],
        [0.5, 1.5, -1.7],
    );
    let mut value = definition(16.);
    value["armor"]["internals"]["zones"] = json!([tank]);
    value["armor"]["internals"]["devices"]["fuelTankHealth"] =
        json!({"max_health":10,"regen_health":5});
    let mut target = Definition::read(serde_json::to_vec(&value).unwrap().as_slice())
        .unwrap()
        .build()
        .unwrap();
    let extinguisher = Kit {
        automatic: true,
        ..kit(9, Kind::Extinguisher)
    };
    target.equip(Equipment::new(&[extinguisher]).unwrap());
    shoot(&mut target, [0., 2., 0.], "ARMOR_PIERCING");
    assert_eq!(
        target.use_equipment(9, None, None).unwrap_err(),
        "equipment_automatic_only"
    );
    let results = target.recover(2_000_000);
    assert_eq!(results.len(), 1);
    assert_eq!((results[0].cause, results[0].damage), ("equipment", 0));
    assert_eq!(
        json!(results[0].critical)[1],
        json!({"kind":"fire","burning":false})
    );
    assert_eq!(target.condition()["critical"]["burning"], false);
}

#[test]
fn fuel_adds_power_and_a_limiter_only_while_it_wears_the_engine() {
    let fuel = Kit {
        uses: None,
        power: 1.05,
        ..kit(6, Kind::Fuel)
    };
    let limiter = Kit {
        uses: None,
        power: 1.1,
        engine_wear: 1.5,
        ..kit(12, Kind::RpmLimiter)
    };
    let mut target = target_with(16., &[]);
    let food = Kit {
        uses: None,
        ..kit(11, Kind::Stimulator)
    };
    target.equip(Equipment::new(&[fuel, limiter, food]).unwrap());
    assert_eq!(target.engine_power(), 1.05);
    for (id, active, code) in [
        (6, None, "equipment_automatic_only"),
        (6, Some(true), "equipment_not_needed"),
        (11, None, "equipment_automatic_only"),
        (12, None, "equipment_not_needed"),
        (12, Some(false), "equipment_not_needed"),
        (7, Some(true), "equipment_not_mounted"),
    ] {
        assert_eq!(target.use_equipment(id, None, active).unwrap_err(), code);
    }
    assert!(target.recover(60_000_000).is_empty());
    target.use_equipment(12, None, Some(true)).unwrap();
    assert_eq!(target.engine_power(), 1.05 * 1.1);
    assert_eq!(target.condition()["equipment"][1]["active"], true);
    // 100 health at 1.5 each second: damaged at half, broken at zero, no fire.
    let engine = |old: &str, state: &str| json!([{"kind":"device","name":"engineHealth","old_state":old,"state":state}]);
    assert!(target.recover(33_000_000).is_empty());
    let worn = target.recover(1_000_000);
    assert_eq!((worn[0].cause, worn[0].damage), ("equipment", 0));
    assert_eq!(json!(worn[0].critical), engine("normal", "critical"));
    target.use_equipment(12, None, Some(false)).unwrap();
    assert_eq!(target.engine_power(), 1.05);
    assert!(target.recover(60_000_000).is_empty());
    target.use_equipment(12, None, Some(true)).unwrap();
    assert!(target.recover(32_000_000).is_empty());
    assert_eq!(
        json!(target.recover(1_000_000)[0].critical),
        engine("critical", "destroyed")
    );
    assert_eq!(target.factors().mobility, 0.);
    assert_eq!(target.condition()["critical"]["burning"], false);
}

fn stunning(radius: f64) -> Warhead {
    let mut warhead = warhead("HIGH_EXPLOSIVE");
    warhead.shell.stun = Some(
        serde_json::from_value(json!({"radius":radius,"duration":20.,"strength":1.,
            "guaranteed_duration":0.5,"damage_duration":0.5,
            "guaranteed_effect":0.75,"damage_effect":0.25,"minimum":5.,
            "effects":{"mobility":0.7,"speed":0.75,"traverse":0.8,"turret_speed":0.6,
                "vision":0.75,"reload":1.5,"aiming_time":1.5,"dispersion":1.75,
                "bloom_movement":1.5,"bloom_rotation":1.5,"bloom_turret":1.5}}))
        .unwrap(),
    );
    assert!(warhead.shell.valid());
    warhead
}

fn hit_with(
    target: &mut Target,
    warhead: Warhead,
    origin: [f64; 3],
    wall_z: f64,
) -> Option<wot_offline_server::target::Impact> {
    let events = fly(&mut wall(wall_z), target, origin, AHEAD, warhead, 33_333);
    terminal(&events).impact.clone()
}

#[test]
fn artillery_stuns_a_crew_by_hits_which_take_no_health_too() {
    // Through the plate: the whole damage, so the whole duration and strength.
    let mut pierced = target(20.);
    let front = [0., 2., 0.];
    let impact = hit_with(&mut pierced, stunning(2.), front, 200.).unwrap();
    assert_eq!((impact.damage, impact.stun_us), (30, Some(20_000_000)));
    let factors = pierced.factors();
    assert_eq!((factors.reload, factors.mobility), (1.5, 0.7));
    assert_eq!((factors.turret_speed, factors.gun_speed), (0.6, 0.6));
    assert_eq!((factors.speed, factors.traverse), (0.75, 0.8));
    let shown = pierced.condition();
    assert_eq!(shown["stun"], json!({"id":1,"remaining_us":20_000_000}));
    assert_eq!(shown["critical"]["factors"]["dispersion"], 1.75);
    assert!(pierced.recover(19_999_999).is_empty());
    assert_eq!(pierced.factors().reload, 1.5);
    pierced.recover(1);
    assert_eq!(pierced.factors().reload, 1.);
    assert!(pierced.condition()["stun"].is_null());
    // Absorbed by the plate: the guaranteed half.
    let mut armored = target(40.);
    let impact = hit_with(&mut armored, stunning(2.), front, 200.).unwrap();
    assert_eq!((impact.damage, impact.stun_us), (0, Some(10_000_000)));
    assert!((armored.factors().reload - 1.375).abs() < 1e-12);
    // A burst behind a thick rear plate takes nothing either, and still stuns.
    let over = [0.9, 3.05, 0.];
    let mut thick = target(2.);
    let light = hit_with(&mut thick, stunning(2.), over, 53.).unwrap();
    assert!(light.splash && light.damage > 0 && light.stun_us.unwrap() > 10_000_000);
    let mut weak = stunning(2.);
    weak.rolled_damage = 1.;
    let mut near = target(2.);
    let revision = near.condition()["revision"].as_u64().unwrap();
    let impact = hit_with(&mut near, weak, over, 53.).unwrap();
    assert!(impact.splash && impact.critical.is_empty());
    assert_eq!(
        (impact.verdict, impact.damage, impact.stun_us),
        (Verdict::Resisted, 0, Some(10_000_000))
    );
    assert!(impact.revision > revision);
    // Outside the stun radius a harmless burst is not reported.
    let mut weak = stunning(0.1);
    weak.rolled_damage = 1.;
    assert!(hit_with(&mut target(2.), weak, over, 53.).is_none());
}

#[test]
fn resistance_first_aid_and_death_end_a_stun() {
    let front = [0., 2., 0.];
    let mut guarded = target(40.);
    guarded.resist_stun([0.1, 0.]);
    let small = Kit {
        stun_resistance: [0.05, 0.],
        ..kit(7, Kind::Medkit)
    };
    guarded.equip(Equipment::new(&[small]).unwrap());
    let impact = hit_with(&mut guarded, stunning(2.), front, 200.).unwrap();
    assert_eq!(impact.stun_us, Some(8_500_000));
    // Stock names the commander when nobody is out.
    let used = guarded
        .use_equipment(7, Some(Extra::Commander), None)
        .unwrap();
    assert!(used.critical.is_empty());
    assert!(guarded.condition()["stun"].is_null());
    assert_eq!(guarded.factors().reload, 1.);
    // The spent kit protects no longer.
    let impact = hit_with(&mut guarded, stunning(2.), front, 200.).unwrap();
    assert_eq!(impact.stun_us, Some(9_000_000));
    let mut dying = target(20.);
    for _ in 0..3 {
        hit_with(&mut dying, stunning(2.), front, 200.);
        assert!(dying.factors().reload > 1.);
    }
    let last = hit_with(&mut dying, stunning(2.), front, 200.).unwrap();
    assert_eq!((last.health, last.stun_us), (0, None));
    assert!(dying.condition()["stun"].is_null());
}

#[test]
fn malformed_consumables_are_refused() {
    let good = kit(1, Kind::Repairkit);
    assert!(Equipment::new(&[good, kit(2, Kind::Medkit)]).is_ok());
    for bad in [
        vec![good, good],
        vec![Kit {
            uses: Some(0),
            ..good
        }],
        vec![Kit { bonus: -1., ..good }],
        vec![Kit {
            fire_chance: f64::NAN,
            ..good
        }],
        vec![Kit { power: 0., ..good }],
        vec![Kit {
            engine_wear: f64::NAN,
            ..good
        }],
        vec![Kit {
            stun_resistance: [1.1, 0.],
            ..good
        }],
        (1..5).map(|id| Kit { id, ..good }).collect(),
    ] {
        assert!(Equipment::new(&bad).is_err());
    }
}
