//! Resource-backed handling regression on a deliberately flat test heightfield.
use crate::{
    collision::CollisionScene,
    environment::{Environment, EnvironmentAsset, HeightChunk, WaterCell},
    geometry::{Vec3, World},
    tank::Definition,
};
use std::{fs::File, path::PathBuf};

pub(crate) fn flat_scene(profile: &Definition) -> CollisionScene {
    // A remote dummy authored triangle preserves the interchange identity;
    // all support in this test comes from the horizontal terrain heightfield.
    scene(
        profile,
        &[([500., -10., 500., 501., -10., 500., 500., -10., 501.], 0)],
    )
}

/// The flat heightfield with authored faces and their native BSP flags.
pub(super) fn scene(profile: &Definition, faces: &[([f32; 9], u32)]) -> CollisionScene {
    let faces: Vec<_> = faces
        .iter()
        .map(|&(face, flags)| (face, 1, flags))
        .collect();
    instance_scene(profile, &faces)
}

/// The same with an instance id between each face and its flags.
pub(crate) fn instance_scene(
    profile: &Definition,
    faces: &[([f32; 9], u32, u32)],
) -> CollisionScene {
    map(profile, faces, vec![])
}

/// The flat heightfield under one sheet of water.
pub(crate) fn wet_scene(profile: &Definition, surface: f64) -> CollisionScene {
    let water = WaterCell {
        record_id: 0,
        cell_id: 0,
        position: Vec3([0., surface, 0.]),
        orientation: 0.,
        bounds: [Vec3([-90., 0., -90.]), Vec3([90., 0., 90.])],
    };
    let face = ([500., -10., 500., 501., -10., 500., 500., -10., 501.], 1, 0);
    map(profile, &[face], vec![water])
}

fn map(
    profile: &Definition,
    faces: &[([f32; 9], u32, u32)],
    water_cells: Vec<WaterCell>,
) -> CollisionScene {
    let identity = serde_json::to_vec(&profile.map_identity).unwrap();
    let mut bytes = b"WOTCOLL4".to_vec();
    bytes.extend((faces.len() as u64).to_le_bytes());
    bytes.extend((identity.len() as u32).to_le_bytes());
    bytes.extend(identity);
    for (face, instance, flags) in faces {
        for value in face {
            bytes.extend(value.to_le_bytes());
        }
        bytes.extend(instance.to_le_bytes());
        bytes.extend(flags.to_le_bytes());
    }
    let environment = Environment::new(EnvironmentAsset {
        format: "wot-environment-prototype-v1".into(),
        identity: profile.map_identity.clone(),
        chunk_size: 100.,
        bounds: [-1, 1, -1, 1],
        chunks: (-1..=1)
            .flat_map(|x| {
                (-1..=1).map(move |z| HeightChunk {
                    coordinate: [x, z],
                    width: 7,
                    height: 7,
                    heights_mm: vec![0; 49],
                    holes: None,
                })
            })
            .collect(),
        water_cells,
    })
    .unwrap();
    CollisionScene::new(World::read(bytes.as_slice()).unwrap(), Some(environment)).unwrap()
}

#[test]
#[ignore = "requires WOT_0922_TANK_PROFILE for a separately exported profile"]
fn selected_ms1_stays_supported_during_flat_ground_pivots() {
    let path = PathBuf::from(std::env::var("WOT_0922_TANK_PROFILE").unwrap());
    flat_turns(Definition::read(File::open(path).unwrap()).unwrap());
}

#[test]
fn working_server_suspension_keeps_flat_turns_supported() {
    flat_turns(
        Definition::read(
            include_bytes!("../tests/fixtures/controlled-ms1-profile.json").as_slice(),
        )
        .unwrap(),
    );
}

