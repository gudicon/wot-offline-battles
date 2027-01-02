//! A whole crew over the controlled machine: its lane, physics and scenery.
use super::*;
use crate::{
    navigation::tests::corpus,
    squad::{Base, Field, Hostile, Squad},
    tank::{
        Definition,
        handling_tests::{flat_scene, instance_scene},
    },
    target,
};
use serde_json::{Value, json};
use std::fs::File;

use crate::box_target;

struct Trial {
    crew: Opponent,
    scene: CollisionScene,
    body: Session,
    own: Target,
    player: Target,
    random: Random,
    shells: Projectiles,
    /// The player stands in the circle of the crew's base.
    invades: bool,
    squad: Squad,
    stands: Option<[Vec3; 2]>,
    clock: f64,
    decides: f64,
}

impl Trial {
    fn new(profile: &Definition, scene: CollisionScene, graph: Graph, lane: &str) -> Self {
        let gates = graph.lane(2, lane).unwrap();
        let toward = gates[1] - gates[0];
        let mut definition = box_target::definition(16.);
        definition["map_identity"] = serde_json::to_value(&profile.map_identity).unwrap();
        definition["pose"]["position"] = json!((gates[0] + Vec3([0., 0.1, 0.])).0);
        definition["pose"]["yaw"] = json!(toward.0[0].atan2(toward.0[2]));
        let definition = serde_json::to_vec(&definition).unwrap();
        let own = target::Definition::read(definition.as_slice()).unwrap();
        let own = own.build().unwrap();
        let body = profile.clone().placed(own.pose()).unwrap().build().unwrap();
        let gunnery = serde_json::from_value(json!({"turret_speed":4.,"gun_speed":2.,
            "yaw_limits":null,"minimum_pitch":[[0.,-0.4],[6.2831855,-0.4]],
            "maximum_pitch":[[0.,0.2],[6.2831855,0.2]],"static_pitch":null,
            "dispersion_angle":0.002,"after_shot":1.5,"after_shot_in_burst":0.5,"turret_factor":0.05,
            "movement_factor":0.1,"rotation_factor":0.1,"aiming_time":1.}));
        let traits = serde_json::from_value(json!({"class_tag":"mediumTank",
            "dominant_role":"brawler","roles":{"brawler":0.46,"flanker":0.4},
            "desired_range":72.,"fire_range":160.,"armor":16.}));
        let mut body = body.start(owner(2), 1);
        let gun = json!({"shells":[{"id":101,"ammunition":60,"speed":400.,"gravity":9.81,
            "max_distance":720.,"impact":{"kind":"ARMOR_PIERCING","caliber":37.,"damage":30.,
                "devices":30.,"piercing":[60.,60.]}}],
            "selected":0,"clip_size":1,"reload_us":2_500_000,"clip_reload_us":1,"burst":{"count":1,"interval_us":0}});
        let gun = serde_json::from_value(gun).unwrap();
        body.configure_gun(owner(2), 1, &profile.selection, &gun)
            .unwrap();
        let mut random = Random::seeded(7);
        let (squad, stands) = (Squad::new(graph.lanes(2)), graph.capture_stands());
        let crew = Opponent::new(
            2,
            Orders::Advance(Advance {
                team: 2,
                lane: Some(lane.into()),
            }),
            gunnery.unwrap(),
            Some(traits.unwrap()),
            Some(Arc::new(graph)),
            2,
            Default::default(),
            &mut random,
        );
        Self {
            crew: crew.unwrap(),
            scene,
            body,
            player: own.twin(1, 1),
            own,
            random,
            shells: Projectiles::default(),
            invades: false,
            squad,
            stands,
            clock: 0.,
            decides: 0.,
        }
    }

