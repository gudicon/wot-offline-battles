use serde_json::{Value, json};
use std::io::{BufRead, BufReader, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};
use wot_offline_server::{CLIENT_BUILD, environment::Environment, geometry::World, transport};

#[path = "support/box_target.rs"]
mod box_target;

struct Server {
    address: std::net::SocketAddr,
    stop: Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
}

impl Server {
    fn start_tank() -> Self {
        Self::start_tank_with(None)
    }

    fn start_tank_with(target: Option<Value>) -> Self {
        Self::start_tank_among(target, tagged_world(), None)
    }

    fn start_tank_among(target: Option<Value>, world: World, destructibles: Option<Value>) -> Self {
        let mut definition = wot_offline_server::tank::Definition::read(
            include_bytes!("fixtures/controlled-ms1-profile.json").as_slice(),
        )
        .unwrap();
        definition.map_identity.map = "06_ensk".into();
        for motion in [
            &mut definition.initial.construction.core_motion,
            &mut definition.initial.construction.motor_motion,
        ] {
            motion.center = [10., 0.65, 10.];
        }
        let physics = include_bytes!("fixtures/physics.json");
        let parameters = wot_offline_server::physics::Parameters::read(physics.as_slice());
        definition.compression = Some(parameters.unwrap().compression_law());
        let template = definition.build().unwrap();
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let address = listener.local_addr().unwrap();
        let stop = Arc::new(AtomicBool::new(false));
        let stopping = stop.clone();
        let mut room = wot_offline_server::room::Room::new(
            world,
            Some(environment("06_ensk")),
            None,
            None,
            None,
        )
        .unwrap();
        if let Some(value) = destructibles {
            let bytes = serde_json::to_vec(&value).unwrap();
            let objects = wot_offline_server::destructibles::Destructibles::read(bytes.as_slice());
            room = room.with_destructibles(objects.unwrap()).unwrap();
        }
        if target
            .as_ref()
            .is_some_and(|value| value["orders"]["lane"].is_string())
        {
            room = room.with_navigation(lane_graph()).unwrap();
        }
        let entry = |team, template, vehicle| wot_offline_server::battle::Entry {
            team,
            name: String::new(),
            template,
            vehicle,
            orders: None,
            skill: Default::default(),
            player: true,
        };
        let room = match target {
            None => room.with_vehicle(entry(1, template, None)).unwrap(),
            Some(mut value) => {
                // The synthetic plates ride on the controlled MS-1 machine.
                value["selection"] = serde_json::to_value(&definition.selection).unwrap();
                let turret = &definition.selection.turrets[0];
                value["armor"]["selection"] = json!({
                    "vehicle":definition.selection.vehicle,
                    "chassis":definition.selection.chassis,
                    "turret":turret.turret,"gun":turret.gun,
                    "engine":definition.selection.engine,
                    "fuel_tank":definition.selection.fuel_tank,
                    "radio":definition.selection.radio});
                let bytes = serde_json::to_vec(&value).unwrap();
                let source = wot_offline_server::target::Definition::read(bytes.as_slice());
                let source = source.unwrap();
                let orders = source.orders.clone();
                let target = source.build().unwrap();
                let body = definition.placed(target.pose()).unwrap().build().unwrap();
                room.with_vehicle(entry(1, template, Some(target.twin(1, 0))))
                    .unwrap()
                    .with_vehicle(wot_offline_server::battle::Entry {
                        orders,
                        player: false,
                        ..entry(2, body, Some(target))
                    })
                    .unwrap()
            }
        };
        let thread =
            thread::spawn(move || transport::serve_room(listener, room, stopping).unwrap());
        Self {
            address,
            stop,
            thread: Some(thread),
        }
    }
    fn start() -> Self {
        Self::start_with(None)
    }

    fn start_with(environment: Option<Environment>) -> Self {
        Self::start_assets(environment, None)
    }

    fn start_assets(
        environment: Option<Environment>,
        vehicles: Option<wot_offline_server::vehicle::Catalogue>,
    ) -> Self {
        Self::start_resources(environment, vehicles, None)
    }

    fn start_resources(
        environment: Option<Environment>,
        vehicles: Option<wot_offline_server::vehicle::Catalogue>,
        physics: Option<wot_offline_server::physics::Parameters>,
    ) -> Self {
        Self::start_full(environment, vehicles, physics, None)
    }

    fn start_full(
        environment: Option<Environment>,
        vehicles: Option<wot_offline_server::vehicle::Catalogue>,
        physics: Option<wot_offline_server::physics::Parameters>,
        geometry: Option<wot_offline_server::vehicle_geometry::GeometryCatalogue>,
    ) -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let address = listener.local_addr().unwrap();
        let stop = Arc::new(AtomicBool::new(false));
        let stopping = stop.clone();
        let world = tagged_world();
        let thread = thread::spawn(move || {
            transport::serve(
                listener,
                world,
                environment,
                vehicles,
                physics,
                geometry,
                stopping,
            )
            .unwrap()
        });
        Self {
            address,
            stop,
            thread: Some(thread),
        }
    }
}

/// The owner of the rounds of vehicle 2.
const CREW: u64 = (1 << 32) + 2;

/// The player's half of a description of both vehicles.
fn own_gun(gun: &Value) -> Value {
    let mut fit = gun.clone();
    let fields = fit.as_object_mut().unwrap();
    for field in [
        "type",
        "request_id",
        "generation",
        "gunnery",
        "crew_profile",
    ] {
        fields.remove(field);
    }
    json!({"type":"tank_gun","request_id":gun["request_id"],
        "generation":gun["generation"],"fit":fit})
}

/// The crew of vehicle 2 fights with the same gun, without the player's perks.
fn crew_gun(gun: &Value, request_id: u32) -> Value {
    let mut message = own_gun(gun);
    message["type"] = json!("crew_gun");
    message["request_id"] = json!(request_id);
    message["vehicle_ids"] = json!([2]);
    message["gunnery"] = gun["gunnery"].clone();
    if message["gunnery"].is_null() {
        // A parked vehicle never lays its gun.
        message["gunnery"] = json!({"turret_speed":4.,"gun_speed":2.,"yaw_limits":null,
            "minimum_pitch":[[0.,-0.4]],"maximum_pitch":[[0.,0.2]],"static_pitch":null,
            "dispersion_angle":0.002,"after_shot":1.5,"after_shot_in_burst":0.5,
            "turret_factor":0.05,"movement_factor":0.1,"rotation_factor":0.1,"aiming_time":1.});
    }
    message["profile"] = gun["crew_profile"].clone();
    for field in ["loader", "equipment"] {
        message["fit"].as_object_mut().unwrap().remove(field);
    }
    message
}

#[test]
fn tank_inputs_drive_rust_snapshots_and_fence_owner_generation_and_retries() {
    let server = Server::start_tank();
    let (mut host, welcome) = Client::connect(&server, "Driver");
    let (mut guest, _) = Client::connect(&server, "Spectator");
    assert!(
        welcome["capabilities"]
            .as_array()
            .unwrap()
            .contains(&json!("tank_control_v2"))
    );
    host.send(json!({"type":"take_tank","request_id":1}));
    let taken = host.until(|v| v["type"] == "reply" && v["request_id"] == 1);
    assert_eq!(taken["ok"], true);
    let generation = taken["generation"].as_u64().unwrap();
    guest.send(
        json!({"type":"tank_input","request_id":1,"generation":generation,
        "sequence":1,"signals":1,"engine_enabled":true}),
    );
    assert_eq!(
        guest.until(|v| v["type"] == "reply" && v["request_id"] == 1)["code"],
        "tank_not_owned"
    );
    host.send(
        json!({"type":"tank_input","request_id":2,"generation":generation,
        "sequence":1,"signals":0,"engine_enabled":true}),
    );
    let settled = host.until(|v| {
        v["type"] == "snapshot"
            && v["vehicle"]["input_sequence"] == 1
            && v["vehicle"]["physics_time_us"]
                .as_u64()
                .is_some_and(|t| t >= 1_000_000)
    });
    let position = settled["vehicle"]["center"][2].as_f64().unwrap();
    let definition = wot_offline_server::tank::Definition::read(
        include_bytes!("fixtures/controlled-ms1-profile.json").as_slice(),
    )
    .unwrap();
    let origin = wot_offline_server::model_origin::from_configured_modes(
        &definition.normal_mode,
        &definition.mode,
    )
    .unwrap();
    assert_eq!(settled["vehicle"]["model_origin_from_core"], json!(origin));
    let input = json!({"type":"tank_input","request_id":3,"generation":generation,
        "sequence":2,"signals":1,"engine_enabled":true});
    host.send(input.clone());
    let ack = host.until(|v| v["type"] == "reply" && v["request_id"] == 3);
    host.send(input);
    assert_eq!(
        host.until(|v| v["type"] == "reply" && v["request_id"] == 3),
        ack
    );
    let moved = host.until(|v| {
        v["type"] == "snapshot"
            && v["vehicle"]["input_sequence"] == 2
            && v["vehicle"]["center"][2]
                .as_f64()
                .is_some_and(|z| z > position + 0.1)
    });
    assert_eq!(moved["vehicle"]["owner_id"], welcome["player_id"]);
    host.send(
        json!({"type":"tank_input","request_id":4,"generation":generation,
        "sequence":1,"signals":2,"engine_enabled":true}),
    );
    assert_eq!(
        host.until(|v| v["type"] == "reply" && v["request_id"] == 4)["code"],
        "stale_tank_input"
    );
    host.send(json!({"type":"release_tank","request_id":5,"generation":generation}));
    guest.until(|v| v["type"] == "tank_removed" && v["generation"] == generation);
    host.until(|v| v["type"] == "reply" && v["request_id"] == 5);
    host.send(json!({"type":"take_tank","request_id":6}));
    let new = host.until(|v| v["type"] == "reply" && v["request_id"] == 6);
    assert!(new["generation"].as_u64().unwrap() > generation);
    host.send(
        json!({"type":"tank_input","request_id":7,"generation":generation,
        "sequence":3,"signals":1,"engine_enabled":true}),
    );
    assert_eq!(
        host.until(|v| v["type"] == "reply" && v["request_id"] == 7)["code"],
        "stale_tank_generation"
    );
    drop(host);
    guest.until(|v| v["type"] == "tank_removed" && v["generation"] == new["generation"]);
    guest.send(json!({"type":"take_tank","request_id":2}));
    assert_eq!(
        guest.until(|v| v["type"] == "reply" && v["request_id"] == 2)["ok"],
        true
    );
}

