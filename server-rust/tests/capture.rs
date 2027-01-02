//! Parity of the base capture law with the working Python LAN server.
use serde_json::{Value, json};
use wot_offline_server::capture::{Bases, Status, Vehicle};
use wot_offline_server::geometry::Vec3;

fn assert_status(status: [Status; 2], expected: &Value, at: &str) {
    for (status, row) in status.iter().zip(expected.as_array().unwrap()) {
        assert_eq!(json!(status.points), row[0], "{at}");
        assert!(
            (status.time_left - row[1].as_f64().unwrap()).abs() < 1e-9,
            "{at}"
        );
        assert_eq!(json!(status.invaders), row[2], "{at}");
        assert!(!status.stopped);
    }
}

#[test]
fn circles_fill_and_lose_points_like_the_working_server() {
    let corpus: Value =
        serde_json::from_str(include_str!("fixtures/capture-reference.json")).unwrap();
    let place = |x: &Value, z: &Value| Vec3([x.as_f64().unwrap(), 7., z.as_f64().unwrap()]);
    let middle = |index: usize| place(&corpus["bases"][index][0], &corpus["bases"][index][1]);
    let mut captured = [0; 2];
    for (index, battle) in corpus["battles"].as_array().unwrap().iter().enumerate() {
        let mut bases = Bases::new([middle(0), middle(1)]);
        let mut vehicles = Vec::new();
        for (second, step) in battle.as_array().unwrap().iter().enumerate() {
            let at = format!("battle {index} second {second}");
            for id in step[0].as_array().unwrap() {
                bases.hurt(id.as_u64().unwrap() as u32);
            }
            if !step[1].is_null() {
                assert_status(bases.status(), &step[1], &at);
            }
            if let Some(present) = step[2].as_array() {
                vehicles = present
                    .iter()
                    .map(|row| Vehicle {
                        id: row[0].as_u64().unwrap() as u32,
                        team: row[1].as_u64().unwrap() as u8,
                        position: place(&row[2], &row[3]),
                    })
                    .collect();
            }
            let result = bases.second(&vehicles);
            assert_status(bases.status(), &step[3], &at);
            assert_eq!(!bases.invaders(1).is_empty(), step[3][0][2] != 0, "{at}");
            // The source announces the winner, the reason and the captured base.
            let expected = result.map(|team| json!([3 - team, "base captured", team]));
            assert_eq!(json!(expected), step[4], "{at}");
            if let Some(team) = result {
                captured[usize::from(team - 1)] += 1;
            }
        }
    }
    assert!(captured.iter().all(|&count| count > 0), "{captured:?}");
}

#[test]
fn a_new_battle_starts_with_empty_circles() {
    let mut bases = Bases::new([Vec3([0.; 3]), Vec3([500., 0., 0.])]);
    let invader = Vehicle {
        id: 1,
        team: 2,
        position: Vec3([0., 0., 50.]),
    };
    for _ in 0..99 {
        assert_eq!(bases.second(&[invader]), None);
    }
    assert_eq!(bases.status()[0].points, 99);
    bases.reset();
    assert_eq!(bases.status()[0], Status::default());
    for _ in 0..99 {
        assert_eq!(bases.second(&[invader]), None);
    }
    assert_eq!(bases.second(&[invader]), Some(1));
}
