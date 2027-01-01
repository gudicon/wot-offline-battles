//! Parity with the working Python BotPlanner for one vehicle and one enemy.
use super::*;
use crate::navigation::tests::{corpus, flat, number};
use std::collections::BTreeSet;

#[test]
fn a_lone_crew_routes_engages_and_withdraws_like_the_adapter() {
    let mut seen = BTreeSet::new();
    for (index, case) in corpus()["engagements"]
        .as_array()
        .unwrap()
        .iter()
        .enumerate()
    {
        let profile: Profile = serde_json::from_value(case["profile"].clone()).unwrap();
        profile.validate().unwrap();
        let fire_range = profile.fire();
        let gates = case["lane"].as_array().unwrap();
        let lane = gates.iter().map(|gate| flat(&gate[0], &gate[1])).collect();
        let id = case["id"].as_u64().unwrap() as u32;
        let base = &case["enemy_base"];
        let base = (!base.is_null()).then(|| flat(&base[0], &base[1]));
        let bases = &case["objectives"];
        let objectives =
            (!bases.is_null()).then(|| [0, 1].map(|side| flat(&bases[side][0], &bases[side][1])));
        let angles = case["angles"] == true && profile.may_angle();
        let mut commander =
            Commander::new(id, profile, lane, base, objectives, &mut Random::default());
        commander.angles = angles;
        for (step, row) in case["steps"].as_array().unwrap().iter().enumerate() {
            let now = (step + 1) as f64;
            let damage = number(&row[8]);
            if damage > 0. {
                commander.hit = Some(Hit {
                    at: now,
                    damage: damage / 100.,
                    withdraws: case["withdraws"] == true,
                });
            }
            let position = flat(&row[0][0], &row[0][1]);
            let order = commander.decide(
                &Situation {
                    position,
                    yaw: number(&row[1]),
                    speed: number(&row[2]),
                    health: number(&row[3]) / 100.,
                    weapon_ready: row[4] == true,
                    invaded: row.get(14).is_some_and(|value| value == true),
                    mobile: row.get(15).is_none_or(|value| value == true),
                    enemy: Some(Sighting {
                        position: flat(&row[5][0], &row[5][1]),
                        visible: row[6] == true,
                        shootable: row[7] == true,
                    }),
                },
                now,
            );
            let at = format!("case {index} step {step}: {order:?} {row}");
            assert_eq!(order.mode.name(), row[9], "{at}");
            assert_eq!(order.hold, row[12] == true, "{at}");
            assert!(
                distance(order.goal, flat(&row[10][0], &row[10][1])) < 1e-3,
                "{at}"
            );
            let face = |value: &serde_json::Value| flat(&value[0], &value[1]);
            let expected = if row[11].is_null() {
                &row[10]
            } else {
                &row[11]
            };
            let actual = order.face.unwrap_or(order.goal);
            assert!(distance(actual, face(expected)) < 1e-3, "{at}");
            // The gun owner knows its loaded round and the runtime its range.
            let range = distance(position, flat(&row[5][0], &row[5][1]));
            let fires = row[13] == true && range <= fire_range;
            assert_eq!(order.fire && row[4] == true, fires, "{at}");
            seen.insert((order.mode.name(), order.hold));
        }
    }
    assert_eq!(seen.len(), 14, "{seen:?}");
}

#[test]
fn a_profile_of_an_unknown_class_is_refused() {
    let mut profile: Profile =
        serde_json::from_value(corpus()["engagements"][0]["profile"].clone()).unwrap();
    profile.class_tag = "observer".into();
    assert_eq!(profile.validate(), Err("invalid_crew_profile"));
}