    /// One 50 ms room tick; the player's place is known or not.
    fn tick(&mut self, player: Vec3, spotted: bool) -> Vec3 {
        assert_eq!(self.body.advance(&mut self.scene, 50_000), None);
        self.own.place(self.body.pose());
        let mut pose = self.player.pose();
        pose.position = player;
        self.player.place(pose);
        let visible = spotted && self.player.alive();
        self.clock += 0.05;
        if self.clock >= self.decides {
            self.decides += crate::tactics::DECISION_SECONDS;
            self.decide(visible);
        }
        let enemy = (visible && self.crew.focus() == Some(self.player.id)).then_some(Enemy {
            vehicle: &self.player,
            velocity: Vec3::default(),
        });
        let half = self.body.half_extents();
        let beside = Obstacle {
            position: player,
            yaw: 0.,
            half,
        };
        self.crew.advance(
            0.05,
            &mut self.body,
            &mut self.own,
            Around {
                enemy,
                neighbours: &[beside],
                allies: &[],
                wrecks: &[],
            },
            &self.scene,
            &mut self.random,
            &mut self.shells,
        );
        self.own.pose().position
    }

    /// The team pass of a battle with one crew and one enemy.
    fn decide(&mut self, visible: bool) {
        let clear = self
            .crew
            .shoots(&self.own, &self.body, &self.player, &self.scene, &[]);
        let ids = |clear: bool| clear.then_some(self.own.id).into_iter().collect();
        let place = self.player.pose().position;
        let hostile = Hostile {
            id: self.player.id,
            human: true,
            position: place,
            health: self.player.health(),
            max_health: self.player.max_health(),
            class: Class::Other,
            shooters: ids(clear),
            threatens: ids(open(&self.player, &self.own, &self.scene, &[])),
            invades: self.invades,
        };
        let hostiles = Vec::from_iter(visible.then_some(hostile));
        let stands = self.stands;
        let members = [self.crew.member(&self.own, &self.body, Some(0))];
        let duties = self.squad.decide(
            &Field {
                members: &members,
                hostiles: &hostiles,
                living: &[self.player.id].into(),
                base: stands.map(|[_, own]| Base {
                    place: own,
                    invaders: usize::from(self.invades),
                    time_left: 100.,
                }),
                enemy_base: stands.map(|[enemy, _]| enemy),
                now: self.clock,
            },
            &mut self.random,
        );
        let sighting = visible.then_some((place, clear));
        self.crew.brief(
            &duties[&self.own.id],
            sighting,
            None,
            &self.own,
            &self.body,
            &Default::default(),
            &visible.then_some(self.player.id).into_iter().collect(),
        );
    }
}

fn profile() -> Definition {
    let source = include_bytes!("../tests/fixtures/controlled-ms1-profile.json");
    let mut profile = Definition::read(source.as_slice()).unwrap();
    profile.limits = Some(crate::tank::Limits {
        forward: 8.88896,
        backward: 2.22224,
        traverse: 0.8377580409572782,
    });
    profile
}

fn drive_lane(trial: &mut Trial, gates: &[Vec3], seconds: f64) -> Vec<(f64, Vec3)> {
    let far = gates[0] + Vec3([-4000., 0., -4000.]);
    let mut passed = 1;
    let mut track = Vec::new();
    for tick in 0..(seconds / 0.05) as usize {
        let position = trial.tick(far, false);
        if passed < gates.len() && distance(position, gates[passed]) < 14. {
            eprintln!("gate {passed} after {:.1} s", tick as f64 * 0.05);
            passed += 1;
        }
        if tick % 20 == 0 {
            track.push((tick as f64 * 0.05, position));
        }
    }
    for (time, position) in track.iter().step_by(10) {
        eprintln!("{time:.0} s: {:.1} {:.1}", position.0[0], position.0[2]);
    }
    assert_eq!(passed, gates.len(), "the crew never finished its lane");
    track
}

