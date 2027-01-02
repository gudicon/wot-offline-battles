//! Team decisions against the recorded ones of the working Python BotPlanner.
use super::*;
use crate::cover::Gun;
use crate::{
    navigation::tests::{corpus, flat, number},
    tactics::{Commander, DECISION_SECONDS, Profile, Sighting, Situation},
};
use serde_json::Value;

fn ids(value: &Value) -> BTreeSet<u32> {
    let values = value.as_array().unwrap().iter();
    values.map(|id| id.as_u64().unwrap() as u32).collect()
}

fn id(value: &Value) -> u32 {
    value.as_u64().unwrap() as u32
}

fn weights(value: &Value) -> Option<BTreeMap<String, f64>> {
    serde_json::from_value(value.clone()).unwrap()
}

fn lanes(value: &Value) -> Vec<Lane> {
    let lane = |lane: &Value| Lane {
        id: lane["id"].as_str().unwrap().into(),
        gates: lane["waypoints"]
            .as_array()
            .unwrap()
            .iter()
            .map(|gate| [number(&gate["x"]), number(&gate["z"])])
            .collect(),
        capacity: id(&lane["capacity"]) as usize,
        risk: number(&lane["risk"]),
        roles: weights(&lane["role_weights"]).unwrap(),
        classes: weights(&lane["class_weights"]),
    };
    value.as_array().unwrap().iter().map(lane).collect()
}

/// A crew of the recorded line-up and the commander which follows its duty.
struct Crew {
    member: Member,
    commander: Commander,
    lane: usize,
}

fn gates(lane: &Lane) -> Vec<Vec3> {
    let gates = lane.gates.iter();
    gates.map(|&[x, z]| Vec3([x, 0., z])).collect()
}

#[test]
fn a_team_shares_targets_lanes_and_bases_like_the_adapter() {
    let source = &corpus()["squads"];
    let lanes = lanes(&source["lanes"]);
    let mut modes = BTreeMap::new();
    for (index, case) in source["battles"].as_array().unwrap().iter().enumerate() {
        let bases = [0, 1].map(|side| flat(&case["bases"][side][0], &case["bases"][side][1]));
        let mut crews: BTreeMap<u32, Crew> = BTreeMap::new();
        for crew in case["crews"].as_array().unwrap() {
            let profile: Profile = serde_json::from_value(crew["profile"].clone()).unwrap();
            let (id, lane) = (id(&crew["id"]), id(&crew["lane"]) as usize);
            let member = Member {
                id,
                speed: number(&crew["speed"]),
                class: Class::of(&profile.class_tag),
                class_tag: profile.class_tag.clone(),
                roles: profile.roles.clone(),
                desired: profile.desired(),
                lane: Some(lane),
                armed: true,
                engagement: profile.engagement(),
                damage: number(&crew["damage"]),
                ..Member::default()
            };
            let mut commander = Commander::new(
                id,
                Default::default(),
                profile,
                gates(&lanes[lane]),
                None,
                Some(bases),
                &mut Random::default(),
            );
            commander.angles = false;
            crews.insert(
                id,
                Crew {
                    member,
                    commander,
                    lane,
                },
            );
        }
        let flag = |row: &Value, place: usize| row[place] == true;
        let reads = case["reads"].as_array().unwrap().iter().map(|row| {
            let reads = Reads {
                nearest: flag(row, 1),
                priority: flag(row, 2),
                retaliation: flag(row, 3),
                human: flag(row, 4),
                crossfire: flag(row, 5),
                flank: flag(row, 6),
            };
            (id(&row[0]), reads)
        });
        let reads = reads.collect();
        let mut squad = Squad::new(lanes.clone());
        for (step, row) in case["steps"].as_array().unwrap().iter().enumerate() {
            let now = (step + 1) as f64 * DECISION_SECONDS;
            for hit in row["hits"].as_array().unwrap() {
                squad.wounded(id(&hit[0]), id(&hit[1]), now);
            }
            let orders = row["crews"].as_array().unwrap();
            let members: Vec<Member> = orders
                .iter()
                .map(|row| Member {
                    position: flat(&row[1][0], &row[1][1]),
                    health: number(&row[2]) / 100.,
                    ready: flag(row, 3),
                    mobile: flag(row, 4),
                    ..crews[&id(&row[0])].member.clone()
                })
                .collect();
            let enemies = row["enemies"].as_array().unwrap();
            let hostiles: Vec<Hostile> = enemies
                .iter()
                .filter(|row| flag(row, 4))
                .map(|row| Hostile {
                    id: id(&row[0]),
                    human: row[0] == 40,
                    position: flat(&row[1][0], &row[1][1]),
                    health: id(&row[2]),
                    max_health: id(&row[3]),
                    class: Class::of(case["tags"][id(&row[0]) as usize - 40].as_str().unwrap()),
                    shooters: ids(&row[5]),
                    threatens: ids(&row[6]),
                    invades: flag(row, 7),
                })
                .collect();
            let duties = squad.decide_with(
                &Field {
                    members: &members,
                    hostiles: &hostiles,
                    living: &enemies.iter().map(|row| id(&row[0])).collect(),
                    base: Some(Base {
                        place: bases[0],
                        invaders: enemies.iter().filter(|row| flag(row, 7)).count(),
                        time_left: 60.,
                    }),
                    enemy_base: Some(bases[1]),
                    now,
                },
                &reads,
            );
            for (row, member) in orders.iter().zip(&members) {
                let at = format!("battle {index} step {step}: {row}");
                let duty = &duties[&member.id];
                let crew = crews.get_mut(&member.id).unwrap();
                let lane = duty.lane.or(crew.member.lane).unwrap();
                assert_eq!(lanes[lane].id, row[9].as_str().unwrap(), "{at}");
                if lane != crew.lane {
                    crew.commander.follow(gates(&lanes[lane]));
                    crew.lane = lane;
                }
                let focus = hostiles.iter().find(|v| Some(v.id) == duty.focus);
                let order = crew.commander.decide(
                    &Situation {
                        position: member.position,
                        yaw: 0.3,
                        speed: 3.,
                        health: member.health,
                        gun: Gun {
                            ready: member.ready,
                            ..Gun::default()
                        },
                        taken: &Default::default(),
                        seen: &Default::default(),
                        duty,
                        focus: focus.map(|enemy| Sighting {
                            id: enemy.id,
                            position: enemy.position,
                            shootable: enemy.shooters.contains(&member.id),
                        }),
                    },
                    now,
                );
                assert_eq!(order.mode.name(), row[6], "{at} {duty:?} {order:?}");
                assert_eq!(order.hold, flag(row, 7), "{at}");
                assert_eq!(order.target, row[5].as_u64().map(|id| id as u32), "{at}");
                let goal = flat(&row[8][0], &row[8][1]);
                assert!(distance(order.goal, goal) < 1e-3, "{at} {order:?}");
                *modes.entry(order.mode.name()).or_insert(0) += 1;
            }
        }
    }
    assert!(modes.len() >= 11, "{modes:?}");
}

