//! Two complete machines meeting on the flat handling heightfield.
use super::{handling_tests::flat_scene, *};

/// The selected MS-1 descriptor boxes behind both machines.
fn ms1() -> Shape {
    Shape::from_boxes(
        [
            [
                -0.8857351541519165,
                0.028047790750861168,
                -1.573473572731018,
            ],
            [0.8857351541519165, 1.0383089780807495, 1.894601821899414],
        ],
        0.6370934247970581,
        0.9042040109634399,
    )
}

fn pose(x: f64, z: f64, yaw: f64) -> Pose {
    Pose {
        position: Vec3([x, 0., z]),
        yaw,
        pitch: 0.,
        roll: 0.,
        turret_yaw: 0.,
        gun_pitch: 0.,
    }
}

fn pair(second: Pose) -> ([Session; 2], CollisionScene) {
    let profile = Definition::read(
        include_bytes!("../tests/fixtures/controlled-ms1-profile.json").as_slice(),
    )
    .unwrap();
    let scene = flat_scene(&profile);
    let start = |pose| {
        let session = profile.clone().placed(pose).unwrap().build().unwrap();
        session.start(1, 1)
    };
    ([start(pose(0., 0., 0.)), start(second)], scene)
}

fn run(tanks: &mut [Session; 2], scene: &mut CollisionScene, frames: usize) {
    let mut touching = Default::default();
    let mut tanks: Vec<_> = tanks.iter_mut().map(|tank| (tank, ms1())).collect();
    for frame in 0..frames {
        let faults = advance_together(&mut tanks, &[], &mut touching, scene, 10_000, |_, _| ());
        assert_eq!(faults, [None, None], "frame {frame}");
    }
}

fn gap(tanks: &[Session; 2]) -> f64 {
    tanks[1].pose().position.0[2] - tanks[0].pose().position.0[2]
}

#[test]
fn a_driven_tank_stops_against_and_pushes_a_parked_tank_without_entering_it() {
    let (mut tanks, mut scene) = pair(pose(0., 6., 0.));
    run(&mut tanks, &mut scene, 60);
    let parked = tanks[1].pose().position.0;
    assert!((parked[2] - 6.).abs() < 0.01, "{parked:?}");
    tanks[0].input(1, 1, 1, 1, true).unwrap();
    let mut fastest = 0_f64;
    let length = ms1().half_length * 2.;
    for _ in 0..400 {
        run(&mut tanks, &mut scene, 1);
        fastest = fastest.max(tanks[0].hull(ms1()).velocity[1]);
        assert!(gap(&tanks) > length - 0.1, "{}", gap(&tanks));
    }
    let velocity = [0, 1].map(|i| tanks[i].hull(ms1()).velocity[1]);
    assert!(fastest > 3., "{fastest}");
    // The pair moves together, slower than the free approach.
    assert!(
        velocity[1] > 0.3 && velocity[1] < fastest * 0.7,
        "{velocity:?}"
    );
    assert!((velocity[0] - velocity[1]).abs() < 0.2, "{velocity:?}");
    assert!(tanks[1].pose().position.0[2] > parked[2] + 0.5);
    for tank in &tanks {
        let pose = tank.pose();
        assert!(pose.pitch.abs() < 0.1 && pose.roll.abs() < 0.1, "{pose:?}");
        assert!(pose.position.0[0].abs() < 0.05, "{pose:?}");
    }
}

#[test]
fn distant_tanks_keep_their_single_machine_motion() {
    let (mut tanks, mut scene) = pair(pose(20., 20., 1.));
    let ([mut alone, _], _) = pair(pose(20., 20., 1.));
    for session in [&mut tanks[0], &mut alone] {
        session.input(1, 1, 1, 9, true).unwrap();
    }
    run(&mut tanks, &mut scene, 120);
    for _ in 0..120 {
        assert_eq!(alone.advance(&mut scene, 10_000), None);
    }
    assert_eq!(tanks[0].snapshot(), alone.snapshot());
}

#[test]
fn a_disabled_wreck_still_blocks_and_a_faulted_body_does_not_yield() {
    let (mut tanks, mut scene) = pair(pose(0., 5., std::f64::consts::FRAC_PI_2));
    run(&mut tanks, &mut scene, 40);
    tanks[1].disable();
    assert_eq!(tanks[1].motion()["engine_enabled"], false);
    tanks[1].fault = Some("test".into());
    let fixed = tanks[1].pose().position;
    tanks[0].input(1, 1, 1, 1, true).unwrap();
    run(&mut tanks, &mut scene, 250);
    assert_eq!(tanks[1].pose().position, fixed);
    let reach = ms1().half_length + ms1().half_width;
    assert!((gap(&tanks) - reach).abs() < 0.1, "{}", gap(&tanks));
}

#[test]
fn placement_puts_the_presented_model_at_the_requested_pose() {
    let wanted = Pose {
        pitch: 0.12,
        roll: -0.2,
        ..pose(7., -3., -2.4)
    };
    let (tanks, _) = pair(wanted);
    let actual = tanks[1].pose();
    for (a, b) in [
        (actual.yaw, wanted.yaw),
        (actual.pitch, wanted.pitch),
        (actual.roll, wanted.roll),
    ] {
        assert!((a - b).abs() < 1e-6, "{actual:?}");
    }
    assert!((actual.position - wanted.position).length() < 1e-5);
}
