//! A synthetic box vehicle: known plates for flight, damage and ricochet ownership.
#[path = "support/box_target.rs"]
mod box_target;
use box_target::definition;
use serde_json::json;
use wot_offline_server::{
    armor::Verdict,
    collision::CollisionScene,
    geometry::{Triangle, Vec3, World},
    projectile::{Event, Launch, Projectiles, RoundIdentity, Terminal, Warhead},
    target::{Definition, Target},
};

fn target(armor: f64) -> Target {
    Definition::read(serde_json::to_vec(&definition(armor)).unwrap().as_slice())
        .unwrap()
        .build()
        .unwrap()
}

fn warhead(kind: &str) -> Warhead {
    let mut shell = json!({"kind":kind,"caliber":37.,"damage":30.,"piercing":[34.,27.]});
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