#[test]
fn a_line_up_fills_its_lanes_by_role_and_keeps_artillery_apart() {
    let lanes = lanes(&corpus()["squads"]["lanes"]);
    let member = |id, class: &str, role: &str| Member {
        id,
        class: Class::of(class),
        class_tag: class.into(),
        roles: [(role.to_owned(), 1.)].into(),
        ..Member::default()
    };
    let mut members: Vec<_> = (1..=4)
        .map(|id| member(id, "heavyTank", "brawler"))
        .collect();
    members.extend((5..=7).map(|id| member(id, "lightTank", "scout")));
    members.extend((8..=9).map(|id| member(id, "SPG", "artillery")));
    let given = distribute(&lanes, &members);
    // The fourth heavy tank finds its lane full.
    assert_eq!(given[..3], [Some(0); 3]);
    assert_eq!(given[3..7], [Some(1); 4]);
    assert_ne!(given[7], given[8]);
}

#[test]
fn only_a_good_crew_prefers_a_player_over_a_nearer_crew() {
    let enemy = |id, human, range| Hostile {
        id,
        human,
        position: flat(&range, &0.0.into()),
        health: 100,
        max_health: 100,
        shooters: [1].into(),
        ..Hostile::default()
    };
    let hostiles = [enemy(8, false, 200.0.into()), enemy(9, true, 210.0.into())];
    for (rating, expected) in [(0., 8), (0.5, 8), (1., 9)] {
        let members = [Member {
            id: 1,
            skill: Skill::of(rating),
            armed: true,
            ready: true,
            engagement: 500.,
            ..Member::default()
        }];
        let field = Field {
            members: &members,
            hostiles: &hostiles,
            living: &[8, 9].into(),
            base: None,
            enemy_base: None,
            now: 1.,
        };
        let duties = Squad::default().decide(&field, &mut Random::seeded(3));
        assert_eq!(duties[&1].focus, Some(expected));
    }
}