#[test]
fn a_crew_drives_its_lane_around_obstacles_and_settles_at_the_last_gate() {
    let profile = profile();
    let asset: Value = corpus()["graph"].clone();
    let read = || Graph::read(asset.to_string().as_bytes()).unwrap();
    let (graph, gates) = (read(), read().lane(2, "lane").unwrap());
    // Physics stands on the flat test ground, not on the synthetic heights.
    let mut trial = Trial::new(&profile, flat_scene(&profile), read(), "lane");
    let track = drive_lane(&mut trial, &gates, 120.);
    for (time, position) in &track {
        // The uneroded synthetic cells leave a corner to a turning hull.
        let near = [[0., 0.], [2., 0.], [-2., 0.], [0., 2.], [0., -2.]]
            .iter()
            .any(|&[x, z]| graph.supports(*position + Vec3([x, 0., z])));
        assert!(near, "left the ways at {time}: {position:?}");
    }
    let (_, last) = track[track.len() - 1];
    let (_, earlier) = track[track.len() - 6];
    assert!(distance(last, earlier) < 0.5, "{earlier:?} {last:?}");
}

#[test]
fn a_crew_closes_on_a_spotted_player_and_halts_at_its_engagement_range() {
    let profile = profile();
    let graph = Graph::read(corpus()["graph"].to_string().as_bytes()).unwrap();
    let mut trial = Trial::new(&profile, flat_scene(&profile), graph, "lane");
    let player = Vec3([136., 0., 136.]);
    let mut position = trial.tick(player, true);
    assert_eq!(trial.crew.order().unwrap().mode.name(), "advance_contact");
    for _ in 0..1200 {
        position = trial.tick(player, true);
    }
    let order = trial.crew.order().unwrap();
    assert!(order.hold && order.fire, "{position:?} {order:?}");
    let range = distance(position, player);
    assert!((40. ..160.).contains(&range), "{range}");
    assert!(distance(trial.tick(player, true), position) < 0.05);
}

#[test]
fn a_hit_makes_the_engaged_crew_drive_back_out_of_range() {
    let profile = profile();
    let graph = Graph::read(corpus()["graph"].to_string().as_bytes()).unwrap();
    let mut trial = Trial::new(&profile, flat_scene(&profile), graph, "lane");
    let player = Vec3([136., 0., 136.]);
    let mut stand = trial.tick(player, true);
    for _ in 0..1200 {
        stand = trial.tick(player, true);
    }
    let mut furthest = 0_f64;
    for tick in 0..1200 {
        // Whether one hit is answered by a withdrawal is a roll.
        if tick % 100 == 0 {
            trial.crew.wounded(0.25, &mut trial.random);
        }
        let position = trial.tick(player, true);
        if trial.crew.order().unwrap().mode == crate::tactics::Mode::UnderFire {
            furthest = furthest.max(distance(position, player) - distance(stand, player));
        }
    }
    assert!(furthest > 10., "{furthest}");
}

#[test]
fn an_enemy_beyond_the_gun_elevation_is_no_reason_to_stop() {
    let profile = profile();
    let graph = Graph::read(corpus()["graph"].to_string().as_bytes()).unwrap();
    let mut trial = Trial::new(&profile, flat_scene(&profile), graph, "lane");
    // 0.6 rad above the bore, which rises by 0.4 rad.
    let start = trial.tick(Vec3([60., 36., 8.]), true);
    let mut position = start;
    for _ in 0..100 {
        position = trial.tick(start + Vec3([52., 36., 0.]), true);
    }
    let order = trial.crew.order().unwrap();
    assert_eq!((order.mode.name(), order.fire), ("route", false));
    assert_eq!(trial.crew.shots, 0);
    assert!(distance(position, start) > 10., "{position:?}");
}

/// A tank destroyer's gun: 0.1 rad to each side.
fn casemate(trial: &mut Trial) {
    trial.crew.gunnery.yaw_limits = Some([-0.1, 0.1]);
}

