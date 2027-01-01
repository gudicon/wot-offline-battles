//! One complete machine driven into authored faces on the flat heightfield.
use super::{
    handling_tests::{flat_scene, scene},
    *,
};

const SOLID: u32 = 0x6f00;
/// MS-1 front edge ahead of the model origin.
const FRONT: f64 = 1.8946;
const HALF_WIDTH: f64 = 0.8858;

fn profile() -> Definition {
    Definition::read(include_bytes!("../tests/fixtures/controlled-ms1-profile.json").as_slice())
        .unwrap()
}

/// Two faces of a rectangle standing on the horizontal line `a`..`b`.
fn wall(a: [f32; 2], b: [f32; 2], low: f32, high: f32, flags: u32) -> [([f32; 9], u32); 2] {
    let ([ax, az], [bx, bz]) = (a, b);
    [
        ([ax, low, az, bx, low, bz, bx, high, bz], flags),
        ([ax, low, az, bx, high, bz, ax, high, az], flags),
    ]
}

fn start(yaw: f64) -> Session {
    let pose = Pose {
        position: Vec3([0., 0., 0.]),
        yaw,
        pitch: 0.,
        roll: 0.,
        turret_yaw: 0.,
        gun_pitch: 0.,
    };
    profile().placed(pose).unwrap().build().unwrap().start(1, 1)
}

/// Settle, hold `signals`, and return the pose after every physical step.
fn drive(tank: &mut Session, scene: &mut CollisionScene, signals: u32, steps: usize) -> Vec<Pose> {
    for _ in 0..60 {
        assert_eq!(tank.advance(scene, 10_000), None);
    }
    tank.input(1, 1, 1, signals, true).unwrap();
    (0..steps)
        .map(|step| {
            assert_eq!(tank.advance(scene, 10_000), None, "step {step}");
            tank.pose()
        })
        .collect()
}

fn furthest(poses: &[Pose], axis: usize) -> f64 {
    poses
        .iter()
        .map(|pose| pose.position.0[axis])
        .fold(f64::NEG_INFINITY, f64::max)
}

#[test]
fn a_wall_stops_the_leading_edge_and_the_tank_stays_level() {
    let mut scene = scene(&profile(), &wall([-10., 8.], [10., 8.], -1., 4., SOLID));
    let mut tank = start(0.);
    let poses = drive(&mut tank, &mut scene, 1, 500);
    let last = poses.last().unwrap();
    assert!(furthest(&poses, 2) < 8. - FRONT + 0.02, "{last:?}");
    assert!(last.position.0[2] > 8. - FRONT - 0.1, "{last:?}");
    assert!(last.pitch.abs() < 0.1 && last.roll.abs() < 0.1, "{last:?}");
    assert!(tank.velocity().0[2].abs() < 0.1, "{:?}", tank.velocity());
    // Reverse is free again.
    tank.input(1, 1, 2, 2, true).unwrap();
    for _ in 0..200 {
        assert_eq!(tank.advance(&mut scene, 10_000), None);
    }
    assert!(tank.pose().position.0[2] < last.position.0[2] - 1.);
}

#[test]
fn a_post_between_the_hull_centre_and_its_side_stops_the_tank() {
    let post = wall([0.3, 8.], [0.65, 8.], -1., 1.4, SOLID);
    let poses = drive(&mut start(0.), &mut scene(&profile(), &post), 1, 400);
    assert!(
        furthest(&poses, 2) < 8. - FRONT + 0.02,
        "{:?}",
        poses.last()
    );
}

#[test]
fn an_oblique_wall_deflects_the_tank_along_itself() {
    // The wall runs 30 degrees off the direction of travel.
    let mut scene = scene(&profile(), &wall([-1., 5.], [14., 31.], -1., 4., SOLID));
    let mut tank = start(0.);
    let poses = drive(&mut tank, &mut scene, 1, 500);
    let last = poses.last().unwrap();
    // It keeps moving, and only along the wall.
    assert!(
        last.position.0[0] > 0.8 && last.position.0[2] > 5.,
        "{last:?}"
    );
    let normal = [26_f64, -15.].map(|axis| axis / 26_f64.hypot(15.));
    for pose in &poses {
        let [x, _, z] = pose.position.0;
        let corner = pose.vector(Vec3([-HALF_WIDTH, 0., FRONT]));
        let side = (x + corner.0[0] + 1.) * normal[0] + (z + corner.0[2] - 5.) * normal[1];
        assert!(side > -0.06, "{side} at {pose:?}");
    }
}

