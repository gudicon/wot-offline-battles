//! Parity with the working Python BotPlanner for one vehicle and one enemy.
use super::*;
use crate::cover::Candidate;
use crate::navigation::tests::{corpus, flat, number};
use crate::squad::{Base, Class, Field, Hostile, Member, Squad};
use std::collections::BTreeSet;

#[test]
fn a_lone_crew_routes_engages_and_withdraws_like_the_adapter() {
    let seen = replay(&corpus()["engagements"]);
    assert_eq!(seen.len(), 14, "{seen:?}");
}

#[test]
fn a_crew_goes_behind_cover_and_comes_out_to_fire_like_the_adapter() {
    let seen = replay(&corpus()["covers"]);
    for name in ["take_cover", "cover_hold", "cover_peek", "cover_return"] {
        assert!(seen.iter().any(|(mode, _)| *mode == name), "{name}");
    }
}

/// Feed the same inputs as the source and compare every order.
fn replay(cases: &serde_json::Value) -> BTreeSet<(&'static str, bool)> {
    let mut seen = BTreeSet::new();
    for (index, case) in cases.as_array().unwrap().iter().enumerate() {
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
        let mut commander = Commander::new(
            id,
            Default::default(),
            profile,
            lane,
            base,
            objectives,
            &mut Random::default(),
        );
        commander.angles = angles;
        commander.cover.chance = 1.;
        let artillery = commander.profile.artillery();
        let engagement = commander.profile.engagement();
        let mut squad = Squad::default();
        for (step, row) in case["steps"].as_array().unwrap().iter().enumerate() {
            let now = (step + 1) as f64;
            let damage = number(&row[8]);
            if damage > 0. {
                commander.hit = Some(Hit {
                    at: now,
                    damage: damage / 100.,
                    withdraws: case["withdraws"] == true,
                });
                squad.wounded(id, 99, now);
            }
            let position = flat(&row[0][0], &row[0][1]);
            let invaded = row.get(14).is_some_and(|value| value == true);
            let member = Member {
                id,
                position,
                health: number(&row[3]) / 100.,
                class: if artillery {
                    Class::Artillery
                } else {
                    Class::Other
                },
                mobile: row.get(15).is_none_or(|value| value == true),
                ready: row[4] == true,
                armed: true,
                cover: commander.cover.target(),
                engagement,
                ..Member::default()
            };
            let shootable = row[7] == true;
            let enemy = Hostile {
                id: 99,
                position: flat(&row[5][0], &row[5][1]),
                health: 100,
                max_health: 100,
                shooters: shootable.then_some(id).into_iter().collect(),
                invades: invaded,
                ..Hostile::default()
            };
            let hostile = if row[6] == true {
                vec![enemy.clone()]
            } else {
                Vec::new()
            };
            let duties = squad.decide(
                &Field {
                    members: &[member],
                    hostiles: &hostile,
                    living: &[99].into(),
                    base: objectives.map(|[place, _]| Base {
                        place,
                        invaders: usize::from(invaded),
                        time_left: 90.,
                    }),
                    enemy_base: objectives.map(|[_, place]| place),
                    now,
                },
                &mut Random::default(),
            );
            let duty = &duties[&id];
            let extra = row.as_array().unwrap().last().unwrap();
            let places = extra["places"].as_array();
            let places = places.into_iter().flatten().map(|v| Candidate {
                id: v["id"].as_i64().unwrap(),
                place: flat(&v["place"][0], &v["place"][1]),
                peek: flat(&v["peek"][0], &v["peek"][1]),
                travel: number(&v["travel"]),
                alignment: number(&v["alignment"]),
                occlusion: number(&v["occlusion"]),
                exposure: number(&v["exposure"]),
                slope: number(&v["slope"]),
                congestion: number(&v["congestion"]),
            });
            commander.cover.learn(99, places.collect(), now);
            let order = commander.decide(
                &Situation {
                    position,
                    yaw: number(&row[1]),
                    speed: number(&row[2]),
                    health: number(&row[3]) / 100.,
                    gun: Gun {
                        ready: row[4] == true,
                        shots: extra["shots"].as_u64().unwrap_or(0),
                        follows: extra["follows"] == true,
                        reload: if row[4] == true { 0. } else { 2. },
                        bursting: false,
                        rolling: false,
                    },
                    taken: &Default::default(),
                    seen: &hostile.iter().map(|enemy| enemy.id).collect(),
                    duty,
                    focus: duty.focus.map(|id| Sighting {
                        id,
                        position: enemy.position,
                        shootable,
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
    seen
}

#[test]
fn a_profile_of_an_unknown_class_is_refused() {
    let mut profile: Profile =
        serde_json::from_value(corpus()["engagements"][0]["profile"].clone()).unwrap();
    profile.class_tag = "observer".into();
    assert_eq!(profile.validate(), Err("invalid_crew_profile"));
}