#[test]
fn a_patrolling_casemate_stands_to_face_its_target_and_then_drives_on() {
    let profile = profile();
    let graph = Graph::read(corpus()["graph"].to_string().as_bytes()).unwrap();
    let mut trial = Trial::new(&profile, flat_scene(&profile), graph, "lane");
    casemate(&mut trial);
    let start = trial.own.pose();
    let away = |angle: f64, metres: f64| {
        let yaw = start.yaw + angle;
        start.position + Vec3([yaw.sin(), 0., yaw.cos()]) * metres
    };
    let goal = away(0., 30.);
    trial.crew.helm = Helm::Patrol(PatrolDriver {
        patrol: Patrol {
            route: vec![[goal.0[0], goal.0[2]]],
            halt_seconds: 1.,
        },
        waypoint: 0,
        halt: 0.,
        closest: f64::INFINITY,
        blocked: 0.,
    });
    for side in [2., -2.5] {
        let (player, shots) = (away(side, 60.), trial.crew.shots);
        let stand = trial.own.pose().position;
        for _ in 0..300 {
            trial.tick(player, true);
        }
        let pose = trial.own.pose();
        let bearing = player - pose.position;
        let error = wrap(bearing.0[0].atan2(bearing.0[2]) - pose.yaw);
        assert!(error.abs() < 0.12, "{side}: {error}");
        assert!(
            trial.crew.shots >= shots + 2,
            "{side}: {}",
            trial.crew.shots
        );
        assert!(distance(stand, pose.position) < 2., "{side}");
    }
    let stand = trial.own.pose().position;
    for _ in 0..200 {
        trial.tick(away(2., 60.), false);
    }
    assert!(distance(trial.own.pose().position, stand) > 10.);
}

#[test]
fn a_siege_crew_settles_down_to_shoot_and_rises_without_a_target() {
    let profile = profile();
    let graph = Graph::read(corpus()["graph"].to_string().as_bytes()).unwrap();
    let mut trial = Trial::new(&profile, flat_scene(&profile), graph, "lane");
    casemate(&mut trial);
    let siege = crate::siege::tests::udes();
    trial.body.mount_hull(Some([-0.1, 0.1]), Some(siege));
    trial.crew.gunnery.siege = Some(
        serde_json::from_value(json!({
            "minimum_pitch":[[0.,-0.4],[6.2831855,-0.4]],"maximum_pitch":[[0.,0.]],
            "dispersion_angle":0.001,"aiming_time":1.}))
        .unwrap(),
    );
    let start = trial.own.pose();
    let player = start.position + Vec3([start.yaw.sin(), 0., start.yaw.cos()]) * 60.;
    trial.crew.helm = Helm::Patrol(PatrolDriver {
        patrol: Patrol {
            route: vec![[player.0[0], player.0[2]]],
            halt_seconds: 1.,
        },
        waypoint: 0,
        halt: 0.,
        closest: f64::INFINITY,
        blocked: 0.,
    });
    let mut settled = 0;
    for _ in 0..300 {
        let shots = trial.crew.shots;
        trial.tick(player, true);
        let state = trial.body.siege().unwrap();
        if trial.crew.shots > shots {
            assert!(!state.switching());
            settled += usize::from(state.enabled());
        }
    }
    assert!(trial.body.siege().unwrap().enabled());
    assert!(settled >= 2, "{settled}");
    for _ in 0..120 {
        trial.tick(player, false);
    }
    assert_eq!(trial.body.siege().unwrap().wire(), [0, 0]);
}

#[test]
fn a_casemate_on_its_lane_turns_to_a_player_beside_it() {
    let profile = profile();
    let graph = Graph::read(corpus()["graph"].to_string().as_bytes()).unwrap();
    let mut trial = Trial::new(&profile, flat_scene(&profile), graph, "lane");
    casemate(&mut trial);
    let start = trial.own.pose();
    let yaw = start.yaw + 2.;
    let player = start.position + Vec3([yaw.sin(), 0., yaw.cos()]) * 60.;
    for _ in 0..400 {
        trial.tick(player, true);
    }
    let pose = trial.own.pose();
    let bearing = player - pose.position;
    let error = wrap(bearing.0[0].atan2(bearing.0[2]) - pose.yaw);
    assert!(error.abs() < 0.12, "{error} {:?}", trial.crew.order());
    assert!(trial.crew.shots >= 2, "{}", trial.crew.shots);
}