#[test]
fn a_pivoting_hull_does_not_swing_through_a_wall() {
    let x = HALF_WIDTH as f32 + 0.15;
    let mut scene = scene(&profile(), &wall([x, -10.], [x, 10.], -1., 4., SOLID));
    let mut tank = start(0.);
    let poses = drive(&mut tank, &mut scene, 8, 400);
    for pose in &poses {
        for z in [-1.5735, FRONT] {
            for side in [-HALF_WIDTH, HALF_WIDTH] {
                let corner = pose.vector(Vec3([side, 0., z])).0[0] + pose.position.0[0];
                assert!(corner < f64::from(x) + 0.1, "{corner} at {pose:?}");
            }
        }
    }
    let turned = poses
        .iter()
        .map(|pose| pose.yaw.abs())
        .fold(0_f64, f64::max);
    assert!(turned > 0.5, "{turned}");
}

#[test]
fn only_faces_which_stop_vehicles_and_reach_the_hull_block_it() {
    let free = furthest(
        &drive(&mut start(0.), &mut flat_scene(&profile()), 1, 400),
        2,
    );
    for (name, faces) in [
        ("fog", wall([-10., 8.], [10., 8.], -1., 4., 0xff)),
        (
            "beam above the hull",
            wall([-10., 8.], [10., 8.], 2.5, 4., SOLID),
        ),
        (
            "wall beside the lane",
            wall([1.2, 2.], [1.2, 30.], -1., 4., SOLID),
        ),
    ] {
        let reached = furthest(
            &drive(&mut start(0.), &mut scene(&profile(), &faces), 1, 400),
            2,
        );
        assert!((reached - free).abs() < 0.05, "{name}: {reached} {free}");
    }
    for (name, flags) in [("intact fence", 0x4980), ("vehicle-only wall", 0x83)] {
        let faces = wall([-10., 8.], [10., 8.], -1., 4., flags);
        let reached = furthest(
            &drive(&mut start(0.), &mut scene(&profile(), &faces), 1, 400),
            2,
        );
        assert!(reached < 8. - FRONT + 0.02, "{name}: {reached}");
    }
}

#[test]
fn a_drivable_ramp_belongs_to_the_wheels_and_a_cliff_does_not() {
    // Ramp faces from the ground at z=6 with the given rise over 20 metres.
    let ramp = |rise: f32| {
        [
            ([-10., 0., 6., 10., 0., 6., 10., rise, 26.], SOLID),
            ([-10., 0., 6., 10., rise, 26., -10., rise, 26.], SOLID),
        ]
    };
    let mut gentle = scene(&profile(), &ramp(5.));
    let poses = drive(&mut start(0.), &mut gentle, 1, 500);
    let last = poses.last().unwrap();
    assert!(
        last.position.0[2] > 8. && last.position.0[1] > 0.4,
        "{last:?}"
    );
    let mut steep = scene(&profile(), &ramp(40.));
    let poses = drive(&mut start(0.), &mut steep, 1, 500);
    assert!(furthest(&poses, 2) < 6. + 0.6, "{:?}", poses.last());
}

const FIT: critical::Factors = critical::Factors {
    reload: 1.,
    dispersion: 1.,
    aiming_time: 1.,
    turret_speed: 1.,
    mobility: 1.,
    vision: 1.,
    gun_speed: 1.,
    speed: 1.,
    traverse: 1.,
    bloom_movement: 1.,
    bloom_rotation: 1.,
    bloom_turret: 1.,
};

fn speed_after(tank: &mut Session, scene: &mut CollisionScene, steps: usize) -> f64 {
    for _ in 0..steps {
        assert_eq!(tank.advance(scene, 10_000), None);
    }
    tank.motion_rates()[0]
}