fn flat_turns(mut profile: Definition) {
    let height = profile.mode["hullSize"][1].as_f64().unwrap() as f32 * 0.5
        + profile.mode["hullCOMShiftY"].as_f64().unwrap() as f32
        + profile.mode["chassis"]["wheelRadius"].as_f64().unwrap() as f32;
    profile.initial.construction.core_motion.center = [25., height, 25.];
    profile.initial.construction.motor_motion.center = [25., height, 25.];
    let mut scene = flat_scene(&profile);
    let template = profile.build().unwrap();
    let mut lowest_up = Vec::new();
    let mut roll_peaks = Vec::new();
    let mut faults = Vec::new();
    for signals in [0, 1, 4, 8, 5, 9] {
        let mut session = template.start(1, 1);
        session.input(1, 1, 1, 0, true).unwrap();
        for _ in 0..100 {
            assert!(session.advance(&mut scene, 10_000).is_none());
        }
        session.input(1, 1, 2, signals, true).unwrap();
        let mut minimum_up = 1_f64;
        let mut maximum_roll = 0_f64;
        for frame in 0..1000 {
            let fault = session.advance(&mut scene, 10_000);
            if let Some(reason) = fault {
                faults.push((signals, frame, reason));
                break;
            }
            let value = session.snapshot();
            let right_y = value["basis"][0][1].as_f64().unwrap();
            let up_y = value["basis"][1][1].as_f64().unwrap();
            minimum_up = minimum_up.min(up_y);
            maximum_roll = maximum_roll.max(right_y.atan2(up_y).abs().to_degrees());
            if frame % 200 == 199 {
                eprintln!(
                    "signals={signals} frame={frame} up={up_y} roll={} center={}",
                    right_y.atan2(up_y).to_degrees(),
                    value["center"]
                );
                let output = &value["presentation_basis"];
                eprintln!(
                    "output roll={}",
                    output[0][1]
                        .as_f64()
                        .unwrap()
                        .atan2(output[1][1].as_f64().unwrap())
                        .to_degrees()
                );
            }
            // Stop after gross tipping: this test does not exercise recovery
            // or below-terrain collision from an overturned development tank.
            if up_y < 0.5 {
                break;
            }
        }
        eprintln!("signals={signals} minimum_up={minimum_up} maximum_roll={maximum_roll}");
        lowest_up.push(minimum_up);
        roll_peaks.push(maximum_roll);
    }
    assert!(faults.is_empty(), "flat trial faulted: {faults:?}");
    assert!(
        lowest_up.iter().all(|up| *up >= 0.5),
        "flat trial tipped: {lowest_up:?}"
    );
    assert!(
        roll_peaks.iter().all(|roll| *roll < 10.),
        "excessive flat turn roll: {roll_peaks:?}"
    );
}

#[test]
fn a_tank_placed_at_any_heading_keeps_its_drive_shaft_on_one_axis() {
    let bytes = include_bytes!("../tests/fixtures/controlled-ms1-profile.json").as_slice();
    let profile = Definition::read(bytes).unwrap();
    for yaw in [0.9, -2.3] {
        let pose = crate::shot_geometry::Pose {
            position: crate::geometry::Vec3([25., 0., 25.]),
            yaw,
            pitch: 0.,
            roll: 0.,
            turret_yaw: 0.,
            gun_pitch: 0.,
        };
        let template = profile.clone().placed(pose).unwrap().build().unwrap();
        let mut scene = flat_scene(&profile);
        let mut session = template.start(7, 1);
        for (sequence, signals) in [(1, 1), (2, 5), (3, 8)] {
            session.input(7, 1, sequence, signals, true).unwrap();
            for _ in 0..60 {
                assert_eq!(session.advance(&mut scene, 33_333), None);
            }
            let shaft = session.template.machine.state.bodies[crate::machine::WHEEL_COUNT + 1]
                .angular_velocity;
            assert!(shaft[1].hypot(shaft[2]) < 1e-3, "{yaw}: {shaft:?}");
        }
    }
}

#[test]
fn a_landing_counts_the_speed_against_the_ground_once() {
    let bytes = include_bytes!("../tests/fixtures/controlled-ms1-profile.json").as_slice();
    let pose = |height| crate::shot_geometry::Pose {
        position: Vec3([25., height, 25.]),
        yaw: 0.,
        pitch: 0.,
        roll: 0.,
        turret_yaw: 0.,
        gun_pitch: 0.,
    };
    for (height, hard) in [(0.1, false), (10., true)] {
        let profile = Definition::read(bytes).unwrap();
        let profile = profile.placed(pose(height)).unwrap();
        let mut scene = flat_scene(&profile);
        let mut session = profile.build().unwrap().start(7, 1);
        let (mut landings, mut fastest) = (Vec::new(), 0_f64);
        for _ in 0..150 {
            assert_eq!(session.advance(&mut scene, 33_333), None);
            fastest = fastest.max(-session.velocity().0[1]);
            landings.extend(Some(session.take_landing()).filter(|speed| *speed > 5.));
        }
        if !hard {
            assert_eq!(landings, Vec::<f64>::new());
            continue;
        }
        // A free fall under the 1.25 g of the copied physics.
        let [landing] = landings[..] else {
            panic!("{landings:?}")
        };
        assert!(
            (landing - (2_f64 * 12.2625 * 9.9).sqrt()).abs() < 1.,
            "{landing}"
        );
        assert!(landing <= fastest + 0.5, "{landing} {fastest}");
    }
}