/// A howitzer on its battery, which shoots over what it cannot see through.
fn howitzer(trial: &mut Trial, profile: &Definition) {
    trial.crew.artillery = true;
    trial.crew.gunnery.minimum_pitch = vec![[0., -1.5], [std::f64::consts::TAU, -1.5]];
    let gun = json!({"shells":[{"id":101,"ammunition":60,"speed":60.,"gravity":9.81,
        "max_distance":1200.,"impact":{"kind":"HIGH_EXPLOSIVE","caliber":150.,"damage":300.,
            "devices":100.,"piercing":[75.,75.],"explosion":{"radius":5.,"damage_factor":1.,
            "absorption_factor":1.,"edge_damage_factor":0.15}}}],
        "selected":0,"clip_size":1,"reload_us":2_500_000,"clip_reload_us":1,
        "burst":{"count":1,"interval_us":0}});
    let gun: crate::gun::Definition = serde_json::from_value(gun).unwrap();
    let body = profile.clone().placed(trial.own.pose()).unwrap();
    trial.body = body.build().unwrap().start(owner(2), 1);
    trial
        .body
        .configure_gun(owner(2), 1, &profile.selection, &gun)
        .unwrap();
}

/// A wall of one height across the line from the crew to a player 120 m away.
fn walled(profile: &Definition, height: f32) -> (Trial, Vec3) {
    let graph = Graph::read(corpus()["graph"].to_string().as_bytes()).unwrap();
    let gates = graph.lane(2, "lane").unwrap();
    let wall = [
        [-200., -1., 60., 400., height, 60., 400., -1., 60.],
        [-200., -1., 60., -200., height, 60., 400., height, 60.],
    ];
    let scene = instance_scene(profile, &wall.map(|face| (face, 1, 0)));
    let mut trial = Trial::new(profile, scene, graph, "lane");
    howitzer(&mut trial, profile);
    let stand = trial.own.pose().position;
    trial.crew.helm = Helm::Patrol(PatrolDriver {
        patrol: Patrol {
            route: vec![[gates[0].0[0], gates[0].0[2]]],
            halt_seconds: 60.,
        },
        waypoint: 0,
        halt: 0.,
        closest: f64::INFINITY,
        blocked: 0.,
    });
    (trial, stand + Vec3([0., 0., 120.]))
}