#[test]
fn native_gun_angle_stream_fences_owner_generation_and_reliable_retries() {
    let server = Server::start_tank();
    let (mut host, welcome) = Client::connect(&server, "Gunner");
    let (mut guest, _) = Client::connect(&server, "Spectator");
    assert!(
        welcome["capabilities"]
            .as_array()
            .unwrap()
            .contains(&json!("tank_aim_v2"))
    );
    host.send(json!({"type":"take_tank","request_id":1}));
    let generation = host.until(|v| v["type"] == "reply" && v["request_id"] == 1)["generation"]
        .as_u64()
        .unwrap();
    let aim = |request_id, generation, sequence, gun_angles: [f64; 2]| {
        json!({
        "type":"tank_aim","request_id":request_id,"generation":generation,
        "sequence":sequence,"gun_angles":gun_angles})
    };
    guest.send(aim(1, generation, 1, [0.2, -0.1]));
    assert_eq!(
        guest.until(|v| v["type"] == "reply" && v["request_id"] == 1)["code"],
        "tank_not_owned"
    );
    host.send(aim(2, generation, 1, [0.2, -0.1]));
    let ack = host.until(|v| v["type"] == "reply" && v["request_id"] == 2);
    assert_eq!(ack["ok"], true);
    host.send(aim(2, generation, 1, [0.2, -0.1]));
    assert_eq!(
        host.until(|v| v["type"] == "reply" && v["request_id"] == 2),
        ack
    );
    let accepted = host.until(|v| v["type"] == "snapshot" && v["vehicle"]["aim_sequence"] == 1);
    assert_eq!(accepted["vehicle"]["gun_angles"], json!([0.2, -0.1]));
    host.send(aim(3, generation, 1, [0.9, 0.9]));
    assert_eq!(
        host.until(|v| v["type"] == "reply" && v["request_id"] == 3)["code"],
        "stale_tank_aim"
    );
    host.send(aim(4, generation + 1, 2, [0., 0.]));
    assert_eq!(
        host.until(|v| v["type"] == "reply" && v["request_id"] == 4)["code"],
        "stale_tank_generation"
    );
    host.send(aim(5, generation, 2, [-0.4, 0.3]));
    let next = host.until(|v| v["type"] == "snapshot" && v["vehicle"]["aim_sequence"] == 2);
    assert_eq!(next["vehicle"]["gun_angles"], json!([-0.4, 0.3]));
    host.send(
        json!({"type":"tank_input","request_id":6,"generation":generation,
        "sequence":1,"signals":1,"engine_enabled":true}),
    );
    let moving = host.until(|v| v["type"] == "snapshot" && v["vehicle"]["input_sequence"] == 1);
    assert_eq!(moving["vehicle"]["aim_sequence"], 2);
    host.send(json!({"type":"release_tank","request_id":7,"generation":generation}));
    host.until(|v| v["type"] == "reply" && v["request_id"] == 7);
    host.send(json!({"type":"take_tank","request_id":8}));
    let fresh =
        host.until(|v| v["type"] == "tank_spawn" && v["vehicle"]["generation"] != generation);
    assert!(fresh["vehicle"]["gun_angles"].is_null());
    host.send(aim(9, generation, 3, [0., 0.]));
    assert_eq!(
        host.until(|v| v["type"] == "reply" && v["request_id"] == 9)["code"],
        "stale_tank_generation"
    );
}

/// A stalled connection hands over in one go what a player did meanwhile.
#[test]
fn a_late_batch_of_commands_is_carried_out_and_a_flood_is_refused() {
    let server = Server::start_tank();
    let (mut host, _) = Client::connect(&server, "Late");
    host.send(json!({"type":"take_tank","request_id":1}));
    let generation = host.until(|v| v["type"] == "reply")["generation"].clone();
    let mut batch = |ids: std::ops::Range<u64>| {
        for id in ids.clone() {
            host.send(
                json!({"type":"tank_aim","request_id":id,"generation":generation,
                "sequence":id,"gun_angles":[0.1, 0.]}),
            );
        }
        let mut replies = ids.map(|id| {
            host.until(|v| v["type"] == "reply" && v["request_id"] == id)["code"].clone()
        });
        replies.find(|code| !code.is_null())
    };
    assert_eq!(batch(2..180), None);
    assert_eq!(batch(180..560), Some(json!("rate_limit")));
}

#[test]
fn tank_round_admission_debits_once_and_rejects_refill_or_foreign_commands() {
    let server = Server::start_tank();
    let (mut host, welcome) = Client::connect(&server, "Gunner");
    let (mut guest, _) = Client::connect(&server, "Observer");
    assert!(
        welcome["capabilities"]
            .as_array()
            .unwrap()
            .contains(&json!("tank_gun_v19"))
    );
    host.send(json!({"type":"take_tank","request_id":1}));
    let generation = host.until(|v| v["type"] == "reply" && v["request_id"] == 1)["generation"]
        .as_u64()
        .unwrap();
    let shell = |id, ammunition| {
        json!({"id":id,"ammunition":ammunition,"speed":100.,
        "gravity":9.81,"max_distance":0.1,"impact":{"kind":"ARMOR_PIERCING",
        "caliber":37.,"damage":30.,"devices":20.,"piercing":[34.,27.]}})
    };
    let definition = json!({"shells":[shell(101,2),shell(102,3)],"selected":0,
        "clip_size":3,"reload_us":50000,"clip_reload_us":500000,"burst":{"count":1,"interval_us":0}});
    let selection =
        serde_json::from_slice::<Value>(include_bytes!("fixtures/controlled-ms1-profile.json"))
            .unwrap()["selection"]
            .clone();
    // Inside the tagged terrain: scatter must not leave its coverage.
    let trigger = json!({"origin":[1.,10.,1.],"direction":[0.,0.,1.],"dispersion_angle":0.02});
    let fire = |request_id, generation, selected, trigger: Value| {
        json!({
        "type":"tank_fire","request_id":request_id,"generation":generation,
        "selected":selected,"trigger":trigger})
    };
    host.send(fire(2, generation, 0, trigger.clone()));
    assert_eq!(
        host.until(|v| v["type"] == "reply" && v["request_id"] == 2)["code"],
        "gun_not_configured"
    );
    guest.send(
        json!({"type":"tank_gun","request_id":1,"generation":generation,"fit":{"selection":selection,"definition":definition}}),
    );
    assert_eq!(
        guest.until(|v| v["type"] == "reply" && v["request_id"] == 1)["code"],
        "tank_not_owned"
    );
    let configure = json!({"type":"tank_gun","request_id":3,"generation":generation,"fit":{"selection":selection,"definition":definition}});
    host.send(configure.clone());
    let configured = host.until(|v| v["type"] == "reply" && v["request_id"] == 3);
    assert_eq!(configured["ok"], true);
    assert_eq!(configured["gun_state"]["ammunition"], json!([2, 3]));
    assert_eq!(configured["gun_state"]["remaining_us"], 50000);
    host.send(configure);
    assert_eq!(
        host.until(|v| v["type"] == "reply" && v["request_id"] == 3),
        configured
    );
    host.send(
        json!({"type":"tank_gun","request_id":4,"generation":generation,"fit":{"selection":selection,"definition":definition}}),
    );
    assert_eq!(
        host.until(|v| v["type"] == "reply" && v["request_id"] == 4)["code"],
        "gun_already_configured"
    );
    host.until(|v| v["type"] == "snapshot" && v["vehicle"]["gun_state"]["remaining_us"] == 0);
    let mut invalid = trigger.clone();
    invalid["direction"] = json!([0., 0., 0.]);
    host.send(fire(5, generation, 0, invalid));
    assert_eq!(
        host.until(|v| v["type"] == "reply" && v["request_id"] == 5)["ok"],
        false
    );
    host.send(fire(6, generation, 1, trigger.clone()));
    assert_eq!(
        host.until(|v| v["type"] == "reply" && v["request_id"] == 6)["code"],
        "gun_shell_changed"
    );
    guest.send(fire(2, generation, 0, trigger.clone()));
    assert_eq!(
        guest.until(|v| v["type"] == "reply" && v["request_id"] == 2)["code"],
        "tank_not_owned"
    );
    host.send(fire(7, generation, 0, trigger.clone()));
    let admitted = host.until(|v| v["type"] == "reply" && v["request_id"] == 7);
    assert_eq!(admitted["ok"], true);
    assert_eq!(admitted["gun_state"]["ammunition"], json!([1, 3]));
    assert_eq!(admitted["gun_state"]["reload_us"], 500000);
    host.send(fire(7, generation, 0, trigger.clone()));
    assert_eq!(
        host.until(|v| v["type"] == "reply" && v["request_id"] == 7),
        admitted
    );
    let event = guest.until(|v| v["type"] == "projectile_launch");
    assert_eq!(event["shell_id"], 101);
    // Server-owned scatter keeps the selected speed inside the sent cone.
    let velocity: [f64; 3] =
        serde_json::from_value(event["projectile"]["velocity"].clone()).unwrap();
    let speed = velocity.iter().map(|v| v * v).sum::<f64>().sqrt();
    assert!((speed - 100.).abs() < 1e-9);
    assert!((velocity[2] / speed).acos() <= 0.02 + 1e-9);
    assert_eq!(event["projectile"]["round"]["shell_id"], 101);
    assert_eq!(event["projectile"]["round"]["generation"], generation);
    assert_eq!(event["projectile"]["id"], admitted["projectile_id"]);
    let terminal = guest.until(|v| v["type"] == "projectile_terminal");
    assert_eq!(terminal["terminal"]["id"], admitted["projectile_id"]);
    assert_eq!(terminal["terminal"]["outcome"], "expired");
    let state = host.until(|v| {
        v["type"] == "snapshot" && v["vehicle"]["gun_state"]["ammunition"] == json!([1, 3])
    });
    assert_eq!(state["vehicle"]["gun_state"]["clip"], 1);
    host.until(|v| v["type"] == "snapshot" && v["vehicle"]["gun_state"]["remaining_us"] == 0);
    let mut missing_terrain = trigger.clone();
    missing_terrain["origin"] = json!([250., 10., 25.]);
    host.send(fire(8, generation, 0, missing_terrain));
    let failed_flight = host.until(|v| v["type"] == "reply" && v["request_id"] == 8);
    assert_eq!(failed_flight["ok"], true);
    let failure = guest.until(|v| v["type"] == "projectile_terminal");
    assert_eq!(failure["terminal"]["id"], failed_flight["projectile_id"]);
    assert_eq!(failure["terminal"]["outcome"], "query_failed");
    assert_eq!(failure["terminal"]["round"]["shell_id"], 101);
    assert_eq!(failure["terminal"]["round"]["generation"], generation);
    let debited = host.until(|v| {
        v["type"] == "snapshot" && v["vehicle"]["gun_state"]["ammunition"] == json!([0, 3])
    });
    assert_eq!(debited["vehicle"]["gun_state"]["selected"], 1);
    guest.send(
        json!({"type":"tank_gun_setting","request_id":3,"generation":generation,
        "setting":{"kind":"reload_clip"}}),
    );
    assert_eq!(
        guest.until(|v| v["type"] == "reply" && v["request_id"] == 3)["code"],
        "tank_not_owned"
    );
    host.send(
        json!({"type":"tank_gun_setting","request_id":20,"generation":generation,
        "setting":{"kind":"next_shell","selected":0}}),
    );
    assert_eq!(
        host.until(|v| v["type"] == "reply" && v["request_id"] == 20)["code"],
        "gun_shell_empty"
    );
    host.until(|v| v["type"] == "snapshot" && v["vehicle"]["gun_state"]["remaining_us"] == 0);
    host.send(fire(21, generation, 1, trigger.clone()));
    host.until(|v| v["type"] == "reply" && v["request_id"] == 21);
    host.send(
        json!({"type":"tank_gun_setting","request_id":22,"generation":generation,
        "setting":{"kind":"reload_clip"}}),
    );
    let reloading = host.until(|v| v["type"] == "reply" && v["request_id"] == 22);
    assert_eq!(reloading["gun_state"]["clip"], 0);
    assert_eq!(reloading["gun_state"]["reload_us"], 50000);
    host.send(json!({"type":"release_tank","request_id":29,"generation":generation}));
    host.until(|v| v["type"] == "reply" && v["request_id"] == 29);
    host.send(json!({"type":"take_tank","request_id":30}));
    let fresh =
        host.until(|v| v["type"] == "tank_spawn" && v["vehicle"]["generation"] != generation);
    assert!(fresh["vehicle"]["gun_state"].is_null());
    host.send(fire(31, generation, 0, trigger));
    assert_eq!(
        host.until(|v| v["type"] == "reply" && v["request_id"] == 31)["code"],
        "stale_tank_generation"
    );
    host.send(
        json!({"type":"tank_input","request_id":32,"generation":fresh["vehicle"]["generation"],
        "sequence":1,"signals":1,"engine_enabled":true}),
    );
    assert_eq!(
        host.until(|v| v["type"] == "reply" && v["request_id"] == 32)["ok"],
        true
    );
}

