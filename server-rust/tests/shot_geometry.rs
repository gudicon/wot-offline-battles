use serde::Deserialize;
use wot_offline_server::{
    geometry::Vec3,
    shot_geometry::{Mounts, Pose},
};

#[derive(Deserialize)]
struct Case {
    pose: Pose,
    origin: Vec3,
    direction: Vec3,
    local_angles: [f64; 2],
    barrels: [Vec3; 2],
}

#[derive(Deserialize)]
struct Corpus {
    mounts: Mounts,
    barrel_maximum_z: f64,
    cases: Vec<Case>,
}

fn corpus() -> Corpus {
    serde_json::from_slice(include_bytes!("fixtures/shot-geometry-reference.json")).unwrap()
}

fn close(a: Vec3, b: Vec3) {
    for (a, b) in a.0.into_iter().zip(b.0) {
        assert!((a - b).abs() < 1e-12, "{a} != {b}");
    }
}

#[test]
fn existing_python_transforms_cover_current_pose_and_both_mount_contracts() {
    let data = corpus();
    assert_eq!(data.cases.len(), 48);
    for case in data.cases {
        let (origin, direction) = data.mounts.shot(case.pose).unwrap();
        close(origin, case.origin);
        close(direction, case.direction);
        assert!((direction.length() - 1.).abs() < 1e-12);
        let angles = case.pose.local_angles(direction).unwrap();
        for (actual, expected) in angles.into_iter().zip(case.local_angles) {
            assert!((actual - expected).abs() < 1e-12);
        }
        for (active, expected) in case.barrels.into_iter().enumerate() {
            close(
                data.mounts
                    .barrel(case.pose, active, data.barrel_maximum_z)
                    .unwrap(),
                expected,
            );
        }
    }
}

#[test]
fn incomplete_or_invalid_geometry_fails_without_fabricating_a_muzzle() {
    let mut data = corpus();
    let pose = data.cases[0].pose;
    assert!(data.mounts.barrel(pose, 2, 3.75).is_err());
    assert!(data.mounts.barrel(pose, 0, f64::NAN).is_err());
    assert!(pose.local_angles(Vec3([0.; 3])).is_err());
    assert!(pose.local_angles(Vec3([f64::INFINITY, 0., 0.])).is_err());
    for value in [f64::NAN, f64::INFINITY, f64::NEG_INFINITY] {
        let invalid = Pose {
            gun_pitch: value,
            ..pose
        };
        assert!(data.mounts.shot(invalid).is_err());
        assert!(data.mounts.barrel(invalid, 0, 3.75).is_err());
    }
    data.mounts.turret_positions.clear();
    assert!(data.mounts.shot(pose).is_err());
    assert!(data.mounts.barrel(pose, 0, 3.75).is_err());
}

#[test]
fn frozen_gun_launch_reaches_one_terminal_after_the_source_tank_moves() {
    use wot_offline_server::{
        collision::CollisionScene,
        geometry::World,
        projectile::{Launch, Projectiles},
    };
    let data = corpus();
    let mut pose = data.cases[13].pose;
    let (origin, direction) = data.mounts.shot(pose).unwrap();
    let speed = 1100.;
    let gravity = 9.81;
    let launch = Launch::from_gun(&data.mounts, pose, speed, gravity, 1_000_000).unwrap();
    close(launch.position, origin);
    close(launch.velocity, direction * speed);
    assert!(Launch::from_gun(&data.mounts, pose, -speed, gravity, 1).is_err());
    assert!(Launch::from_gun(&data.mounts, pose, speed, -gravity, 1).is_err());
    assert!(Launch::from_gun(&data.mounts, pose, speed, gravity, 0).is_err());
    let mut flights = Projectiles::default();
    let admitted = flights.launch(7, 19, launch).unwrap();
    pose.position = Vec3([100., 50., -100.]);
    pose.turret_yaw += 1.;
    assert_ne!(data.mounts.shot(pose).unwrap().0, admitted.position);
    let mut scene = CollisionScene::new(World::new(vec![]).unwrap(), None).unwrap();
    let terminal = flights.advance(2_000_000, &mut scene);
    assert_eq!(terminal.len(), 1);
    assert_eq!((terminal[0].owner_id, terminal[0].request_id), (7, 19));
    assert_eq!(terminal[0].outcome, "expired");
    close(
        terminal[0].position,
        origin + direction * speed + Vec3([0., -gravity * 0.5, 0.]),
    );
    assert!(flights.advance(2_000_000, &mut scene).is_empty());
}