#[test]
fn a_crew_fights_from_behind_a_wall_which_hides_it_while_it_reloads() {
    let profile = profile();
    let graph = || {
        // The ground of this scene is level, and the graph must agree.
        let mut graph = corpus()["graph"].clone();
        for height in graph["heights_mm"].as_array_mut().unwrap() {
            if !height.is_null() {
                *height = json!(0);
            }
        }
        Graph::read(graph.to_string().as_bytes()).unwrap()
    };
    let start = Trial::new(&profile, flat_scene(&profile), graph(), "lane")
        .own
        .pose();
    let ahead = Vec3([start.yaw.sin(), 0., start.yaw.cos()]);
    let right = Vec3([ahead.0[2], 0., -ahead.0[0]]);
    let player = start.position + ahead * 60.;
    // A wall before one of the two sides, a few metres closer to the player.
    let post = |aside: f64, height: f64| {
        let point = start.position + ahead * 4. + right * aside + Vec3([0., height, 0.]);
        point.0.map(|value| value as f32)
    };
    let face = |corners: [[f32; 3]; 3]| {
        let flat: Vec<f32> = corners.concat();
        (<[f32; 9]>::try_from(flat).unwrap(), 1, 0)
    };
    let faces: Vec<_> = [[4.6, 18.], [-18., -4.6]]
        .into_iter()
        .flat_map(|[a, b]| {
            let (low, high) = (-1., 6.);
            [
                face([post(a, low), post(b, high), post(b, low)]),
                face([post(a, low), post(a, high), post(b, high)]),
            ]
        })
        .collect();
    let mut trial = Trial::new(&profile, instance_scene(&profile, &faces), graph(), "lane");
    let Helm::Lane(lane) = &mut trial.crew.helm else {
        panic!()
    };
    lane.commander.cover.chance = 1.;
    let (mut modes, mut hidden) = (std::collections::BTreeMap::new(), 0);
    for tick in 0..1200 {
        if tick % 20 == 0 && trial.crew.seeks_cover().is_some() {
            trial.crew.survey(
                &trial.own,
                &trial.body,
                &[&trial.player],
                &[],
                &[],
                &trial.scene,
            );
        }
        trial.tick(player, true);
        if let Some(order) = trial.crew.order() {
            *modes.entry(order.mode.name()).or_insert(0) += 1;
            let seen = open(&trial.player, &trial.own, &trial.scene, &[]);
            hidden += usize::from(order.mode == Mode::CoverHold && !seen);
        }
    }
    let text = format!("{modes:?} hidden {hidden} shots {}", trial.crew.shots);
    for mode in ["take_cover", "cover_hold", "cover_peek", "cover_return"] {
        assert!(modes.contains_key(mode), "{text}");
    }
    assert!(hidden > 300 && trial.crew.shots >= 6, "{text}");
}

#[test]
fn artillery_lobs_its_shell_over_a_wall_which_stops_the_flat_arc() {
    let profile = profile();
    // The low arc rises about 5 m at this range and the high arc above 170 m.
    for (height, steep, fires) in [(0.5, false, true), (40., true, true), (400., true, false)] {
        let (mut trial, player) = walled(&profile, height);
        for _ in 0..200 {
            trial.tick(player, true);
        }
        assert_eq!(trial.crew.shots > 0, fires, "wall of {height} m");
        if fires {
            let pitch = -trial.own.pose().gun_pitch;
            assert_eq!(pitch > 0.8, steep, "wall of {height} m: {pitch}");
        }
    }
}

#[test]
fn artillery_neither_fires_at_an_unseen_enemy_nor_without_an_arc_in_range() {
    let profile = profile();
    let (mut trial, player) = walled(&profile, 0.5);
    for _ in 0..100 {
        trial.tick(player, false);
    }
    assert_eq!(trial.crew.shots, 0);
    // 60 m/s carries a shell 367 m at most.
    for _ in 0..100 {
        trial.tick(player + Vec3([0., 0., 400.]), true);
    }
    assert_eq!(trial.crew.shots, 0);
}

#[test]
fn a_heading_into_a_wall_is_refused_and_the_way_beside_it_is_not() {
    let profile = profile();
    let graph = Graph::read(corpus()["graph"].to_string().as_bytes()).unwrap();
    // A wall across +X, five metres before the crew at (8, 8).
    let wall = [
        [13., -1., -4., 13., 4., -4., 13., 4., 20.],
        [13., -1., -4., 13., 4., 20., 13., -1., 20.],
    ];
    let scene = instance_scene(&profile, &wall.map(|face| (face, 1, 0)));
    let mut trial = Trial::new(&profile, scene, graph, "lane");
    for _ in 0..40 {
        assert_eq!(trial.body.advance(&mut trial.scene, 50_000), None);
    }
    let clear = |yaw: f64| trial.body.path_clear(&trial.scene, yaw, 4.);
    assert!(!clear(PI / 2.));
    assert!(clear(0.) && clear(-PI / 2.));
}