#[test]
fn a_tank_is_taken_with_the_body_of_its_devices_or_not_at_all() {
    let server = Server::start_tank();
    let (mut host, _) = Client::connect(&server, "Fitter");
    let mut take = |id: u64, build: Value| {
        host.send(json!({"type":"take_tank","request_id":id,"build":build}));
        host.until(|v| v["type"] == "reply" && v["request_id"] == id)
    };
    let refused = take(1, json!({"mass_kg":-1.}));
    assert_eq!(refused["code"], "invalid_tank_build");
    let refused = take(2, json!({"mass_kg":5000.,"health":{"driverHealth":2.}}));
    assert_eq!(refused["code"], "invalid_tank_build");
    let taken = take(3, json!({"mass_kg":5059.,"health":{"leftTrackHealth":1.2}}));
    assert_eq!(taken["ok"], true);
    let again = take(4, json!({"mass_kg":5059.}));
    assert_eq!(again["code"], "tank_already_owned");
}

#[test]
fn one_trigger_of_a_burst_gun_launches_its_group_and_reloads_afterwards() {
    let server = Server::start_tank();
    let (mut host, _) = Client::connect(&server, "Gunner");
    host.send(json!({"type":"take_tank","request_id":1}));
    let spawn = host.until(|v| v["type"] == "tank_spawn");
    let generation = spawn["vehicle"]["generation"].clone();
    let shell = json!({"id":101,"ammunition":20,"speed":100.,"gravity":9.81,"max_distance":0.1,
        "impact":{"kind":"ARMOR_PIERCING","caliber":23.,"damage":20.,"devices":10.,"piercing":[30.,25.]}});
    host.send(
        json!({"type":"tank_gun","request_id":2,"generation":generation,
        "fit":{"selection":spawn["vehicle"]["selection"],
        "definition":{"shells":[shell],"selected":0,"clip_size":9,"reload_us":1,
            "clip_reload_us":300000,"burst":{"count":3,"interval_us":200000}}}}),
    );
    host.until(|v| v["type"] == "snapshot" && v["vehicle"]["gun_state"]["clip"] == 9);
    let ray = |x: f64| json!({"origin":[x,10.,1.],"direction":[0.,0.,1.],"dispersion_angle":0.});
    host.send(
        json!({"type":"tank_fire","request_id":3,"generation":generation,"selected":0,
        "trigger":ray(1.)}),
    );
    let first = host.until(|v| v["type"] == "projectile_launch");
    assert_eq!(first["burst_index"], 0);
    let reply = host.until(|v| v["type"] == "reply" && v["request_id"] == 3);
    assert_eq!(reply["gun_state"]["burst"], json!({"next":1,"count":3}));
    assert_eq!(reply["gun_state"]["remaining_us"], 0);
    host.send(
        json!({"type":"tank_fire","request_id":4,"generation":generation,"selected":0,
        "trigger":ray(1.)}),
    );
    let refused = host.until(|v| v["type"] == "reply" && v["request_id"] == 4);
    assert_eq!(refused["code"], "gun_burst_active");
    // The client's present ray moves with its tank and gun.
    host.send(
        json!({"type":"tank_aim","request_id":5,"generation":generation,"sequence":1,
        "gun_angles":[0.,0.],"trigger":ray(2.)}),
    );
    let mut time = first["time_us"].as_u64().unwrap();
    for index in 1..3 {
        let round = host.until(|v| v["type"] == "projectile_launch");
        assert_eq!(round["burst_index"], index);
        assert_eq!(round["burst_count"], 3);
        assert_eq!(round["projectile"]["request_id"], 3);
        assert_eq!(round["projectile"]["position"], json!([2., 10., 1.]));
        let now = round["time_us"].as_u64().unwrap();
        assert!(
            (166_000..=234_000).contains(&(now - time)),
            "{}",
            now - time
        );
        time = now;
    }
    let state = host.until(|v| v["type"] == "snapshot" && v["time_us"].as_u64().unwrap() >= time);
    let gun = &state["vehicle"]["gun_state"];
    assert_eq!(gun["ammunition"], json!([17]));
    assert_eq!(gun["clip"], 6);
    assert!(gun["burst"].is_null());
    assert!(gun["remaining_us"].as_u64().unwrap() > 200_000);
}

#[test]
fn siege_mode_is_switched_by_its_owner_and_seen_in_every_snapshot() {
    let server = Server::start_tank_with(Some(box_target::definition(16.)));
    let (mut host, _) = Client::connect(&server, "Driver");
    let (mut guest, _) = Client::connect(&server, "Spectator");
    host.send(json!({"type":"take_tank","request_id":1}));
    let spawn = host.until(|v| v["type"] == "tank_spawn");
    let generation = spawn["vehicle"]["generation"].clone();
    let shell = json!({"id":101,"ammunition":20,"speed":100.,"gravity":9.81,"max_distance":1.,
        "impact":{"kind":"ARMOR_PIERCING","caliber":23.,"damage":20.,"devices":10.,"piercing":[30.,25.]}});
    host.send(
        json!({"type":"tank_gun","request_id":2,"generation":generation,
        "fit":{"selection":spawn["vehicle"]["selection"],"yaw_limits":[-0.03,0.03],"spotting":{"view_range":300.,"camouflage":[0.2,0.3],"shot_factor":0.5},
        "siege":{"switch_on_us":300000,"switch_off_us":300000,"engine_damaged":2.,
            "speed":[0.1,0.1],"reload":0.9,"gun_pitch":[-0.35,0.],"lean":[0.,0.24]},
        "definition":{"shells":[shell],"selected":0,"clip_size":1,"reload_us":1000,
            "clip_reload_us":1,"burst":{"count":1,"interval_us":0}}}}),
    );
    assert_eq!(
        host.until(|v| v["type"] == "reply" && v["request_id"] == 2)["ok"],
        true
    );
    let request = |id: u32, enabled: bool| {
        json!({"type":"tank_siege","request_id":id,
        "generation":generation,"enabled":enabled})
    };
    guest.send(request(1, true));
    assert_eq!(
        guest.until(|v| v["type"] == "reply" && v["request_id"] == 1)["ok"],
        false
    );
    host.send(request(3, true));
    assert_eq!(
        host.until(|v| v["type"] == "reply" && v["request_id"] == 3)["ok"],
        true
    );
    host.send(request(4, false));
    assert_eq!(
        host.until(|v| v["type"] == "reply" && v["request_id"] == 4)["ok"],
        false
    );
    host.until(|v| v["type"] == "snapshot" && v["vehicle"]["siege"][0] == 1);
    host.until(|v| v["type"] == "snapshot" && v["vehicle"]["siege"] == json!([2, 0]));
    host.send(request(5, false));
    host.until(|v| v["type"] == "snapshot" && v["vehicle"]["siege"][0] == 3);
    host.until(|v| v["type"] == "snapshot" && v["vehicle"]["siege"] == json!([0, 0]));
}

