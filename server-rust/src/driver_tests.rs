//! Parity with the working Python LocalDriver.
use super::*;
use crate::navigation::tests::{corpus, flat, number};
use std::collections::BTreeSet;

struct Walls {
    walls: Vec<[f64; 2]>,
    tight: bool,
}

impl Walls {
    fn blocked(&self, yaw: f64, spread: f64) -> bool {
        let mut walls = self.walls.iter();
        walls.any(|[centre, width]| wrap(yaw - centre).abs() < width * spread)
    }
}

impl Surroundings for Walls {
    fn clear(&self, yaw: f64, distance: Option<f64>) -> bool {
        !self.blocked(yaw, if distance.is_some() { 0.5 } else { 1. })
    }

    fn fits(&self, yaw: f64) -> bool {
        !(self.tight && self.blocked(yaw, 1.))
    }
}

#[test]
fn steering_avoidance_and_recovery_follow_the_adapter() {
    let mut seen = BTreeSet::new();
    for (index, case) in corpus()["drives"].as_array().unwrap().iter().enumerate() {
        let surroundings = Walls {
            walls: serde_json::from_value(case["walls"].clone()).unwrap(),
            tight: case["tight"] == true,
        };
        let (place, yaw) = (&case["other"][0], number(&case["other"][1]));
        let other = Obstacle {
            position: flat(&place[0], &place[2]),
            yaw,
            half: [3.5, 1.7],
        };
        let mut target = flat(&case["target"][0], &case["target"][2]);
        target.0[1] = number(&case["target"][1]);
        let mut driver = Driver::default();
        for (step, row) in case["steps"].as_array().unwrap().iter().enumerate() {
            let steering = driver.drive(&Situation {
                hull: Obstacle {
                    position: flat(&row[0], &row[1]),
                    yaw: number(&row[2]),
                    half: [3.5, 1.7],
                },
                target,
                neighbour: Some(other),
                surroundings: &surroundings,
                moving: row[3] == true,
                turning: 0.,
                seconds: 0.15,
            });
            let action = match steering.action {
                Action::Arrived => "arrived",
                Action::Drive => "drive",
                Action::Avoid => "avoid",
                Action::Reverse => "reverse_turn",
                Action::Pivot => "pivot_recovery",
                Action::Blocked => "blocked",
            };
            seen.insert(action);
            assert_eq!(action, row[4], "case {index} step {step}");
            for (actual, expected) in [
                (steering.throttle, &row[5]),
                (steering.turn, &row[6]),
                (steering.yaw, &row[7]),
            ] {
                let difference = wrap(actual - number(expected)).abs();
                assert!(
                    difference < 1e-5,
                    "case {index} step {step}: {steering:?} {row}"
                );
            }
        }
    }
    assert_eq!(seen.len(), 6, "{seen:?}");
}