#[test]
fn a_broken_track_or_engine_stops_the_tank_until_it_is_repaired() {
    use critical::Extra;
    for broken in [Extra::LeftTrack, Extra::RightTrack, Extra::Engine] {
        let (mut scene, mut tank) = (flat_scene(&profile()), start(0.));
        drive(&mut tank, &mut scene, 1, 300);
        let cruising = tank.motion_rates()[0];
        assert!(cruising > 1.5, "{cruising}");
        let dead = critical::Factors {
            mobility: if broken == Extra::Engine { 0. } else { 1. },
            ..FIT
        };
        let heading = tank.pose().yaw;
        tank.impair(&critical::State::broken(&[broken]), &dead);
        let stopped = speed_after(&mut tank, &mut scene, 400);
        assert!(stopped < 0.1, "{broken:?} {stopped}");
        // The held side turns the tank toward it; a dead engine does not.
        let turned = crate::gunnery::wrap(tank.pose().yaw - heading);
        match broken {
            Extra::LeftTrack => assert!(turned < -0.01, "{turned}"),
            Extra::RightTrack => assert!(turned > 0.01, "{turned}"),
            _ => assert!(turned.abs() < 0.05, "{turned}"),
        }
        // A new key cannot restart it.
        tank.input(1, 1, 2, 5, true).unwrap();
        assert!(speed_after(&mut tank, &mut scene, 200) < 0.1);
        tank.input(1, 1, 3, 1, true).unwrap();
        tank.impair(&critical::State::default(), &FIT);
        let again = speed_after(&mut tank, &mut scene, 300);
        assert!(again > 1.5, "{broken:?} {again}");
    }
}

#[test]
fn a_damaged_engine_drives_slower() {
    let [fit, damaged] = [1., 0.5].map(|mobility| {
        let (mut scene, mut tank) = (flat_scene(&profile()), start(0.));
        let state = critical::State::default();
        tank.impair(&state, &critical::Factors { mobility, ..FIT });
        drive(&mut tank, &mut scene, 1, 300);
        tank.motion_rates()[0]
    });
    assert!(damaged > 0.3 && damaged < fit * 0.9, "{damaged} {fit}");
}

#[test]
fn a_stunned_crew_drives_and_turns_slower_until_it_recovers() {
    let (mut scene, mut tank) = (flat_scene(&profile()), start(0.));
    let state = critical::State::default();
    drive(&mut tank, &mut scene, 1, 400);
    let fit = speed_after(&mut tank, &mut scene, 100);
    let stunned = critical::Factors { speed: 0.5, ..FIT };
    tank.impair(&state, &stunned);
    let slow = speed_after(&mut tank, &mut scene, 400);
    let limit = profile().mode["smplFwMaxSpeed"].as_f64().unwrap();
    assert!((slow / limit - 0.5).abs() < 0.01, "{slow} {limit}");
    tank.impair(&state, &FIT);
    let again = speed_after(&mut tank, &mut scene, 400);
    assert!(again > fit * 0.95, "{again} {fit}");
    let before = Traverse::read(&mut tank.template.machine);
    let traverse = 0.5;
    tank.impair(&state, &critical::Factors { traverse, ..FIT });
    assert_ne!(before, Traverse::read(&mut tank.template.machine));
    tank.impair(&state, &FIT);
    assert_eq!(before, Traverse::read(&mut tank.template.machine));
}

#[test]
fn the_runtime_power_factor_is_the_configured_one() {
    // Fuel and a limiter change it in battle; #1513's modes multiply
    // smplEnginePower by powerFactor when they are configured.
    let [bare, fuelled, configured] = [(1., 1.), (1.155, 1.), (1., 1.155)].map(|(run, set)| {
        let mut own = profile().placed(start(0.).pose()).unwrap();
        for mode in [&mut own.mode, &mut own.normal_mode] {
            let power = mode["engine"]["smplEnginePower"].as_f64().unwrap();
            mode["engine"]["smplEnginePower"] = serde_json::json!(power * set);
        }
        let mut scene = flat_scene(&own);
        let mut tank = own.build().unwrap().start(1, 1);
        let factors = critical::Factors {
            mobility: run,
            ..FIT
        };
        tank.impair(&critical::State::default(), &factors);
        drive(&mut tank, &mut scene, 1, 200);
        tank.motion_rates()[0]
    });
    assert!(fuelled > bare * 1.03, "{bare} {fuelled}");
    assert!(
        (fuelled - configured).abs() < 1e-3,
        "{fuelled} {configured}"
    );
}