#[test]
fn admitted_round_damages_the_target_and_a_new_generation_restores_it() {
    let mut target = box_target::definition(16.);
    target["pose"]["position"] = json!([30., 0., 50.]);
    let server = Server::start_tank_with(Some(target));
    let (mut host, welcome) = Client::connect(&server, "Gunner");
    assert!(
        welcome["capabilities"]
            .as_array()
            .unwrap()
            .contains(&json!("battle_roster_v1"))
    );
    host.send(json!({"type":"take_tank","request_id":1}));
    let spawn = host.until(|v| v["type"] == "tank_spawn");
    assert_eq!(spawn["vehicles"][1]["id"], 2);
    assert_eq!(spawn["vehicles"][1]["health"], 100);
    let generation = spawn["vehicle"]["generation"].clone();
    let selection = spawn["vehicle"]["selection"].clone();
    let shell = json!({"id":101,"ammunition":2,"speed":400.,"gravity":9.81,"max_distance":720.,
        "impact":{"kind":"ARMOR_PIERCING","caliber":37.,"damage":30.,"devices":20.,"piercing":[34.,27.]}});
    host.send(
        json!({"type":"tank_gun","request_id":2,"generation":generation,"fit":{"selection":selection,
            "spotting":{"view_range":300.,"camouflage":[0.2,0.3],"shot_factor":0.5},
        "definition":{"shells":[shell],"selected":0,"clip_size":1,"reload_us":1,"clip_reload_us":1,"burst":{"count":1,"interval_us":0}}}}),
    );
    let gun = json!({"generation":generation,"selection":selection,"definition":{"shells":[shell],
        "selected":0,"clip_size":1,"reload_us":1,"clip_reload_us":1,"burst":{"count":1,"interval_us":0}},
        "spotting":{"view_range":300.,"camouflage":[0.2,0.3],"shot_factor":0.5}});
    host.send(crew_gun(&gun, 20));
    host.until(|v| v["type"] == "snapshot" && v["battle"]["started"] == true);
    host.send(
        json!({"type":"tank_fire","request_id":23,"generation":generation,"selected":0,
        "trigger":{"origin":[30.,2.,20.],"direction":[0.,0.,1.],"dispersion_angle":0.}}),
    );
    let ended = host.until(|v| v["type"] == "projectile_terminal");
    let impact = &ended["terminal"]["impact"];
    assert_eq!(ended["terminal"]["outcome"], "vehicle");
    assert_eq!(impact["vehicle_id"], 2);
    assert_eq!(impact["verdict"], "pierced");
    // One roll within 25 percent of the mean, truncated like the adapter.
    let damage = impact["damage"].as_u64().unwrap();
    assert!((22..=37).contains(&damage), "{damage}");
    assert_eq!(impact["health"], 100 - damage);
    let snapshot = host
        .until(|v| v["type"] == "snapshot" && v["vehicles"][1]["revision"] == impact["revision"]);
    assert_eq!(snapshot["vehicles"][1]["health"], 100 - damage);
    // This box has no device behind its plate, so nothing is reported.
    assert_eq!(impact["critical"], json!([]));
    assert_eq!(snapshot["vehicles"][1]["critical"]["destroyed"], json!([]));
    assert_eq!(
        snapshot["vehicle"]["condition"]["critical"]["factors"]["reload"],
        1.
    );
    host.send(json!({"type":"release_tank","request_id":24,"generation":generation}));
    host.send(json!({"type":"take_tank","request_id":25}));
    let fresh = host.until(|v| v["type"] == "tank_spawn");
    assert_eq!(fresh["vehicles"][1]["health"], 100);
    assert!(fresh["battle"]["generation"].as_u64() > generation.as_u64());
}

#[test]
fn the_controlled_tank_pushes_the_target_and_a_new_generation_puts_it_back() {
    let mut target = box_target::definition(16.);
    target["pose"]["position"] = json!([10., 0., 15.]);
    let server = Server::start_tank_with(Some(target));
    let (mut host, _) = Client::connect(&server, "Driver");
    host.send(json!({"type":"take_tank","request_id":1}));
    let spawn = host.until(|v| v["type"] == "tank_spawn");
    let depth = |v: &Value| v["pose"]["position"][2].as_f64().unwrap();
    assert!((depth(&spawn["vehicles"][1]) - 15.).abs() < 1e-3);
    assert_eq!(spawn["vehicles"][1]["motion"]["status"], "active");
    let generation = spawn["vehicle"]["generation"].clone();
    host.send(
        json!({"type":"tank_input","request_id":2,"generation":generation,
        "sequence":1,"signals":1,"engine_enabled":true}),
    );
    let pushed = host.until(|v| v["type"] == "snapshot" && depth(&v["vehicles"][1]) > 15.5);
    let own = pushed["vehicle"]["center"][2].as_f64().unwrap();
    // Two chassis half-lengths apart, not inside or behind the target.
    assert!(own < depth(&pushed["vehicles"][1]) - 3., "{own}");
    assert_eq!(pushed["vehicles"][1]["health"], 100);
    host.send(json!({"type":"release_tank","request_id":3,"generation":generation}));
    host.send(json!({"type":"take_tank","request_id":4}));
    let fresh = host.until(|v| v["type"] == "tank_spawn");
    assert!((depth(&fresh["vehicles"][1]) - 15.).abs() < 1e-3);
}

#[test]
fn ramming_the_target_hurts_both_vehicles_once_for_one_contact() {
    // Thin plates let a short debug-build run-up do measurable damage.
    let mut target = box_target::definition(1.);
    target["pose"]["position"] = json!([10., 0., 17.]);
    let server = Server::start_tank_with(Some(target));
    let (mut host, _) = Client::connect(&server, "Rammer");
    host.send(json!({"type":"take_tank","request_id":1}));
    let spawn = host.until(|v| v["type"] == "tank_spawn");
    let generation = spawn["vehicle"]["generation"].clone();
    host.send(
        json!({"type":"tank_input","request_id":2,"generation":generation,
        "sequence":1,"signals":1,"engine_enabled":true}),
    );
    let event = host.until(|v| v["type"] == "vehicle_ram");
    assert_eq!(event["generation"], generation);
    let ram = &event["ram"];
    assert!(ram["closing_speed"].as_f64().unwrap() > 1.9);
    for (loss, id) in ram["vehicles"].as_array().unwrap().iter().zip([1, 2]) {
        assert_eq!(loss["vehicle_id"], id);
        assert_eq!(loss["armor"], 1.);
        let damage = loss["damage"].as_u64().unwrap();
        assert!(damage > 0);
        assert_eq!(loss["health"].as_u64().unwrap(), 100 - damage);
    }
    // Pushing on is the same contact: nobody loses health again.
    let tick = event["server_tick"].as_u64().unwrap() + 30;
    let later = host.until(|v| {
        assert_ne!(v["type"], "vehicle_ram");
        v["type"] == "snapshot" && v["server_tick"].as_u64().unwrap() >= tick
    });
    assert_eq!(later["vehicles"][1]["health"], ram["vehicles"][1]["health"]);
    assert_eq!(
        later["vehicle"]["condition"]["health"],
        ram["vehicles"][0]["health"]
    );
}

#[test]
fn a_crushed_fence_is_told_once_and_stands_again_next_generation() {
    let identity = json!({"client_build":CLIENT_BUILD,"map":"06_ensk"});
    // The machine starts at z=10; its front edge is 1.9 m ahead.
    let fence = json!({"kind":"fragile","chunk_id":7,"item_index":3,"material_kind":null,
        "health":1,"mass_correction":0.,"position":[10.,0.,14.],"instances":[12],
        "boxes":[{"center":[10.,0.,14.],"half_axes":[[5.,0.,0.],[0.,2.,0.],[0.,0.,0.05]]}]});
    let asset = json!({"format":"wot-destructibles-v2","map_identity":identity,
        "items":[fence],"trees":[],"unit_vehicle_mass_kg":35000.,
        "shell_through_health":19,"shell_piercing_loss":25.});
    let world = face_world([5., -2., 14., 15., -2., 14., 10., 4., 14.], 0x4780);
    let server = Server::start_tank_among(None, world, Some(asset));
    let (mut host, welcome) = Client::connect(&server, "Driver");
    let capabilities = welcome["capabilities"].as_array().unwrap();
    assert!(capabilities.contains(&json!("destructibles_v1")));
    for round in 0..2 {
        host.send(json!({"type":"take_tank","request_id":3 * round + 1}));
        let spawn = host.until(|v| v["type"] == "tank_spawn");
        let generation = spawn["vehicle"]["generation"].clone();
        host.send(
            json!({"type":"tank_input","request_id":3 * round + 2,"generation":generation,
            "sequence":1,"signals":1,"engine_enabled":true}),
        );
        let event = host.until(|v| v["type"] == "destructibles_broken");
        assert_eq!(event["generation"], generation);
        let items = event["items"].as_array().unwrap();
        assert_eq!(items.len(), 1);
        assert_eq!(items[0]["kind"], "fragile");
        assert_eq!(
            (&items[0]["chunk_id"], &items[0]["item_index"]),
            (&json!(7), &json!(3))
        );
        assert_eq!(items[0]["shot"], false);
        host.send(json!({"type":"release_tank","request_id":3 * round + 3,
            "generation":generation}));
        host.until(|v| v["type"] == "tank_removed");
    }
}