#[test]
#[ignore = "requires WOT_0922_TANK_PROFILE, WOT_0922_COLLISION and WOT_0922_ENVIRONMENT"]
fn a_crew_drives_every_lane_of_an_exported_map() {
    let open = |name: &str| File::open(std::env::var(name).unwrap()).unwrap();
    let profile = Definition::read(open("WOT_0922_TANK_PROFILE")).unwrap();
    let map = format!("../navgraphs/{}.json", profile.map_identity.map);
    let read = || Graph::read(File::open(&map).unwrap()).unwrap();
    let lanes = std::env::var("WOT_0922_LANES").unwrap();
    for lane in lanes.split(',') {
        eprintln!("lane {lane}");
        let scene = CollisionScene::new(
            crate::geometry::World::read(open("WOT_0922_COLLISION")).unwrap(),
            Some(crate::environment::Environment::read(open("WOT_0922_ENVIRONMENT")).unwrap()),
        );
        let gates = read().lane(2, lane).unwrap();
        let mut trial = Trial::new(&profile, scene.unwrap(), read(), lane);
        drive_lane(&mut trial, &gates, 400.);
    }
}

/// The synthetic graph with the capture circles of both teams.
fn based_graph() -> Graph {
    let mut asset = corpus()["graph"].clone();
    let lanes = Graph::read(asset.to_string().as_bytes()).unwrap();
    let gates = lanes.lane(2, "lane").unwrap();
    let place = |point: Vec3| json!([point.0[0] + 1., point.0[2] - 2.]);
    asset["objective_bases"] = json!([place(gates[gates.len() - 1]), place(gates[0])]);
    asset["routes"]["1"] = json!([{"id":"back","waypoints":gates.iter().rev()
        .map(|gate| json!([gate.0[0], gate.0[2], false])).collect::<Vec<_>>()}]);
    Graph::read(asset.to_string().as_bytes()).unwrap()
}

#[test]
fn a_crew_captures_an_undefended_base_and_returns_to_its_own_invaded_one() {
    let profile = profile();
    let gates = based_graph().lane(2, "lane").unwrap();
    let mut trial = Trial::new(&profile, flat_scene(&profile), based_graph(), "lane");
    let far = Vec3([-4000., 0., -4000.]);
    let mut position = gates[0];
    for _ in 0..2400 {
        position = trial.tick(far, false);
    }
    let [enemy, own] = based_graph().capture_stands().unwrap();
    assert!(distance(position, enemy) < 3., "{enemy:?} {position:?}");
    // The capture order needs the last gate before the base nearby.
    let mode = trial.crew.order().unwrap().mode.name();
    assert!(["base_capture", "route"].contains(&mode), "{mode}");
    trial.invades = true;
    trial.tick(far, false);
    for _ in 0..2600 {
        position = trial.tick(far, false);
        assert!(matches!(
            trial.crew.order().unwrap().mode.name(),
            "base_defense" | "base_capture" | "route"
        ));
    }
    assert_eq!(trial.crew.order().unwrap().mode.name(), "base_defense");
    assert!(distance(position, own) < 3., "{own:?} {position:?}");
    let stand = position;
    for _ in 0..40 {
        position = trial.tick(far, false);
    }
    assert!(distance(stand, position) < 0.1, "{stand:?} {position:?}");
}

#[test]
fn every_map_has_ground_to_stand_on_in_both_circles() {
    let mut maps = 0;
    for entry in std::fs::read_dir("../navgraphs").unwrap() {
        let path = entry.unwrap().path();
        if path.ends_with("manifest.json") {
            continue;
        }
        let graph = Graph::read(std::fs::File::open(&path).unwrap()).unwrap();
        let middles = graph.objectives().unwrap();
        for (stand, middle) in graph.capture_stands().unwrap().into_iter().zip(middles) {
            assert!(graph.supports(stand), "{path:?}");
            assert!(
                distance(stand, middle) < 8.,
                "{path:?} {stand:?} {middle:?}"
            );
        }
        maps += 1;
    }
    assert_eq!(maps, 41);
}