/// Yaw rate after a two-second pivot and speed after three seconds ahead.
fn motion_with(mobility: &Mobility, state: &critical::State) -> [f64; 2] {
    [(8, 200, 1), (1, 300, 0)].map(|(signals, steps, rate)| {
        let (mut scene, mut tank) = (flat_scene(&profile()), start(0.));
        tank.crew_mobility(mobility);
        tank.impair(state, &FIT);
        drive(&mut tank, &mut scene, signals, steps);
        tank.motion_rates()[rate]
    })
}

#[test]
fn a_driver_lowers_resistance_and_his_skill_leaves_with_him() {
    use critical::Extra;
    let fit = critical::State::default();
    let bare = motion_with(&Mobility::default(), &fit);
    let trained = Mobility {
        resistance: 1. / 1.043,
        turning: None,
    };
    let skilled = Mobility {
        turning: Some(crate::mobility::Turning {
            carriers: [Extra::Driver].into(),
            factor: 1.055,
        }),
        ..trained.clone()
    };
    let [plain, virtuoso] = [&trained, &skilled].map(|crew| motion_with(crew, &fit));
    // Rolling resistance slows the tank for real; it once acted a hundredfold
    // too weakly, because the ground factor was fed with the time step.
    assert!(plain[1] > bare[1] * 1.003, "{plain:?} {bare:?}");
    assert!(virtuoso[0] > plain[0] * 1.02, "{virtuoso:?} {plain:?}");
    assert_eq!(virtuoso[1], plain[1]);
    let out = critical::State::unconscious(&[Extra::Driver]);
    assert_eq!(motion_with(&skilled, &out), plain);
}

#[test]
fn traverse_scaling_matches_a_mode_configured_with_that_factor() {
    let plain = profile();
    assert_eq!(plain.mode["rotationFactor"], serde_json::json!(1.));
    let mut faster = plain.clone();
    let source = &mut faster.mode;
    source["rotationFactor"] = serde_json::json!(1.055);
    source["powerFactor"] = serde_json::json!(1.);
    let mut mode = crate::vehicle_modes::apply_factors(source).unwrap();
    // The later copies of configurePhysicsMode.
    for key in ["wPushedRot", "wPushedDiag", "wPushedHB"] {
        mode["gimlet"][key] = mode[key].clone();
    }
    let number = |value: &serde_json::Value| value.as_f64().unwrap();
    mode["engine"]["engVelRot"] = serde_json::json!(
        number(&mode["smplRotSpeed"])
            / number(&mode["chassis"]["wheelRadius"])
            / number(&mode["engine"]["smplEngJoinRatio"])
    );
    faster.normal_mode = mode.clone();
    faster.mode = mode;
    let mut native = faster.build().unwrap().start(1, 1);
    let mut scaled = plain.build().unwrap().start(1, 1);
    let before = Traverse::read(&mut scaled.template.machine);
    scaled.turn_with(1.055);
    let [native, scaled] =
        [&mut native, &mut scaled].map(|tank| Traverse::read(&mut tank.template.machine));
    assert_ne!(before, scaled);
    assert!(scaled.close_to(native), "{scaled:?} {native:?}");
}

/// The checked-in profile with the law of tests/fixtures/physics.json.
fn loadable() -> Definition {
    let physics = include_bytes!("../tests/fixtures/physics.json");
    let parameters = crate::physics::Parameters::read(physics.as_slice()).unwrap();
    Definition {
        compression: Some(parameters.compression_law()),
        ..profile()
    }
}