#[test]
fn a_target_crew_patrols_and_destroys_the_controlled_tank_with_its_own_gun() {
    let mut target = box_target::definition(16.);
    target["pose"]["position"] = json!([10., 0., 30.]);
    target["pose"]["yaw"] = json!(3.0);
    target["orders"] = json!({"route":[[10.,40.],[10.,30.]],"halt_seconds":1.});
    let server = Server::start_tank_with(Some(target));
    let (mut host, _) = Client::connect(&server, "Victim");
    host.send(json!({"type":"take_tank","request_id":1}));
    let spawn = host.until(|v| v["type"] == "tank_spawn");
    assert_eq!(spawn["vehicle"]["condition"]["health"], 100);
    assert_eq!(spawn["vehicle"]["condition"]["id"], 1);
    let generation = spawn["vehicle"]["generation"].clone();
    let shell = json!({"id":101,"ammunition":60,"speed":400.,"gravity":9.81,"max_distance":720.,
        "impact":{"kind":"ARMOR_PIERCING","caliber":37.,"damage":40.,"devices":20.,"piercing":[60.,60.]}});
    let mut gun = json!({"type":"tank_gun","request_id":2,"generation":generation,
        "selection":spawn["vehicle"]["selection"],
        "definition":{"shells":[shell],"selected":0,"clip_size":4,"reload_us":50000,
            "clip_reload_us":1,"burst":{"count":2,"interval_us":100000}}});
    host.send(own_gun(&gun));
    let refused = host.until(|v| v["type"] == "reply" && v["request_id"] == 2);
    assert_eq!(refused["code"], "vehicle_spotting_required");
    gun["request_id"] = json!(3);
    gun["spotting"] = json!({"view_range":300.,"camouflage":[0.2,0.3],"shot_factor":0.5});
    host.send(own_gun(&gun));
    let armed = host.until(|v| v["type"] == "reply" && v["request_id"] == 3);
    assert_eq!(armed["ok"], true);
    // The battle waits for the crew's gun.
    let hidden = host.until(|v| v["type"] == "snapshot");
    assert_eq!(hidden["vehicles"][1]["spotted"], false);
    assert_eq!(hidden["battle"]["started"], false);
    gun["gunnery"] = json!({"turret_speed":4.,"gun_speed":2.,"yaw_limits":null,
        "minimum_pitch":[[0.,-0.4],[6.2831855,-0.4]],"maximum_pitch":[[0.,0.2],[6.2831855,0.2]],
        "static_pitch":null,"dispersion_angle":0.002,"after_shot":1.5,"after_shot_in_burst":0.5,"turret_factor":0.05,
        "movement_factor":0.1,"rotation_factor":0.1,"aiming_time":1.});
    host.send(crew_gun(&gun, 4));
    let launch = host.until(|v| v["type"] == "projectile_launch");
    assert_eq!(launch["projectile"]["owner_id"], CREW);
    assert_eq!(launch["shell_id"], 101);
    assert_eq!(launch["burst_index"], 0);
    let second = host.until(|v| v["type"] == "projectile_launch");
    assert_eq!(second["burst_index"], 1);
    assert_eq!(
        second["projectile"]["request_id"],
        launch["projectile"]["request_id"]
    );
    // Both crews look with the same eyes.
    host.until(|v| v["type"] == "snapshot" && v["vehicles"][1]["spotted"] == true);
    let mut health = 100;
    while health > 0 {
        let ended = host.until(|v| v["type"] == "projectile_terminal");
        assert_eq!(ended["terminal"]["owner_id"], CREW);
        let impact = &ended["terminal"]["impact"];
        if impact.is_object() {
            assert_eq!(impact["vehicle_id"], 1);
            assert!(impact["health"].as_u64().unwrap() <= health);
            health = impact["health"].as_u64().unwrap();
        }
    }
    let dead = host.until(|v| v["type"] == "snapshot" && v["vehicle"]["condition"]["health"] == 0);
    // The crew drove toward its first waypoint and never harmed itself.
    assert_eq!(dead["vehicles"][1]["health"], 100);
    assert_ne!(
        dead["vehicles"][1]["pose"]["yaw"],
        spawn["vehicles"][1]["pose"]["yaw"]
    );
    host.send(
        json!({"type":"tank_input","request_id":5,"generation":generation,
        "sequence":1,"signals":1,"engine_enabled":true}),
    );
    let refused = host.until(|v| v["type"] == "reply" && v["request_id"] == 5);
    assert_eq!(refused["code"], "tank_destroyed");
    host.send(json!({"type":"release_tank","request_id":6,"generation":generation}));
    host.send(json!({"type":"take_tank","request_id":7}));
    let fresh = host.until(|v| v["type"] == "tank_spawn");
    assert_eq!(fresh["vehicle"]["condition"]["health"], 100);
}

/// The synthetic graph of the tactics corpus under this server's map name.
fn lane_graph() -> wot_offline_server::navigation::Graph {
    let corpus: Value =
        serde_json::from_str(include_str!("fixtures/tactics-reference.json")).unwrap();
    let mut graph = corpus["graph"].clone();
    graph["map"] = json!("06_ensk");
    wot_offline_server::navigation::Graph::read(graph.to_string().as_bytes()).unwrap()
}

#[test]
fn a_target_crew_with_a_lane_needs_its_traits_and_then_drives_that_lane() {
    let mut target = box_target::definition(16.);
    target["pose"]["position"] = json!([52., 0., 68.]);
    target["pose"]["yaw"] = json!(3.);
    target["orders"] = json!({"team":2,"lane":"lane"});
    let server = Server::start_tank_with(Some(target));
    let (mut host, _) = Client::connect(&server, "Watcher");
    host.send(json!({"type":"take_tank","request_id":1}));
    let spawn = host.until(|v| v["type"] == "tank_spawn");
    let shell = json!({"id":101,"ammunition":60,"speed":400.,"gravity":9.81,"max_distance":720.,
        "impact":{"kind":"ARMOR_PIERCING","caliber":37.,"damage":1.,"devices":20.,"piercing":[60.,60.]}});
    let mut gun = json!({"type":"tank_gun","request_id":2,
        "generation":spawn["vehicle"]["generation"],"selection":spawn["vehicle"]["selection"],
        "spotting":{"view_range":60.,"camouflage":[0.2,0.3],"shot_factor":0.5},
        "gunnery":{"turret_speed":4.,"gun_speed":2.,"yaw_limits":null,
            "minimum_pitch":[[0.,-0.4],[6.2831855,-0.4]],"maximum_pitch":[[0.,0.2],[6.2831855,0.2]],
            "static_pitch":null,"dispersion_angle":0.002,"after_shot":1.5,"after_shot_in_burst":0.5,"turret_factor":0.05,
            "movement_factor":0.1,"rotation_factor":0.1,"aiming_time":1.},
        "definition":{"shells":[shell],"selected":0,"clip_size":4,"reload_us":50000,
            "clip_reload_us":1,"burst":{"count":2,"interval_us":100000}}});
    host.send(crew_gun(&gun, 2));
    let refused = host.until(|v| v["type"] == "reply" && v["request_id"] == 2);
    assert_eq!(refused["code"], "target_profile_required");
    gun["crew_profile"] = json!({"class_tag":"lightTank","dominant_role":"scout",
        "roles":{"scout":0.96,"flanker":0.56},"desired_range":175.,"fire_range":320.,
        "armor":16.});
    host.send(crew_gun(&gun, 3));
    gun["request_id"] = json!(4);
    host.send(own_gun(&gun));
    let reply = host.until(|v| v["type"] == "reply" && v["request_id"] == 3);
    assert_eq!(reply["ok"], true, "{reply}");
    // The first gate lies ahead of the crew, across the synthetic map.
    let place =
        |v: &Value| [0, 2].map(|axis| v["vehicles"][1]["pose"]["position"][axis].as_f64().unwrap());
    let [x, z] = place(&host.until(|v| {
        v["type"] == "snapshot" && {
            let [x, z] = place(v);
            (x - 52.).hypot(z - 68.) > 1.5
        }
    }));
    assert!((x - 60.).hypot(z - 20.) < 48., "{x} {z}");
}

#[test]
fn loader_perks_ready_a_changed_shell_and_hurry_a_dying_tank() {
    let mut target = box_target::definition(16.);
    target["pose"]["position"] = json!([10., 0., 30.]);
    target["pose"]["yaw"] = json!(3.0);
    target["orders"] = json!({"route":[[10.,40.],[10.,30.]],"halt_seconds":1.});
    target["armor"]["internals"]["crew"] = json!([{"name":"loader1Health","roles":["loader"]}]);
    let server = Server::start_tank_with(Some(target));
    let (mut host, _) = Client::connect(&server, "Loader");
    host.send(json!({"type":"take_tank","request_id":1}));
    let spawn = host.until(|v| v["type"] == "tank_spawn");
    let generation = spawn["vehicle"]["generation"].clone();
    let shell = |id: u32| {
        json!({"id":id,"ammunition":60,"speed":400.,"gravity":9.81,"max_distance":720.,
        "impact":{"kind":"ARMOR_PIERCING","caliber":37.,"damage":10.,"devices":1.,"piercing":[60.,60.]}})
    };
    let mut gun = json!({"type":"tank_gun","request_id":2,"generation":generation,
        "selection":spawn["vehicle"]["selection"],
        "spotting":{"view_range":300.,"camouflage":[0.2,0.3],"shot_factor":0.5},
        "gunnery":{"turret_speed":4.,"gun_speed":2.,"yaw_limits":null,
            "minimum_pitch":[[0.,-0.4],[6.2831855,-0.4]],"maximum_pitch":[[0.,0.2],[6.2831855,0.2]],
            "static_pitch":null,"dispersion_angle":0.002,"after_shot":1.5,"after_shot_in_burst":0.5,"turret_factor":0.05,
            "movement_factor":0.1,"rotation_factor":0.1,"aiming_time":1.},
        "loader":{"intuition":{"carriers":["loader1Health"],"chance":1.5},
            "desperado":{"carriers":["loader1Health"],"health_share":0.95,"reload_factor":0.5}},
        "definition":{"shells":[shell(101),shell(102)],"selected":0,"clip_size":1,
            "reload_us":60_000_000,"clip_reload_us":1,"burst":{"count":1,"interval_us":0}}});
    host.send(own_gun(&gun));
    let refused = host.until(|v| v["type"] == "reply" && v["request_id"] == 2);
    assert_eq!(refused["code"], "invalid_loader_perks");
    gun["request_id"] = json!(3);
    gun["loader"]["intuition"]["chance"] = json!(1.);
    host.send(own_gun(&gun));
    let configured = host.until(|v| v["type"] == "reply" && v["request_id"] == 3);
    assert_eq!(configured["gun_state"]["reload_us"], 60_000_000);
    gun["definition"]["reload_us"] = json!(50000);
    host.send(crew_gun(&gun, 30));
    host.until(|v| v["type"] == "snapshot" && v["battle"]["started"] == true);
    let change = |request: u32, kind: &str, selected: u32| {
        json!({"type":"tank_gun_setting","request_id":request,"generation":generation,
            "setting":{"kind":kind,"selected":selected}})
    };
    host.send(change(44, "next_shell", 1));
    let queued = host.until(|v| v["type"] == "reply" && v["request_id"] == 44);
    assert_eq!(queued["intuition"], false);
    host.send(change(45, "current_shell", 1));
    let ready = host.until(|v| v["type"] == "reply" && v["request_id"] == 45);
    assert_eq!(ready["intuition"], true);
    assert_eq!(ready["gun_state"]["clip"], 1);
    assert_eq!(ready["gun_state"]["remaining_us"], 0);
    host.send(
        json!({"type":"tank_fire","request_id":46,"generation":generation,"selected":1,
        "trigger":{"origin":[60.,2.,60.],"direction":[1.,0.,0.],"dispersion_angle":0.}}),
    );
    host.until(|v| v["type"] == "reply" && v["request_id"] == 46 && v["ok"] == true);
    // The crew keeps its own short reload; its hits wake the desperate loader.
    let hurried = host
        .until(|v| v["type"] == "snapshot" && v["vehicle"]["gun_state"]["reload_us"] == 30_000_000);
    let (own, gun) = (
        &hurried["vehicle"]["condition"],
        &hurried["vehicle"]["gun_state"],
    );
    assert!(own["health"].as_f64().unwrap() < 0.95 * own["max_health"].as_f64().unwrap());
    assert_eq!(gun["clip"], 0);
    assert!(gun["remaining_us"].as_u64().unwrap() < 30_000_000);
}