#[test]
fn a_tipping_tank_falls_back_on_its_tracks_and_never_sinks() {
    let bytes = include_bytes!("../tests/fixtures/controlled-ms1-profile.json").as_slice();
    let pose = crate::shot_geometry::Pose {
        position: crate::geometry::Vec3([25., 0.1, 25.]),
        yaw: 0.,
        pitch: 0.,
        roll: 0.,
        turret_yaw: 0.,
        gun_pitch: 0.,
    };
    let profile = Definition::read(bytes).unwrap().placed(pose).unwrap();
    for spin in [[0., 0., 9.], [0., 0., -9.], [9., 0., 0.]] {
        let mut scene = flat_scene(&profile);
        let mut session = profile.build().unwrap().start(7, 1);
        for _ in 0..30 {
            assert_eq!(session.advance(&mut scene, 33_333), None);
        }
        let level = session.pose().position.0[1];
        let bodies = &mut session.template.machine.state.bodies;
        for body in &mut bodies[..=crate::machine::WHEEL_COUNT] {
            body.angular_velocity = spin;
            body.linear_velocity[1] += 7.;
        }
        let mut leaned = 1_f32;
        for _ in 0..150 {
            assert_eq!(session.advance(&mut scene, 33_333), None);
            let up = session.template.machine.state.bodies[0].frame.basis[1][1];
            leaned = leaned.min(up);
            assert!(up > 0.63, "{spin:?}: {up}");
        }
        assert!(leaned < 0.75, "{spin:?}: {leaned}");
        let pose = session.pose();
        assert!((pose.position.0[1] - level).abs() < 0.1, "{pose:?}");
        assert!(pose.roll.abs().max(pose.pitch.abs()) < 0.05, "{pose:?}");
    }
}

/// How one vehicle drives ahead and then turns; or what stops it.
fn drive_of(path: &std::path::Path) -> Result<[f64; 3], String> {
    let pose = crate::shot_geometry::Pose {
        position: crate::geometry::Vec3([50., 0.1, -80.]),
        yaw: 0.,
        pitch: 0.,
        roll: 0.,
        turret_yaw: 0.,
        gun_pitch: 0.,
    };
    let profile = Definition::read(File::open(path).map_err(|error| error.to_string())?);
    let profile = profile.map_err(|error| error.to_string())?;
    let profile = profile.placed(pose).map_err(|error| error.to_string())?;
    let mut scene = flat_scene(&profile);
    let template = profile.build().map_err(|error| error.to_string())?;
    let mut session = template.start(7, 1);
    let mut lowest = 1_f64;
    let mut run = |sequence, signals, ticks| {
        let input = session.input(7, 1, sequence, signals, true);
        input.map_err(str::to_owned)?;
        for _ in 0..ticks {
            if let Some(fault) = session.advance(&mut scene, 33_333) {
                return Err(fault);
            }
            let up = session.template.machine.state.bodies[0].frame.basis[1][1];
            lowest = lowest.min(f64::from(up));
        }
        Ok((session.pose(), session.motion_rates()))
    };
    run(1, 0, 30)?;
    let (_, [speed, _]) = run(2, 1, 240)?;
    run(3, 0, 150)?;
    let (_, [_, rate]) = run(4, 8, 120)?;
    Ok([speed, rate, lowest])
}

#[test]
#[ignore = "requires WOT_0922_TANK_PROFILES, a directory of exported vehicles"]
fn every_exported_vehicle_drives_turns_and_stays_upright() {
    let folder = std::env::var("WOT_0922_TANK_PROFILES").unwrap();
    let vehicles = std::fs::read_dir(folder).unwrap();
    let mut vehicles: Vec<_> = vehicles
        .map(|entry| entry.unwrap().path().join("tank-profile.json"))
        // The gun of an air strike, which nobody drives.
        .filter(|path| !path.to_string_lossy().contains("Env_Artillery"))
        .collect();
    vehicles.sort();
    let workers = std::thread::available_parallelism().map_or(1, |count| count.get() / 2 + 1);
    let share = vehicles.len().div_ceil(workers).max(1);
    let wrong: Vec<String> = std::thread::scope(|scope| {
        let parts: Vec<_> = vehicles
            .chunks(share)
            .map(|part| {
                scope.spawn(move || {
                    let check = |path: &PathBuf| {
                        let result = drive_of(path);
                        let good = matches!(result, Ok([speed, rate, up])
                            if speed > 2. && rate.abs() > 0.1 && up > 0.85);
                        (!good).then(|| format!("{}: {result:?}", path.display()))
                    };
                    part.iter().filter_map(check).collect::<Vec<_>>()
                })
            })
            .collect();
        let parts = parts.into_iter().map(|part| part.join().unwrap());
        parts.flatten().collect()
    });
    assert!(
        wrong.is_empty(),
        "{} of {} vehicles: {wrong:#?}",
        wrong.len(),
        vehicles.len()
    );
}