#[test]
fn mounted_devices_make_the_body_heavier_and_its_springs_follow() {
    let own = loadable();
    let bare = own.mode["fullMass"].as_f64().unwrap() * 1000.;
    // The law rebuilds the generator's own springs at the bare mass.
    for (name, expected) in own.loaded(bare).unwrap().mode["chassis"]
        .as_object()
        .unwrap()
    {
        match (expected.as_f64(), own.mode["chassis"][name].as_f64()) {
            (Some(a), Some(b)) => assert!((a - b).abs() <= b.abs() * 1e-12, "{name}"),
            _ => assert_eq!(expected, &own.mode["chassis"][name], "{name}"),
        }
    }
    let run = |mass_kg: f64| {
        let build = Build {
            mass_kg,
            health: Default::default(),
        };
        let place = own.clone().placed(start(0.).pose()).unwrap();
        let mut tank = place
            .build()
            .unwrap()
            .with_build(&build)
            .unwrap()
            .start(1, 1);
        assert!((tank.template.mass_kg - mass_kg).abs() < 1e-6);
        let inverse = tank.template.machine.state.bodies[0].inverse_mass;
        let mut scene = flat_scene(&own);
        let poses = drive(&mut tank, &mut scene, 1, 200);
        (inverse, poses[0].position.0[1], tank.motion_rates()[0])
    };
    let ([light, height, quick], [heavy, laden, slow]) = {
        let ((a, b, c), (d, e, f)) = (run(bare), run(bare * 1.2));
        ([f64::from(a), b, c], [f64::from(d), e, f])
    };
    assert!((light / heavy - 1.2).abs() < 1e-5);
    assert!((height - laden).abs() < 0.01, "{height} {laden}");
    assert!(slow < quick * 0.95, "{slow} {quick}");
}

#[test]
fn a_body_outside_the_profile_is_refused() {
    let template = loadable().build().unwrap();
    let build = |mass_kg, name, factor| Build {
        mass_kg,
        health: [(name, factor)].into(),
    };
    let track = critical::Extra::LeftTrack;
    for wrong in [
        build(0., track, 1.2),
        build(f64::NAN, track, 1.2),
        build(5000., track, 0.5),
        build(5000., track, f64::NAN),
        build(5000., critical::Extra::Driver, 1.2),
    ] {
        assert_eq!(
            template.with_build(&wrong).err(),
            Some("invalid_tank_build")
        );
    }
    let old = profile().build().unwrap();
    assert!(old.with_build(&build(old.mass_kg, track, 1.2)).is_ok());
    assert_eq!(
        old.with_build(&build(old.mass_kg + 100., track, 1.2)).err(),
        Some("tank_profile_cannot_carry_devices")
    );
}

#[test]
fn held_keys_reach_the_authored_limits_and_cruise_control_only_a_share() {
    // MS-1: 32 km/h ahead, 8 km/h back. Cruise bits follow PlayerAvatar's flags.
    for (signals, expected) in [
        (1, 8.88896),
        (2, 2.22224),
        (1 | 16, 8.88896 / 2.),
        (1 | 32, 1.39),
        (2 | 16, 2.22224 / 2.),
    ] {
        let (mut scene, mut tank) = (flat_scene(&profile()), start(0.));
        drive(&mut tank, &mut scene, signals, 1000);
        let [speed, _] = tank.motion_rates();
        // The native soft row acts from nine tenths of a limit up to its hard one.
        assert!(
            speed > expected * 0.97 && speed < expected * 1.4,
            "{signals}: {speed} {expected}"
        );
    }
    let mut tank = start(0.);
    assert_eq!(
        tank.input(1, 1, 1, 64, true),
        Err("unsupported_tank_controls")
    );
}

#[test]
fn a_pivot_keeps_the_authored_traverse_of_a_tank_whose_centre_moves_quickly() {
    // With one track held the hull centre moves at half of the outer track's
    // speed. Beyond the threshold the planner leaves the pivot gear.
    let own = profile();
    let traverse = own.mode["angVelocityFactor"].as_f64().unwrap();
    assert_eq!(own.mode["centerRotationFwdSpeed"], own.mode["smplRotSpeed"]);
    let yaw_rate = |threshold: f64| {
        let mut definition = own.clone();
        definition.mode["centerRotationFwdSpeed"] = serde_json::json!(threshold);
        let mut scene = flat_scene(&definition);
        let middle = Pose {
            position: Vec3([0.; 3]),
            yaw: 0.,
            pitch: 0.,
            roll: 0.,
            turret_yaw: 0.,
            gun_pitch: 0.,
        };
        let placed = definition.placed(middle).unwrap();
        let mut tank = placed.build().unwrap().start(1, 1);
        drive(&mut tank, &mut scene, 8, 400);
        tank.motion_rates()[1]
    };
    let kept = yaw_rate(own.mode["smplRotSpeed"].as_f64().unwrap());
    assert!((kept - traverse).abs() < 0.01, "{kept} {traverse}");
    assert!(yaw_rate(0.5) > traverse * 1.05);
}
