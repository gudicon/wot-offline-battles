//! Stock crush-gate and hull-contact references, then a complete machine and
//! shells against one destructible object.
use super::*;
use crate::{
    geometry::BROKEN_INSTANCE,
    projectile::{Event, Launch, Projectiles, RoundIdentity, Terminal, Warhead},
    shot_geometry::Pose,
    tank::{Definition, Limits, Session, handling_tests::instance_scene},
};
use serde_json::{Value, json};

const FENCE_FLAGS: u32 = 0x4783;
const SOLID: u32 = 0x6f00;

#[derive(Deserialize)]
struct Gate {
    module: bool,
    health: i64,
    correction: f64,
    mass: f64,
    speed: f64,
    breaks: bool,
}

#[derive(Deserialize)]
struct Contact {
    position: Vec3,
    yaw: f64,
    half: [f64; 3],
    travel: Vec3,
    center: Vec3,
    half_axes: [Vec3; 3],
    touches: bool,
}

#[derive(Deserialize)]
struct Reference {
    #[allow(dead_code)]
    source: String,
    gates: Vec<Gate>,
    contacts: Vec<Contact>,
}

fn reference() -> Reference {
    serde_json::from_slice(include_bytes!(
        "../tests/fixtures/destructible-reference.json"
    ))
    .unwrap()
}

fn profile() -> Definition {
    let mut profile = Definition::read(
        include_bytes!("../tests/fixtures/controlled-ms1-profile.json").as_slice(),
    )
    .unwrap();
    // The MS-1 descriptor: 32 and 8 km/h, 48 degrees per second.
    profile.limits = Some(Limits {
        forward: 8.88896,
        backward: 2.22224,
        traverse: 0.837758,
    });
    profile
}

fn item(kind: &str, health: i64, z: f64, instance: u32) -> Value {
    json!({"kind":kind, "chunk_id":7, "item_index":instance,
        "material_kind":if kind == "module" { Some(73) } else { None },
        "health":health, "mass_correction":0., "position":[0., 0., z], "instances":[instance],
        "boxes":[{"center":[0., 1., z],
            "half_axes":[[10., 0., 0.], [0., 2., 0.], [0., 0., 0.05]]}]})
}

fn wall(z: f32, instance: u32, flags: u32) -> [([f32; 9], u32, u32); 2] {
    [
        ([-10., -1., z, 10., -1., z, 10., 3., z], instance, flags),
        ([-10., -1., z, 10., 3., z, -10., 3., z], instance, flags),
    ]
}

fn state(items: &[Value], trees: &[Value]) -> Destructibles {
    let asset = json!({"format":FORMAT, "map_identity":profile().map_identity,
        "items":items, "trees":trees, "unit_vehicle_mass_kg":35000.,
        "shell_through_health":19, "shell_piercing_loss":25.});
    Destructibles::read(serde_json::to_vec(&asset).unwrap().as_slice()).unwrap()
}

/// A row of identical objects, and whatever else stands on the map.
fn scene(items: &[Value], extra: &[([f32; 9], u32, u32)]) -> CollisionScene {
    let mut faces = extra.to_vec();
    for item in items {
        let z = item["position"][2].as_f64().unwrap() as f32;
        let instance = item["item_index"].as_u64().unwrap() as u32;
        faces.extend(wall(z, instance, FENCE_FLAGS));
    }
    if faces.is_empty() {
        faces.extend(wall(150., 99, SOLID));
    }
    instance_scene(&profile(), &faces)
        .with_destructibles(state(items, &[]))
        .unwrap()
}

fn drive(tank: &mut Session, scene: &mut CollisionScene, signals: u32, steps: usize) -> f64 {
    for _ in 0..60 {
        assert_eq!(tank.advance(scene, 10_000), None);
    }
    tank.input(1, 1, 1, signals, true).unwrap();
    for _ in 0..steps {
        assert_eq!(tank.advance(scene, 10_000), None);
    }
    tank.pose().position.0[2]
}

fn start() -> Session {
    let pose = Pose {
        position: Vec3::default(),
        yaw: 0.,
        pitch: 0.,
        roll: 0.,
        turret_yaw: 0.,
        gun_pitch: 0.,
    };
    profile().placed(pose).unwrap().build().unwrap().start(1, 1)
}