fn aimed(yaw: f64, pitch: f64, turns: bool) -> Option<crate::siege::Laying> {
    let level = pitch.cos();
    let direction = [yaw.sin() * level, -pitch.sin(), yaw.cos() * level];
    Some(crate::siege::Laying {
        direction: crate::geometry::Vec3(direction),
        turns,
    })
}

fn standing(profile: Definition) -> (crate::tank::Session, CollisionScene) {
    let pose = crate::shot_geometry::Pose {
        position: crate::geometry::Vec3([25., 0.1, 25.]),
        yaw: 0.,
        pitch: 0.,
        roll: 0.,
        turret_yaw: 0.,
        gun_pitch: 0.,
    };
    let profile = profile.placed(pose).unwrap();
    let mut scene = flat_scene(&profile);
    let mut session = profile.build().unwrap().start(7, 1);
    session.input(7, 1, 1, 0, true).unwrap();
    for _ in 0..60 {
        assert_eq!(session.advance(&mut scene, 33_333), None);
    }
    (session, scene)
}

/// The checked-in vehicle with the suspension and gun of UDES 03.
fn leaning() -> (
    crate::tank::Session,
    CollisionScene,
    crate::siege::Definition,
) {
    let bytes = include_bytes!("../tests/fixtures/controlled-ms1-profile.json").as_slice();
    let mut profile = Definition::read(bytes).unwrap();
    let definition = crate::siege::tests::udes();
    let pitch = &mut profile.mode["chassis"]["hullAiming"]["pitch"];
    pitch["correctionSpeed"] = serde_json::json!(0.113);
    pitch["pitchMin"] = serde_json::json!(-definition.lean[1]);
    let (mut session, scene) = standing(profile);
    session.mount_hull(Some([-0.035, 0.035]), Some(definition));
    (session, scene, definition)
}

fn wait(session: &mut crate::tank::Session, scene: &mut CollisionScene, ticks: usize) {
    for _ in 0..ticks {
        assert_eq!(session.advance(scene, 33_333), None);
    }
}

#[test]
fn an_idle_hull_turns_until_its_gun_bears_and_stops_there() {
    let (mut session, mut scene, _) = leaning();
    for yaw in [0.5, -0.4] {
        session.lay(aimed(yaw, 0., true));
        wait(&mut session, &mut scene, 150);
        let left = session.pose().yaw - yaw;
        assert!(left.abs() < 0.036, "{yaw}: {left}");
        assert!(session.motion_rates()[1] < 0.01);
    }
    // Neither a switched-off preference nor the player's own keys turn it.
    let yaw = session.pose().yaw;
    session.lay(aimed(1., 0., false));
    wait(&mut session, &mut scene, 30);
    assert!((session.pose().yaw - yaw).abs() < 0.001);
    session.lay(aimed(1., 0., true));
    session.input(7, 1, 2, 4, true).unwrap();
    wait(&mut session, &mut scene, 30);
    assert!(session.pose().yaw < yaw - 0.1);
}

#[test]
fn the_hull_leans_only_in_siege_mode_and_rises_after_it() {
    let (mut session, mut scene, definition) = leaning();
    let sound = Default::default();
    session.lay(aimed(0., 0.1, false));
    wait(&mut session, &mut scene, 60);
    assert!(session.pose().pitch.abs() < 0.01);
    session.request_siege(true, &sound).unwrap();
    // The tracks are locked while the suspension works.
    session.input(7, 1, 2, 1, true).unwrap();
    wait(&mut session, &mut scene, 55);
    assert_eq!(session.siege().unwrap().wire()[0], 1);
    assert!(session.motion_rates()[0] < 0.05);
    session.input(7, 1, 3, 0, true).unwrap();
    wait(&mut session, &mut scene, 200);
    assert!(session.siege().unwrap().enabled());
    let pitch = session.pose().pitch;
    assert!((pitch - 0.1).abs() < 0.02, "{pitch}");
    session.lay(aimed(0., 1., false));
    wait(&mut session, &mut scene, 200);
    let lean = session.present_lean();
    assert!((lean - definition.lean[1]).abs() < 0.001, "{lean}");
    // The gun raises itself, so the hull needs no lean.
    session.lay(aimed(0., -0.2, false));
    wait(&mut session, &mut scene, 200);
    assert!(session.pose().pitch.abs() < 0.01);
    session.lay(aimed(0., 1., false));
    wait(&mut session, &mut scene, 100);
    session.request_siege(false, &sound).unwrap();
    wait(&mut session, &mut scene, 200);
    assert_eq!(session.siege().unwrap().wire(), [0, 0]);
    assert!(session.pose().pitch.abs() < 0.01);
}