#[test]
fn a_settled_stereoscope_of_the_controlled_tank_reveals_the_target() {
    let mut target = box_target::definition(16.);
    target["pose"]["position"] = json!([52., 0., 68.]);
    let server = Server::start_tank_with(Some(target));
    let (mut host, _) = Client::connect(&server, "Lookout");
    host.send(json!({"type":"take_tank","request_id":1}));
    let spawn = host.until(|v| v["type"] == "tank_spawn");
    assert_eq!(spawn["vehicle"]["sight"], Value::Null);
    let shell = json!({"id":101,"ammunition":60,"speed":400.,"gravity":9.81,"max_distance":720.,
        "impact":{"kind":"ARMOR_PIERCING","caliber":37.,"damage":1.,"devices":20.,"piercing":[60.,60.]}});
    let mut gun = json!({"type":"tank_gun","request_id":2,
        "generation":spawn["vehicle"]["generation"],"selection":spawn["vehicle"]["selection"],
        "spotting":{"view_range":60.,"camouflage":[0.,0.],"shot_factor":1.5,
            "stereoscope":{"value":200.,"delay_seconds":1.}},
        "definition":{"shells":[shell],"selected":0,"clip_size":1,"reload_us":50000,
            "clip_reload_us":1,"burst":{"count":1,"interval_us":0}}});
    host.send(own_gun(&gun));
    let refused = host.until(|v| v["type"] == "reply" && v["request_id"] == 2);
    assert_eq!(refused["code"], "invalid_vehicle_spotting");
    gun["request_id"] = json!(3);
    gun["spotting"]["shot_factor"] = json!(0.5);
    gun["mobility"] = json!({"resistance":0.}); // Refused before anything is mounted.
    host.send(own_gun(&gun));
    let refused = host.until(|v| v["type"] == "reply" && v["request_id"] == 3);
    assert_eq!(refused["code"], "invalid_mobility");
    gun["repair"] = json!({"device":1.25,"skill":{"driverHealth":0.2}});
    gun["request_id"] = json!(4);
    gun["level_increase"] = json!(-1.);
    gun["mobility"] = json!({"resistance":0.95,
        "turning":{"carriers":["driverHealth"],"factor":1.05}});
    host.send(own_gun(&gun));
    let refused = host.until(|v| v["type"] == "reply" && v["request_id"] == 4);
    assert_eq!(refused["code"], "invalid_level_increase");
    gun["request_id"] = json!(5);
    gun["level_increase"] = json!(15.);
    gun["stun_resistance"] = json!([1.5, 0.]);
    host.send(own_gun(&gun));
    let refused = host.until(|v| v["type"] == "reply" && v["request_id"] == 5);
    assert_eq!(refused["code"], "invalid_stun_resistance");
    gun["request_id"] = json!(6);
    gun["stun_resistance"] = json!([0.1, 0.]);
    host.send(own_gun(&gun));
    let reply = host.until(|v| v["type"] == "reply" && v["request_id"] == 6);
    assert_eq!(reply["ok"], true, "{reply}");
    host.send(crew_gun(&gun, 7));
    let before = host.until(|v| v["type"] == "snapshot" && !v["vehicle"]["sight"].is_null());
    assert_eq!(
        before["vehicle"]["sight"],
        json!({"view_range":60.,"stereoscope":false,"net":null})
    );
    assert_eq!(before["vehicles"][1]["spotted"], false);
    let after = host.until(|v| v["type"] == "snapshot" && v["vehicles"][1]["spotted"] == true);
    assert_eq!(
        after["vehicle"]["sight"],
        json!({"view_range":200.,"stereoscope":true,"net":null})
    );
}

#[test]
fn a_consumable_of_the_controlled_tank_returns_its_wounded_driver() {
    let mut target = box_target::definition(16.);
    target["pose"]["position"] = json!([10., 0., 30.]);
    target["pose"]["yaw"] = json!(3.0);
    target["orders"] = json!({"route":[[10.,40.],[10.,30.]],"halt_seconds":1.});
    let (low, high) = ([-1., 0.2, -1.95], [1., 1.8, 1.95]);
    let corner = |i: usize| -> [f64; 3] {
        std::array::from_fn(|axis| if (i >> axis) & 1 == 1 { high } else { low }[axis])
    };
    target["armor"]["internals"]["zones"] = json!([{"extra":"driverHealth","component":"hull",
        "chances":[1.,1.],"pieces":[{"vertices":(0..8).map(corner).collect::<Vec<_>>(),
        "triangles":[[0,2,3],[0,3,1],[4,5,7],[4,7,6],[0,1,5],[0,5,4],
            [2,6,7],[2,7,3],[0,4,6],[0,6,2],[1,3,7],[1,7,5]],"orientations":vec![1; 12]}]}]);
    let server = Server::start_tank_with(Some(target));
    let (mut host, _) = Client::connect(&server, "Patient");
    host.send(json!({"type":"take_tank","request_id":1}));
    let spawn = host.until(|v| v["type"] == "tank_spawn");
    assert_eq!(spawn["vehicle"]["condition"]["equipment"], json!([]));
    let generation = spawn["vehicle"]["generation"].clone();
    let shell = json!({"id":101,"ammunition":60,"speed":400.,"gravity":9.81,"max_distance":720.,
        "impact":{"kind":"ARMOR_PIERCING","caliber":37.,"damage":1.,"devices":20.,"piercing":[60.,60.]}});
    let kit = json!({"id":7,"kind":"medkit","uses":1,"cooldown_us":90_000_000,"automatic":false,
        "whole":false,"bonus":0.,"fire_chance":1.,"power":1.,"engine_wear":0.});
    let mut gun = json!({"type":"tank_gun","request_id":2,"generation":generation,
        "selection":spawn["vehicle"]["selection"],"equipment":[kit,kit],
        "spotting":{"view_range":300.,"camouflage":[0.2,0.3],"shot_factor":0.5},
        "gunnery":{"turret_speed":4.,"gun_speed":2.,"yaw_limits":null,
            "minimum_pitch":[[0.,-0.4],[6.2831855,-0.4]],"maximum_pitch":[[0.,0.2],[6.2831855,0.2]],
            "static_pitch":null,"dispersion_angle":0.002,"after_shot":1.5,"after_shot_in_burst":0.5,"turret_factor":0.05,
            "movement_factor":0.1,"rotation_factor":0.1,"aiming_time":1.},
        "definition":{"shells":[shell],"selected":0,"clip_size":4,"reload_us":50000,
            "clip_reload_us":1,"burst":{"count":2,"interval_us":100000}}});
    host.send(own_gun(&gun));
    let refused = host.until(|v| v["type"] == "reply" && v["request_id"] == 2);
    assert_eq!(refused["code"], "invalid_equipment");
    gun["request_id"] = json!(3);
    gun["equipment"] = json!([kit]);
    host.send(own_gun(&gun));
    host.send(crew_gun(&gun, 30));
    let ready = json!([{"id":7,"uses":1,"cooldown_us":0,"active":false}]);
    host.until(|v| v["type"] == "snapshot" && v["vehicle"]["condition"]["equipment"] == ready);
    let aid = |request: u32, generation: &Value, id: u32| {
        json!({"type":"tank_equipment","request_id":request,"generation":generation,"id":id,
            "selected":"driverHealth"})
    };
    let (mut other, _) = Client::connect(&server, "Stranger");
    other.send(aid(1, &generation, 7));
    let refused = other.until(|v| v["type"] == "reply" && v["request_id"] == 1);
    assert_eq!(refused["code"], "tank_not_owned");
    for (request, generation, id, code) in [
        (44, json!(99), 7, "stale_tank_generation"),
        (45, generation.clone(), 8, "equipment_not_mounted"),
    ] {
        host.send(aid(request, &generation, id));
        let refused = host.until(|v| v["type"] == "reply" && v["request_id"] == request);
        assert_eq!(refused["code"], code);
    }
    host.until(|v| {
        v["type"] == "snapshot"
            && v["vehicle"]["condition"]["critical"]["crew_out"] == json!(["driverHealth"])
    });
    host.send(aid(46, &generation, 7));
    let treated = host.until(|v| v["type"] == "vehicle_critical");
    assert_eq!(treated["aftermath"]["vehicle_id"], 1);
    assert_eq!(treated["aftermath"]["cause"], "equipment");
    assert_eq!(
        treated["aftermath"]["critical"],
        json!([{"kind":"crew","name":"driverHealth","out":false}])
    );
    let reply = host.until(|v| v["type"] == "reply" && v["request_id"] == 46);
    assert_eq!(reply["ok"], true);
    let spent = host.until(|v| {
        v["type"] == "snapshot" && v["vehicle"]["condition"]["equipment"][0]["uses"] == 0
    });
    let left = &spent["vehicle"]["condition"]["equipment"][0]["cooldown_us"];
    assert!(left.as_u64().unwrap() > 80_000_000);
}

fn tagged_world() -> World {
    face_world([-5., -5., 5., 5., -5., 5., 0., 5., 5.], 3)
}

fn face_world(face: [f32; 9], flags: u32) -> World {
    let mut bytes = b"WOTCOLL4".to_vec();
    bytes.extend_from_slice(&1u64.to_le_bytes());
    let identity =
        serde_json::to_vec(&json!({"client_build":CLIENT_BUILD,"map":"06_ensk"})).unwrap();
    bytes.extend_from_slice(&(identity.len() as u32).to_le_bytes());
    bytes.extend_from_slice(&identity);
    for value in face {
        bytes.extend_from_slice(&value.to_le_bytes());
    }
    bytes.extend_from_slice(&12u32.to_le_bytes());
    bytes.extend_from_slice(&flags.to_le_bytes());
    World::read(bytes.as_slice()).unwrap()
}

fn environment(map: &str) -> Environment {
    let asset = json!({"format":"wot-environment-prototype-v1","identity":{"client_build":CLIENT_BUILD,"map":map},
        "chunk_size":100,"bounds":[0,1,0,0],"chunks":[
            {"coordinate":[0,0],"width":7,"height":7,"heights_mm":vec![-1000;49],"holes":null},
            {"coordinate":[1,0],"width":7,"height":7,"heights_mm":vec![-1000;49],"holes":{"width":8,"height":8,"bytes":vec![0,0,16,0,0,0,0,0]}}
        ],"water_cells":[{"record_id":0,"cell_id":0,"position":[0,2,0],"orientation":0,"bounds":[[0,0,0],[200,0.1,100]]}]});
    Environment::read(serde_json::to_vec(&asset).unwrap().as_slice()).unwrap()
}