#[test]
fn the_crush_gate_matches_the_original_bytecode() {
    let gate = state(&[], &[]);
    for (index, case) in reference().gates.iter().enumerate() {
        let kind = if case.module { "module" } else { "fragile" };
        let mut row = item(kind, case.health, 0., 1);
        row["mass_correction"] = json!(case.correction);
        let item = serde_json::from_value(row).unwrap();
        assert_eq!(
            gate.yields(&item, case.mass, case.speed),
            case.breaks,
            "{index}"
        );
    }
}

#[test]
fn the_swept_hull_matches_the_working_contact() {
    for (index, case) in reference().contacts.iter().enumerate() {
        let (sin, cos) = case.yaw.sin_cos();
        let [width, height, length] = case.half;
        let hull = Hull {
            shape: OrientedBox {
                center: case.position + Vec3([0., height, 0.]),
                half_axes: [
                    Vec3([cos * width, 0., -sin * width]),
                    Vec3([0., height, 0.]),
                    Vec3([sin * length, 0., cos * length]),
                ],
            },
            travel: case.travel,
            mass_kg: 1.,
            speed: 0.,
            drive: None,
        };
        let item = OrientedBox {
            center: case.center,
            half_axes: case.half_axes,
        };
        assert_eq!(
            touches(&hull.expanded(), hull.travel, &item),
            case.touches,
            "{index}"
        );
    }
}

#[test]
fn a_fence_falls_without_slowing_the_tank_and_its_rubble_stays() {
    let free = drive(&mut start(), &mut scene(&[], &[]), 1, 400);
    let mut fenced = scene(&[item("fragile", 3, 8., 1)], &[]);
    let mut tank = start();
    assert_eq!(drive(&mut tank, &mut fenced, 1, 400), free);
    let events = fenced.broken().to_vec();
    assert_eq!(events.len(), 1);
    assert_eq!((events[0].kind, events[0].chunk_id), (Kind::Fragile, 7));
    assert!(events[0].speed > 2. && !events[0].shot, "{events:?}");
    assert_eq!(fenced.newly_broken().len(), 1);
    assert!(fenced.newly_broken().is_empty());

    // Solid rubble a little further on appears with the destruction only.
    let mut heaped = scene(
        &[item("fragile", 3, 8., 1)],
        &wall(9., 1 | BROKEN_INSTANCE, SOLID),
    );
    let stopped = drive(&mut start(), &mut heaped, 1, 600);
    assert!(stopped > 6.5 && stopped < 7.2, "{stopped}");
    // A new round has the fence again.
    heaped.restore();
    assert!(heaped.broken().is_empty());
    let again = drive(&mut start(), &mut heaped, 1, 600);
    assert!((again - stopped).abs() < 1e-9 && heaped.broken().len() == 1);
}

#[test]
fn an_object_stronger_than_the_impact_stays_a_wall() {
    for kind in ["fragile", "falling"] {
        let mut scene = scene(&[item(kind, 100_000, 8., 1)], &[]);
        let position = drive(&mut start(), &mut scene, 1, 500);
        assert!(position < 6.2, "{kind} {position}");
        assert!(scene.broken().is_empty());
    }
}

#[test]
fn a_tank_pushes_a_fence_over_from_rest_but_not_a_pole() {
    let near = |kind| scene(&[item(kind, 20, 2.05, 1)], &[]);
    // 20 health needs 7 m/s, which the tank can reach but has not.
    let mut fence = near("fragile");
    assert!(drive(&mut start(), &mut fence, 1, 300) > 2.);
    assert_eq!(fence.broken().len(), 1);
    let mut pole = near("falling");
    assert!(drive(&mut start(), &mut pole, 1, 300) < 0.3);
    assert!(pole.broken().is_empty());
    // The held direction points away from the fence.
    let mut behind = near("fragile");
    drive(&mut start(), &mut behind, 2, 300);
    assert!(behind.broken().is_empty());
}

