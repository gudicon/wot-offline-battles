//! Ram laws against the working adapter, and one damaging contact's lifetime.
#[path = "support/box_target.rs"]
mod box_target;
use serde_json::Value;
use wot_offline_server::{
    geometry::Vec3,
    hull_contact::{Body, Shape},
    ram::{self, Episode, Touch},
    shot_geometry::Pose,
    target::{Definition, Target},
};

fn numbers<const N: usize>(value: &Value) -> [f64; N] {
    std::array::from_fn(|i| value[i].as_f64().unwrap())
}

fn close<const N: usize>(actual: [f64; N], expected: [f64; N]) -> bool {
    actual
        .iter()
        .zip(expected)
        .all(|(a, b)| (a - b).abs() < 1e-9)
}

#[test]
fn impact_face_contact_point_and_damage_match_the_working_adapter() {
    let corpus: Value = serde_json::from_str(include_str!("fixtures/ram-reference.json")).unwrap();
    let mut damaging = 0;
    for case in corpus["cases"].as_array().unwrap() {
        let [a, b]: [Body; 2] = std::array::from_fn(|i| {
            let row = &case["bodies"][i];
            let [half_width, half_length, lower, upper] = numbers(&row["shape"]);
            Body {
                position: numbers(&row["position"]),
                yaw: row["yaw"].as_f64().unwrap(),
                velocity: numbers(&row["velocity"]),
                mass: row["mass"].as_f64().unwrap(),
                shape: Shape {
                    half_width,
                    half_length,
                    lower,
                    upper,
                },
            }
        });
        match (ram::overlap_point(&a, &b), &case["point"]) {
            (None, Value::Null) => {}
            (Some(actual), expected) => assert!(close(actual, numbers(expected)), "{case}"),
            (None, _) => panic!("missing overlap {case}"),
        }
        match (ram::impact_normal(&a, &b), &case["normal"]) {
            (None, Value::Null) => {}
            (Some(actual), expected) if !expected.is_null() => {
                assert!(close(actual, numbers(expected)), "{case}");
                let expected: [u32; 2] = serde_json::from_value(case["damage"].clone()).unwrap();
                let closing = case["closing"].as_f64().unwrap();
                let losses =
                    ram::damage(closing, [a.mass, b.mass], numbers(&case["armor"]), [0.; 2]);
                assert_eq!(losses, expected, "{case}");
                damaging += u32::from(losses != [0; 2]);
            }
            other => panic!("impact differs: {other:?} {case}"),
        }
    }
    assert!(damaging > 100, "{damaging}");
}

/// `ram_damage` of the source with a spall liner of 1.2 on the first vehicle.
#[test]
fn controlled_impact_weakens_the_own_loss_and_adds_to_the_other() {
    let losses = |bonuses| ram::damage(12., [10_000., 20_000.], [15. * 1.2, 20.], bonuses);
    assert_eq!(losses([0.15, 0.]), [148, 97]);
    assert_eq!(losses([0.15, 0.1]), [163, 87]);
}

fn target(armor: f64) -> Target {
    Definition::read(
        serde_json::to_vec(&box_target::definition(armor))
            .unwrap()
            .as_slice(),
    )
    .unwrap()
    .build()
    .unwrap()
}

fn pose(z: f64, yaw: f64) -> Pose {
    Pose {
        position: Vec3([0., 0., z]),
        yaw,
        pitch: 0.,
        roll: 0.,
        turret_yaw: 0.,
        gun_pitch: 0.,
    }
}

/// The first vehicle drives forward into the tail of the second.
fn touch(target: &Target, speed: f64) -> Touch {
    let poses = [pose(0., 0.), pose(3.95, 0.)];
    Touch {
        poses,
        bodies: [0, 1].map(|i| Body {
            position: poses[i].position.0,
            yaw: poses[i].yaw,
            velocity: [0., if i == 0 { speed } else { 0. }],
            mass: 10_000.,
            shape: target.shape(),
        }),
    }
}

#[test]
fn one_impact_hurts_both_vehicles_once_until_they_part() {
    let (mut own, mut other) = (target(20.).twin(1, 1), target(20.));
    let mut episode = Episode::default();
    // 0.5 * 20 t * 100 = 1000; half each; (250 - 22) * 0.25 = 57.
    let hit = touch(&other, 10.);
    // A slow touch neither hurts nor spends the episode.
    let slow = touch(&other, 1.);
    assert!(
        episode
            .observe(Some(slow), [&mut own, &mut other])
            .is_none()
    );
    let ram = episode.observe(Some(hit), [&mut own, &mut other]).unwrap();
    assert!((ram.closing_speed - 10.).abs() < 1e-9);
    assert_eq!(
        ram.vehicles
            .map(|loss| (loss.vehicle_id, loss.armor, loss.damage, loss.health)),
        [(1, 20., 57, 43), (2, 20., 57, 43)]
    );
    assert!(episode.observe(Some(hit), [&mut own, &mut other]).is_none());
    assert!(episode.observe(None, [&mut own, &mut other]).is_none());
    // The next blow is limited to the remaining health, then wrecks are inert.
    let ram = episode.observe(Some(hit), [&mut own, &mut other]).unwrap();
    assert_eq!(
        ram.vehicles.map(|loss| (loss.damage, loss.health)),
        [(43, 0); 2]
    );
    episode.observe(None, [&mut own, &mut other]);
    assert!(episode.observe(Some(hit), [&mut own, &mut other]).is_none());
}

#[test]
fn contact_armor_is_the_structural_plate_behind_the_track() {
    let vehicle = target(20.);
    let hull = pose(0., 0.);
    // From the left the 5 mm track is crossed first and does not count.
    assert_eq!(
        vehicle.contact_armor(hull, Vec3([-1.4, 1., 0.]), [1., 0.]),
        Some(20.)
    );
    // The probe stops at the centre plane instead of finding the far side.
    assert_eq!(
        vehicle.contact_armor(hull, Vec3([0.5, 1., 0.]), [1., 0.]),
        None
    );
    assert_eq!(
        vehicle.contact_armor(hull, Vec3([0., 9., -2.]), [0., 1.]),
        None
    );
}