impl Drop for Server {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Release);
        self.thread.take().unwrap().join().unwrap();
    }
}

struct Client(BufReader<TcpStream>);

impl Client {
    fn connect(server: &Server, name: &str) -> (Self, Value) {
        let socket = TcpStream::connect(server.address).unwrap();
        socket
            .set_read_timeout(Some(Duration::from_secs(3)))
            .unwrap();
        socket
            .set_write_timeout(Some(Duration::from_secs(3)))
            .unwrap();
        let mut client = Self(BufReader::new(socket));
        client.send(json!({"type":"hello","protocol":6,"client_build":CLIENT_BUILD,"name":name}));
        let welcome = client.until(|v| v["type"] == "welcome");
        (client, welcome)
    }

    fn send(&mut self, message: Value) {
        let mut bytes = serde_json::to_vec(&message).unwrap();
        bytes.push(b'\n');
        self.0.get_mut().write_all(&bytes).unwrap();
    }

    fn until(&mut self, predicate: impl Fn(&Value) -> bool) -> Value {
        let deadline = Instant::now() + Duration::from_secs(3);
        loop {
            assert!(
                Instant::now() < deadline,
                "timed out waiting for server transition"
            );
            let mut line = String::new();
            assert!(
                self.0.read_line(&mut line).unwrap() > 0,
                "connection closed before acknowledgement"
            );
            let message: Value = serde_json::from_str(&line).unwrap();
            if predicate(&message) {
                return message;
            }
        }
    }
}

#[test]
fn two_clients_share_room_projectile_terminal_and_host_handoff() {
    let server = Server::start();
    let (mut host, host_welcome) = Client::connect(&server, "Host");
    let (mut guest, guest_welcome) = Client::connect(&server, "Guest");
    assert_eq!(host_welcome["simulation"], "rust");
    assert_eq!(host_welcome["gameplay_ready"], false);
    let lobby = host.until(|v| v["type"] == "lobby" && v["players"].as_array().unwrap().len() == 2);
    assert_eq!(lobby["host_player_id"], host_welcome["player_id"]);
    assert_eq!(lobby["players"][0]["team"], 1);
    assert_eq!(lobby["players"][1]["team"], 2);

    host.send(json!({"type":"raycast","request_id":1,"start":[0,0,0],"end":[0,0,10]}));
    let ray = host.until(|v| v["type"] == "reply" && v["request_id"] == 1);
    assert_eq!(ray["hit"]["instance_id"], 12);
    assert_eq!(ray["hit"]["fraction"], 0.5);

    let launch = json!({"type":"launch_query","request_id":2,"position":[0,0,0],"velocity":[0,0,10],"acceleration":[0,0,0],"lifetime_us":1_000_000});
    host.send(launch.clone());
    let admitted = host.until(|v| v["type"] == "reply" && v["request_id"] == 2);
    // A retry must acknowledge the same projectile, rather than fire a second one.
    host.send(launch);
    assert_eq!(
        host.until(|v| v["type"] == "reply" && v["request_id"] == 2),
        admitted
    );
    let guest_launch = guest.until(|v| v["type"] == "projectile_launch");
    assert_eq!(guest_launch["projectile"]["id"], admitted["projectile_id"]);

    // Accepted flight survives disconnection. The guest receives its terminal result.
    host.send(json!({"type":"leave","request_id":3}));
    assert_eq!(
        host.until(|v| v["type"] == "reply" && v["request_id"] == 3)["ok"],
        true
    );
    let lobby =
        guest.until(|v| v["type"] == "lobby" && v["players"].as_array().unwrap().len() == 1);
    assert_eq!(lobby["host_player_id"], guest_welcome["player_id"]);
    let terminal = guest.until(|v| v["type"] == "projectile_terminal");
    assert_eq!(terminal["terminal"]["id"], admitted["projectile_id"]);
    assert_eq!(terminal["terminal"]["outcome"], "hit");
    assert_eq!(terminal["terminal"]["hit"]["instance_id"], 12);
    let age = terminal["terminal"]["age_us"].as_f64().unwrap();
    assert!((age - 500_000.0).abs() < 1e-6);
}

#[test]
fn bad_peer_and_old_protocol_do_not_break_a_healthy_room() {
    let server = Server::start();
    let (mut healthy, _) = Client::connect(&server, "Healthy");
    let mut old = Client(BufReader::new(TcpStream::connect(server.address).unwrap()));
    old.0
        .get_mut()
        .set_read_timeout(Some(Duration::from_secs(3)))
        .unwrap();
    old.send(json!({"type":"hello","protocol":5,"client_build":CLIENT_BUILD,"name":"Old"}));
    assert_eq!(
        old.until(|v| v["type"] == "error")["code"],
        "protocol_mismatch"
    );
    let mut line = String::new();
    assert_eq!(old.0.read_line(&mut line).unwrap(), 0);

    healthy.0.get_mut().write_all(b"{bad json}\n").unwrap();
    assert_eq!(
        healthy.until(|v| v["type"] == "error")["code"],
        "invalid_message"
    );
    healthy.send(json!({"type":"ping","request_id":1}));
    assert_eq!(healthy.until(|v| v["type"] == "reply")["ok"], true);
    healthy.send(json!({"type":"set_team","request_id":1,"team":2}));
    assert_eq!(
        healthy.until(|v| v["type"] == "reply")["code"],
        "request_id_reused"
    );
    healthy.send(json!({"type":"ping","request_id":2}));
    assert_eq!(healthy.until(|v| v["type"] == "reply")["ok"], true);
}

#[test]
fn environment_queries_distinguish_heightfield_holes_and_missing_terrain_over_tcp() {
    let server = Server::start_with(Some(environment("06_ensk")));
    let (mut client, welcome) = Client::connect(&server, "Terrain probe");
    assert!(
        welcome["capabilities"]
            .as_array()
            .unwrap()
            .contains(&json!("environment_query_v2"))
    );
    client.send(json!({"type":"environment_query","request_id":1,"x":25,"z":25}));
    let wet = client.until(|v| v["type"] == "reply" && v["request_id"] == 1);
    assert_eq!(wet["environment"]["terrain"]["height"], -1.0);
    assert_eq!(wet["environment"]["water_depth"], 3.0);
    assert_eq!(wet["map_identity"]["map"], "06_ensk");
    client.send(json!({"type":"environment_query","request_id":2,"x":150,"z":25}));
    let holes = client.until(|v| v["type"] == "reply" && v["request_id"] == 2);
    assert_eq!(holes["environment"]["status"], "terrain_hole");
    assert!(holes["environment"]["water_depth"].is_null());
    client.send(json!({"type":"environment_query","request_id":3,"x":250,"z":25}));
    let missing = client.until(|v| v["type"] == "reply" && v["request_id"] == 3);
    assert_eq!(missing["environment"]["status"], "missing_terrain");
    assert!(missing["environment"]["water_depth"].is_null());
}

#[test]
fn world_queries_and_projectile_terrain_failures_are_contained_over_tcp() {
    let server = Server::start_with(Some(environment("06_ensk")));
    let (mut client, welcome) = Client::connect(&server, "Flight probe");
    assert_eq!(welcome["collision_scope"], "authored_static_and_terrain");
    client
        .send(json!({"type":"collision_query","request_id":1,"start":[25,9,25],"end":[25,-11,25]}));
    let hit = client.until(|v| v["type"] == "reply" && v["request_id"] == 1);
    assert_eq!(hit["trace"]["status"], "hit");
    assert_eq!(hit["trace"]["hit"]["kind"], "terrain");
    assert_eq!(hit["trace"]["hit"]["fraction"], 0.5);
    client.send(
        json!({"type":"collision_query","request_id":2,"start":[195,20,25],"end":[205,20,25]}),
    );
    let unknown = client.until(|v| v["type"] == "reply" && v["request_id"] == 2);
    assert_eq!(unknown["trace"]["status"], "unknown_terrain");
    assert_eq!(unknown["trace"]["fraction"], 0.5);

    client.send(json!({"type":"launch_query","request_id":3,"position":[195,20,25],"velocity":[100,0,0],"acceleration":[0,0,0],"lifetime_us":2_000_000}));
    let admitted = client.until(|v| v["type"] == "reply" && v["request_id"] == 3);
    let failed = client.until(|v| v["type"] == "projectile_terminal");
    assert_eq!(failed["terminal"]["id"], admitted["projectile_id"]);
    assert_eq!(failed["terminal"]["outcome"], "query_failed");
    assert_eq!(failed["terminal"]["failure"], "missing_terrain");
    assert_eq!(failed["terminal"]["position"], json!([200.0, 20.0, 25.0]));

    client.send(json!({"type":"launch_query","request_id":4,"position":[25,9,25],"velocity":[0,-100,0],"acceleration":[0,0,0],"lifetime_us":2_000_000}));
    let admitted = client.until(|v| v["type"] == "reply" && v["request_id"] == 4);
    let landed = client.until(|v| v["type"] == "projectile_terminal");
    assert_eq!(landed["terminal"]["id"], admitted["projectile_id"]);
    assert_eq!(landed["terminal"]["outcome"], "hit");
    assert_eq!(landed["terminal"]["hit"]["kind"], "terrain");
    assert!((landed["terminal"]["age_us"].as_f64().unwrap() - 100_000.0).abs() < 1e-6);
    client.send(json!({"type":"ping","request_id":5}));
    assert_eq!(
        client.until(|v| v["type"] == "reply" && v["request_id"] == 5)["ok"],
        true
    );
}