#[test]
fn trees_fall_to_the_hull_and_never_slow_it() {
    let tree = |index: u32, x: f64| {
        json!({"chunk_id":9, "item_index":index,
        "position":[x, 0., 8.], "axes":[[1.,0.,0.],[0.,1.,0.],[0.,0.,1.]],
        "fall":[1500.,8.,0.3,4000.,600.,60.,0.2]})
    };
    let free = drive(&mut start(), &mut scene(&[], &[]), 1, 400);
    let mut wood = instance_scene(&profile(), &wall(150., 99, SOLID))
        .with_destructibles(state(&[], &[tree(1, 0.4), tree(2, 1.3), tree(3, 1.6)]))
        .unwrap();
    assert_eq!(drive(&mut start(), &mut wood, 1, 400), free);
    let felled: Vec<_> = wood
        .broken()
        .iter()
        .map(|event| (event.kind, event.item_index))
        .collect();
    assert_eq!(felled, [(Kind::Tree, 1), (Kind::Tree, 2)]);
    assert!(wood.broken()[0].fall_yaw.abs() < 0.05);
}

fn shoot(kind: &str, scene: &mut CollisionScene) -> Terminal {
    let mut shell =
        json!({"kind":kind,"caliber":37.,"damage":30.,"devices":20.,"piercing":[60.,60.]});
    if kind == "HIGH_EXPLOSIVE" {
        shell["explosion"] = json!({"radius":2.,"damage_factor":0.5,
            "absorption_factor":0.5,"edge_damage_factor":0.15});
    }
    let warhead = Warhead {
        shell: serde_json::from_value(shell).unwrap(),
        max_distance: 720.,
        max_lifetime_us: 20_000_000,
        range_origin: Vec3::default(),
        penetration_factor: 1.,
        rolled_damage: 30.,
        critical_seed: 1,
    };
    let launch = Launch {
        position: Vec3([0., 1.5, 0.]),
        velocity: Vec3([0., 0., 400.]),
        acceleration: Vec3::default(),
        lifetime_us: 200_000,
    };
    let round = RoundIdentity {
        generation: 1,
        shell_id: 10,
    };
    let mut flights = Projectiles::default();
    flights.launch_round(1, 1, launch, round, warhead).unwrap();
    loop {
        for event in flights.advance_against(33_333, scene, &mut []) {
            if let Event::Terminal(terminal) = event {
                return *terminal;
            }
        }
    }
}

#[test]
fn shells_break_what_they_hit_and_only_piercing_ones_pass_a_weak_object() {
    let row = |health| [10., 20., 30.].map(|z| item("fragile", health, z, z as u32));
    let behind = wall(40., 99, SOLID);
    for (kind, health, broken, end) in [
        // 60 mm pays 25 per fence; the third leaves nothing.
        ("ARMOR_PIERCING", 5, 3, 30.),
        ("ARMOR_PIERCING", 20, 1, 10.),
        ("HIGH_EXPLOSIVE", 5, 1, 10.),
        ("HOLLOW_CHARGE", 5, 1, 10.),
    ] {
        let mut scene = scene(&row(health), &behind);
        let terminal = shoot(kind, &mut scene);
        assert_eq!(terminal.outcome, "hit");
        assert!(
            (terminal.position.0[2] - end).abs() < 0.06,
            "{kind} {end} {terminal:?}"
        );
        assert_eq!(scene.broken().len(), broken, "{kind}");
        assert!(scene.broken().iter().all(|event| event.shot));
        // The next shell meets no broken object.
        if broken == 3 {
            assert!((shoot(kind, &mut scene).position.0[2] - 40.).abs() < 1e-3);
        }
    }
}

#[test]
fn an_export_must_match_its_collision_map() {
    let unknown = state(&[item("fragile", 3, 8., 5)], &[]);
    let world = instance_scene(&profile(), &wall(8., 1, FENCE_FLAGS));
    assert!(world.with_destructibles(unknown).is_err());
    let mut twice = [item("fragile", 3, 8., 1), item("fragile", 3, 9., 1)];
    twice[1]["item_index"] = json!(2);
    let asset = json!({"format":FORMAT, "map_identity":profile().map_identity,
        "items":twice, "trees":[], "unit_vehicle_mass_kg":35000.,
        "shell_through_health":19, "shell_piercing_loss":25.});
    assert!(Destructibles::read(serde_json::to_vec(&asset).unwrap().as_slice()).is_err());
}