#[test]
fn mounted_vehicle_queries_reject_bad_modules_without_breaking_the_room() {
    let catalogue = wot_offline_server::vehicle::Catalogue::read(
        include_bytes!("fixtures/bare-vehicles.json").as_slice(),
    )
    .unwrap();
    let server = Server::start_assets(None, Some(catalogue));
    let (mut client, welcome) = Client::connect(&server, "Module probe");
    assert!(
        welcome["capabilities"]
            .as_array()
            .unwrap()
            .contains(&json!("bare_vehicle_query_v1"))
    );
    let mut selection = json!({"vehicle":"ussr:R11_MS-1","chassis":"T-18Bis","engine":"GAZ-M1",
        "fuel_tank":"Small","radio":"_71-TK-1","turrets":[{"turret":"T-18_mod","gun":"_37mm_Gochkins"}]});
    client.send(json!({"type":"vehicle_query","request_id":1,"selection":selection}));
    let drive = client.until(|v| v["type"] == "reply" && v["request_id"] == 1);
    assert_eq!(drive["bare_drive"]["mass_kg"], 4759.0);
    assert_eq!(drive["bare_drive"]["scope"], "default_mode_bare_modules");
    client.send(json!({"type":"client_physics_query","request_id":2,"selection":selection}));
    let projection = client.until(|v| v["type"] == "reply" && v["request_id"] == 2);
    assert_eq!(
        projection["client_physics"]["smpl_engine_power"],
        58.15045928955078
    );
    assert_eq!(
        projection["client_physics"]["scope"],
        "client_detailed_projection"
    );
    selection["engine"] = "uninstallable-engine".into();
    let invalid = json!({"type":"vehicle_query","request_id":3,"selection":selection});
    client.send(invalid.clone());
    let rejected = client.until(|v| v["type"] == "reply" && v["request_id"] == 3);
    assert_eq!(rejected["code"], "vehicle_component_not_installable");
    client.send(invalid);
    assert_eq!(
        client.until(|v| v["type"] == "reply" && v["request_id"] == 3),
        rejected
    );
    client.send(json!({"type":"ping","request_id":4}));
    assert_eq!(
        client.until(|v| v["type"] == "reply" && v["request_id"] == 4)["ok"],
        true
    );
}

#[test]
fn chassis_geometry_queries_use_mounted_mass_and_contain_invalid_geometry() {
    let vehicles = wot_offline_server::vehicle::Catalogue::read(
        include_bytes!("fixtures/bare-vehicles.json").as_slice(),
    )
    .unwrap();
    let physics = wot_offline_server::physics::Parameters::read(
        include_bytes!("fixtures/physics.json").as_slice(),
    )
    .unwrap();
    let server = Server::start_resources(None, Some(vehicles), Some(physics));
    let (mut client, welcome) = Client::connect(&server, "Chassis probe");
    assert!(
        welcome["capabilities"]
            .as_array()
            .unwrap()
            .contains(&json!("chassis_geometry_query_v1"))
    );
    let selection = json!({"vehicle":"ussr:R11_MS-1","chassis":"T-18Bis","engine":"GAZ-M1",
        "fuel_tank":"Small","radio":"_71-TK-1","turrets":[{"turret":"T-18_mod","gun":"_37mm_Gochkins"}]});
    let mut geometry =
        json!({"chassis_bounds":[[-1,0,-2.5],[1,1,2.5]],"hull_min_y":0,"hull_position_y":0.33});
    client.send(json!({"type":"chassis_geometry_query","request_id":1,"selection":selection,"geometry":geometry}));
    let result = client.until(|v| v["type"] == "reply" && v["request_id"] == 1);
    assert_eq!(result["geometry_source"], "query_input");
    assert_eq!(result["chassis_geometry"]["mass_tonnes"], 4759.0 * 0.001);
    assert_eq!(result["chassis_geometry"]["compression"], 0.88);
    assert_eq!(result["chassis_geometry"]["track_length"], 3.0);
    geometry["chassis_bounds"][1][1] = 0.into();
    client.send(json!({"type":"chassis_geometry_query","request_id":2,"selection":selection,"geometry":geometry}));
    let invalid = client.until(|v| v["type"] == "reply" && v["request_id"] == 2);
    assert_eq!(invalid["code"], "invalid chassis geometry");
    client.send(json!({"type":"ping","request_id":3}));
    assert_eq!(
        client.until(|v| v["type"] == "reply" && v["request_id"] == 3)["ok"],
        true
    );
}

#[test]
fn authored_chassis_query_uses_server_resources_and_rejects_client_dimensions() {
    let vehicles = wot_offline_server::vehicle::Catalogue::read(
        include_bytes!("fixtures/bare-vehicles.json").as_slice(),
    )
    .unwrap();
    let physics = wot_offline_server::physics::Parameters::read(
        include_bytes!("fixtures/physics.json").as_slice(),
    )
    .unwrap();
    let geometry = wot_offline_server::vehicle_geometry::GeometryCatalogue::read(
        include_bytes!("fixtures/vehicle-geometry.json").as_slice(),
    )
    .unwrap();
    let server = Server::start_full(None, Some(vehicles), Some(physics), Some(geometry));
    let (mut client, welcome) = Client::connect(&server, "Authored chassis");
    assert!(
        welcome["capabilities"]
            .as_array()
            .unwrap()
            .contains(&json!("vehicle_chassis_query_v1"))
    );
    let mut selection = json!({"vehicle":"ussr:R11_MS-1","chassis":"T-18Bis","engine":"GAZ-M1",
        "fuel_tank":"Small","radio":"_71-TK-1","turrets":[{"turret":"T-18_mod","gun":"_37mm_Gochkins"}]});
    client.send(json!({"type":"vehicle_chassis_query","request_id":1,"selection":selection,"geometry":{"chassis_bounds":[[-99,-99,-99],[99,99,99]]}}));
    assert_eq!(
        client.until(|v| v["type"] == "error")["code"],
        "invalid_message"
    );
    client.send(json!({"type":"vehicle_chassis_query","request_id":1,"selection":selection}));
    let result = client.until(|v| v["type"] == "reply" && v["request_id"] == 1);
    assert_eq!(result["geometry_source"], "authored_bsp_bounds");
    assert_eq!(result["geometry"]["mass_kg"], 4759.0);
    assert_eq!(result["geometry"]["hull"]["triangles"], 228);
    assert_eq!(result["geometry"]["chassis"]["triangles"], 368);
    assert_eq!(result["chassis_geometry"]["compression"], 0.88);
    selection["engine"] = "unknown-engine".into();
    client.send(json!({"type":"vehicle_chassis_query","request_id":2,"selection":selection}));
    assert_eq!(
        client.until(|v| v["type"] == "reply" && v["request_id"] == 2)["code"],
        "vehicle_component_not_installable"
    );
    client.send(json!({"type":"ping","request_id":3}));
    assert_eq!(
        client.until(|v| v["type"] == "reply" && v["request_id"] == 3)["ok"],
        true
    );
}

#[test]
fn chassis_probes_keep_holes_and_missing_coverage_distinct_over_tcp() {
    let vehicles = wot_offline_server::vehicle::Catalogue::read(
        include_bytes!("fixtures/bare-vehicles.json").as_slice(),
    )
    .unwrap();
    let physics = wot_offline_server::physics::Parameters::read(
        include_bytes!("fixtures/physics.json").as_slice(),
    )
    .unwrap();
    let geometry = wot_offline_server::vehicle_geometry::GeometryCatalogue::read(
        include_bytes!("fixtures/vehicle-geometry.json").as_slice(),
    )
    .unwrap();
    let server = Server::start_full(
        Some(environment("06_ensk")),
        Some(vehicles),
        Some(physics),
        Some(geometry),
    );
    let (mut client, welcome) = Client::connect(&server, "Footprint probes");
    assert!(
        welcome["capabilities"]
            .as_array()
            .unwrap()
            .contains(&json!("chassis_probe_query_v1"))
    );
    let selection = json!({"vehicle":"ussr:R11_MS-1","chassis":"T-18Bis","engine":"GAZ-M1","fuel_tank":"Small","radio":"_71-TK-1","turrets":[{"turret":"T-18_mod","gun":"_37mm_Gochkins"}]});
    for (request_id, x, right_status) in [(1, 150.4, "clear"), (2, 200.0, "unknown_terrain")] {
        client.send(
            json!({"type":"chassis_probe_query","request_id":request_id,"selection":selection,
            "pose":{"position":[x,-1.4,30],"yaw":0,"pitch":0,"roll":0}}),
        );
        let reply = client.until(|v| v["type"] == "reply" && v["request_id"] == request_id);
        assert_eq!(reply["ok"], true);
        assert_eq!(reply["report"]["scope"], "five_pair_collision_candidates");
        let probes = reply["report"]["probes"].as_array().unwrap();
        assert_eq!(probes.len(), 10);
        for probe in probes {
            if probe["side"] == "left" {
                assert_eq!(probe["trace"]["status"], "hit");
                assert_eq!(probe["trace"]["hit"]["kind"], "terrain");
            } else {
                assert_eq!(probe["trace"]["status"], right_status);
            }
        }
    }
    client.send(json!({"type":"ping","request_id":3}));
    assert_eq!(
        client.until(|v| v["type"] == "reply" && v["request_id"] == 3)["ok"],
        true
    );
}

#[test]
fn mixed_map_resources_fail_before_accepting_a_room() {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let result = transport::serve(
        listener,
        tagged_world(),
        Some(environment("13_erlenberg")),
        None,
        None,
        None,
        Arc::new(AtomicBool::new(false)),
    );
    assert_eq!(result.unwrap_err().kind(), std::io::ErrorKind::InvalidData);
}

#[test]
fn an_observing_lobby_gets_statistics_without_a_seat() {
    let server = Server::start_tank();
    let mut lobby = Client(BufReader::new(TcpStream::connect(server.address).unwrap()));
    lobby
        .0
        .get_mut()
        .set_read_timeout(Some(Duration::from_secs(3)))
        .unwrap();
    lobby.send(
        json!({"type":"hello","protocol":6,"client_build":CLIENT_BUILD,
        "name":"Lobby","observer":true}),
    );
    let welcome = lobby.until(|v| v["type"] == "welcome");
    assert_eq!(welcome["capabilities"], json!(["battle_statistics_v1"]));

    let (mut player, _) = Client::connect(&server, "Player");
    player.send(json!({"type":"take_tank","request_id":1}));
    assert_eq!(player.until(|v| v["type"] == "reply")["ok"], true);
    player.send(json!({"type":"statistics","request_id":2}));
    assert_eq!(
        player.until(|v| v["type"] == "reply")["code"],
        "observers_only"
    );

    lobby.send(json!({"type":"statistics","request_id":1}));
    // Neither snapshots nor the lobby's players come before the answer.
    let mut line = String::new();
    lobby.0.read_line(&mut line).unwrap();
    let reply: Value = serde_json::from_str(&line).unwrap();
    assert_eq!(
        (&reply["type"], &reply["request_id"], &reply["result"]),
        (&json!("reply"), &json!(1), &Value::Null)
    );
    lobby.send(json!({"type":"take_tank","request_id":2}));
    assert_eq!(
        lobby.until(|v| v["type"] == "error")["code"],
        "observer_only_watches"
    );
}
