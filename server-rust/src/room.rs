//! Single-owner development room. Protocol 6 deliberately does not advertise v5 compatibility.
//! Vehicle simulation and gameplay readiness are not fabricated from collision-query results.
use crate::battle::{Battle, Entry, Fit};
use crate::collision::CollisionScene;
use crate::environment::Environment;
use crate::geometry::{Vec3, World};
use crate::physics::{Geometry, Parameters};
use crate::projectile::Launch;
use crate::radio::Call;
use crate::transport::Peer;
use crate::vehicle::{Catalogue, Selection};
use crate::vehicle_geometry::GeometryCatalogue;
use crate::{CLIENT_BUILD, PROTOCOL_VERSION};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::collections::{BTreeMap, VecDeque};

const MAX_PLAYERS: usize = 30;
const REQUEST_HISTORY: usize = 32;
/// A player's allowance grows by this every tick, and a stalled connection may
/// deliver what it saved up for a few seconds at once.
const COMMANDS_PER_TICK: u32 = 8;
const COMMAND_BURST: u32 = 256;
const MAX_PLAYER_PROJECTILES: usize = 64;
#[derive(Clone, Debug, Deserialize, Serialize, PartialEq)]
#[serde(tag = "type", rename_all = "snake_case", deny_unknown_fields)]
pub enum Command {
    Hello {
        protocol: u32,
        client_build: String,
        name: String,
        /// A lobby which only asks for statistics: no seat and no snapshots.
        #[serde(default)]
        observer: bool,
    },
    Ping {
        request_id: u64,
    },
    SetTeam {
        request_id: u64,
        team: u8,
    },
    Raycast {
        request_id: u64,
        start: Vec3,
        end: Vec3,
    },
    EnvironmentQuery {
        request_id: u64,
        x: f64,
        z: f64,
    },
    CollisionQuery {
        request_id: u64,
        start: Vec3,
        end: Vec3,
    },
    VehicleQuery {
        request_id: u64,
        selection: Selection,
    },
    ClientPhysicsQuery {
        request_id: u64,
        selection: Selection,
    },
    ChassisGeometryQuery {
        request_id: u64,
        selection: Selection,
        geometry: Box<Geometry>,
    },
    VehicleChassisQuery {
        request_id: u64,
        selection: Selection,
    },
    ChassisProbeQuery {
        request_id: u64,
        selection: Selection,
        pose: Box<crate::support::Pose>,
    },
    LaunchQuery {
        request_id: u64,
        position: Vec3,
        velocity: Vec3,
        acceleration: Vec3,
        lifetime_us: u64,
    },
    TakeTank {
        request_id: u64,
        /// Absent for the bare vehicle of the profile.
        #[serde(default)]
        build: Option<crate::tank::Build>,
        /// The place which the lobby kept for this player; absent for any.
        #[serde(default)]
        vehicle_id: Option<u32>,
    },
    /// What every vehicle did so far, for a lobby which settles the battle.
    Statistics {
        request_id: u64,
    },
    /// All radio calls which hold now, for a lobby which admits them.
    Calls {
        request_id: u64,
        calls: Vec<Call>,
    },
    TankGun {
        request_id: u64,
        generation: u64,
        fit: Box<Fit>,
    },
    /// The same for server crews, whose vehicles one client describes.
    CrewGun {
        request_id: u64,
        generation: u64,
        vehicle_ids: Vec<u32>,
        fit: Box<Fit>,
        gunnery: Box<crate::gunnery::Gunnery>,
        /// Tactical traits; a crew with a lane needs them.
        #[serde(default)]
        profile: Option<Box<crate::tactics::Profile>>,
    },
    TankEquipment {
        request_id: u64,
        generation: u64,
        id: u32,
        /// The device or crewman for a kit which treats only one.
        #[serde(default)]
        selected: Option<crate::critical::Extra>,
        /// The wanted state of a consumable which is switched.
        #[serde(default)]
        active: Option<bool>,
    },
    TankFire {
        request_id: u64,
        generation: u64,
        selected: usize,
        trigger: crate::gun::Trigger,
    },
    TankGunSetting {
        request_id: u64,
        generation: u64,
        setting: crate::gun::Setting,
    },
    TankInput {
        request_id: u64,
        generation: u64,
        sequence: u64,
        signals: u32,
        engine_enabled: bool,
    },
    ReleaseTank {
        request_id: u64,
        generation: u64,
    },
    TankAim {
        request_id: u64,
        generation: u64,
        sequence: u64,
        gun_angles: [f64; 2],
        /// The present gun ray, sent while a burst is running.
        #[serde(default)]
        trigger: Option<crate::gun::Trigger>,
        /// Where the sight points, for the hull which follows it.
        #[serde(default)]
        laying: Option<crate::siege::Laying>,
    },
    TankSiege {
        request_id: u64,
        generation: u64,
        enabled: bool,
    },
    Leave {
        request_id: u64,
    },
}

impl Command {
    fn request_id(&self) -> Option<u64> {
        match self {
            Self::Hello { .. } => None,
            Self::Ping { request_id }
            | Self::SetTeam { request_id, .. }
            | Self::Raycast { request_id, .. }
            | Self::EnvironmentQuery { request_id, .. }
            | Self::CollisionQuery { request_id, .. }
            | Self::VehicleQuery { request_id, .. }
            | Self::ClientPhysicsQuery { request_id, .. }
            | Self::ChassisGeometryQuery { request_id, .. }
            | Self::VehicleChassisQuery { request_id, .. }
            | Self::ChassisProbeQuery { request_id, .. }
            | Self::LaunchQuery { request_id, .. }
            | Self::TakeTank { request_id, .. }
            | Self::Statistics { request_id }
            | Self::Calls { request_id, .. }
            | Self::TankGun { request_id, .. }
            | Self::CrewGun { request_id, .. }
            | Self::TankFire { request_id, .. }
            | Self::TankEquipment { request_id, .. }
            | Self::TankGunSetting { request_id, .. }
            | Self::TankInput { request_id, .. }
            | Self::TankAim { request_id, .. }
            | Self::TankSiege { request_id, .. }
            | Self::ReleaseTank { request_id, .. }
            | Self::Leave { request_id } => Some(*request_id),
        }
    }
}

struct Player {
    peer: Peer,
    name: String,
    team: u8,
    latest_request: u64,
    history: VecDeque<(u64, Command, Value)>,
    allowance: u32,
}

pub struct Room {
    battle: Battle,
    vehicles: Option<Catalogue>,
    physics: Option<Parameters>,
    vehicle_geometry: Option<GeometryCatalogue>,
    players: BTreeMap<u64, Player>,
    observers: BTreeMap<u64, Peer>,
    host_id: Option<u64>,
    tick: u64,
    time_us: u64,
}

impl Room {
    pub fn new(
        world: World,
        environment: Option<Environment>,
        vehicles: Option<Catalogue>,
        physics: Option<Parameters>,
        vehicle_geometry: Option<GeometryCatalogue>,
    ) -> Result<Self, &'static str> {
        Ok(Self {
            battle: Battle::new(CollisionScene::new(world, environment)?),
            vehicles,
            physics,
            vehicle_geometry,
            players: BTreeMap::new(),
            observers: BTreeMap::new(),
            host_id: None,
            tick: 0,
            time_us: 0,
        })
    }

    pub fn with_battle_seconds(mut self, seconds: u64) -> Result<Self, &'static str> {
        self.battle.last(seconds)?;
        Ok(self)
    }

    pub fn with_countdown_seconds(mut self, seconds: u64) -> Result<Self, &'static str> {
        self.battle.count_down(seconds)?;
        Ok(self)
    }

    pub fn with_destructibles(
        mut self,
        value: crate::destructibles::Destructibles,
    ) -> Result<Self, &'static str> {
        self.battle.scene = self.battle.scene.with_destructibles(value)?;
        Ok(self)
    }

    pub fn with_foliage(mut self, value: crate::spotting::Foliage) -> Result<Self, &'static str> {
        self.battle.scene = self.battle.scene.with_foliage(value)?;
        Ok(self)
    }

    pub fn with_navigation(
        mut self,
        graph: crate::navigation::Graph,
    ) -> Result<Self, &'static str> {
        self.battle.navigate(graph)?;
        Ok(self)
    }

    /// Add one vehicle of the battle, in the order of its roster.
    pub fn with_vehicle(mut self, entry: Entry) -> Result<Self, &'static str> {
        self.battle.enlist(entry)?;
        Ok(self)
    }

    /// What a seated player learns about a generation which it has joined.
    fn welcome_to_battle(&self, id: u64, peer: &Peer) {
        let team = self.battle.team_of(id).unwrap_or(1);
        peer.send(json!({"type":"tank_spawn","vehicle":self.battle.own(id),
            "vehicles":self.battle.vehicles(team),"battle":self.battle.status()}));
        for message in self.battle.broken_messages() {
            peer.send(message);
        }
    }

    /// A new player joins the side whose places are emptier.
    fn free_team(&self) -> u8 {
        let seats = self.battle.seats();
        let first = self.battle.first_team();
        let free = |team: u8| {
            let taken = self.players.values().filter(|p| p.team == team).count();
            seats[usize::from(team - 1)] as i64 - taken as i64
        };
        if free(3 - first) > free(first) {
            3 - first
        } else {
            first
        }
    }

    pub fn command(&mut self, id: u64, peer: &Peer, command: Command) {
        if let Command::Hello {
            protocol,
            client_build,
            name,
            observer,
        } = command
        {
            if self.players.contains_key(&id) || self.observers.contains_key(&id) {
                peer.send(json!({"type":"error", "code":"already_joined"}));
                return;
            }
            let error = if protocol != PROTOCOL_VERSION {
                Some("protocol_mismatch")
            } else if client_build != CLIENT_BUILD {
                Some("unsupported_client_build")
            } else if name.trim().is_empty()
                || name.chars().count() > 48
                || name.chars().any(char::is_control)
            {
                Some("invalid_name")
            } else if self.players.len() >= MAX_PLAYERS && !observer {
                Some("room_full")
            } else {
                None
            };
            if let Some(code) = error {
                peer.send_and_close(
                    json!({"type":"error", "code":code, "protocol":PROTOCOL_VERSION}),
                );
                return;
            }
            if observer {
                self.observers.insert(id, peer.clone());
                peer.send(json!({"type":"welcome", "protocol":PROTOCOL_VERSION,
                    "client_build":CLIENT_BUILD, "player_id":id, "simulation":"rust",
                    "gameplay_ready":false, "capabilities":["battle_statistics_v1"],
                    "map_identity":self.battle.scene.world().identity()}));
                return;
            }
            let team = self.free_team();
            self.players.insert(
                id,
                Player {
                    peer: peer.clone(),
                    name: name.trim().into(),
                    team,
                    latest_request: 0,
                    history: VecDeque::new(),
                    allowance: COMMAND_BURST,
                },
            );
            if self.host_id.is_none() {
                self.host_id = Some(id);
            }
            let mut capabilities =
                vec!["room_v1", "static_collision_query_v1", "ballistic_query_v2"];
            if self.battle.seats() != [0; 2] {
                capabilities.push("tank_control_v2");
                capabilities.push("tank_aim_v2");
                capabilities.push("tank_gun_v19");
                if self.battle.has_enemies() {
                    capabilities.push("battle_roster_v1");
                }
                if self.battle.has_bases() {
                    capabilities.push("base_capture_v1");
                }
                if self.battle.scene.destructibles().is_some() {
                    capabilities.push("destructibles_v1");
                }
            }
            if self.battle.scene.environment().is_some() {
                capabilities.push("environment_query_v2");
                capabilities.push("world_collision_query_v1");
            }
            if self.vehicles.is_some() {
                capabilities.push("bare_vehicle_query_v1");
                capabilities.push("client_physics_query_v1");
                if self.physics.is_some() {
                    capabilities.push("chassis_geometry_query_v1");
                    if self.vehicle_geometry.is_some() {
                        capabilities.push("vehicle_chassis_query_v1");
                        if self.battle.scene.environment().is_some() {
                            capabilities.push("chassis_probe_query_v1");
                        }
                    }
                }
            }
            peer.send(
                json!({"type":"welcome", "protocol":PROTOCOL_VERSION, "client_build":CLIENT_BUILD,
                "player_id":id, "simulation":"rust", "gameplay_ready":false,
                "capabilities":capabilities,
                "map_identity":self.battle.scene.world().identity(),
                "collision_scope":self.battle.scene.scope(),
                "collision_triangles":self.battle.scene.world().triangle_count()}),
            );
            self.broadcast(self.lobby());
            return;
        }
        if self.observers.contains_key(&id) {
            return match command {
                Command::Statistics { request_id } => {
                    let mut reply = self.battle.statistics();
                    reply["type"] = json!("reply");
                    reply["request_id"] = json!(request_id);
                    reply["ok"] = json!(true);
                    peer.send(reply);
                }
                Command::Calls { request_id, calls } => {
                    peer.send(match self.battle.answer_calls(calls) {
                        Ok(()) => json!({"type":"reply", "request_id":request_id, "ok":true}),
                        Err(code) => error(request_id, code),
                    });
                }
                _ => peer.send(json!({"type":"error", "code":"observer_only_watches"})),
            };
        }
        let Some(player) = self.players.get_mut(&id) else {
            peer.send_and_close(json!({"type":"error", "code":"hello_required"}));
            return;
        };
        let request_id = command.request_id().unwrap();
        if let Some((_, previous, response)) =
            player.history.iter().find(|(seq, _, _)| *seq == request_id)
        {
            if previous == &command {
                peer.send(response.clone());
            } else {
                peer.send(error(request_id, "request_id_reused"));
            }
            return;
        }
        if request_id == 0 || request_id <= player.latest_request {
            peer.send(error(request_id, "stale_request"));
            return;
        }
        let Some(allowance) = player.allowance.checked_sub(1) else {
            peer.send(error(request_id, "rate_limit"));
            return;
        };
        player.allowance = allowance;
        let mut publish_lobby = false;
        let mut leave = false;
        let response = match &command {
            Command::TankGun {
                generation, fit, ..
            } => match self.battle.arm(id, *generation, fit) {
                Ok(()) => gun_reply(request_id, self.battle.body(id)),
                Err(code) => error(request_id, code),
            },
            Command::CrewGun {
                generation,
                vehicle_ids,
                fit,
                gunnery,
                profile,
                ..
            } => settled(
                request_id,
                self.battle.arm_crews(
                    id,
                    *generation,
                    vehicle_ids,
                    fit,
                    gunnery,
                    profile.as_deref(),
                ),
            ),
            Command::TankGunSetting {
                generation,
                setting,
                ..
            } => match self.battle.gun_setting(id, *generation, *setting) {
                Ok(instant) => {
                    let mut reply = gun_reply(request_id, self.battle.body(id));
                    reply["intuition"] = json!(instant);
                    reply
                }
                Err(code) => error(request_id, code),
            },
            Command::TankEquipment {
                generation,
                id: kit,
                selected,
                active,
                ..
            } => settled(
                request_id,
                self.battle
                    .use_equipment(id, *generation, *kit, *selected, *active),
            ),
            Command::TankFire {
                generation,
                selected,
                trigger,
                ..
            } => {
                let flights = self.battle.projectiles.snapshot();
                if flights.iter().filter(|p| p.owner_id == id).count() >= MAX_PLAYER_PROJECTILES {
                    error(request_id, "player_projectile_capacity")
                } else {
                    match self
                        .battle
                        .fire(id, *generation, request_id, *selected, *trigger)
                    {
                        Ok(shot) => {
                            let mut reply = gun_reply(request_id, self.battle.body(id));
                            reply["projectile_id"] = json!(shot.flight.id);
                            reply["shell_id"] = json!(shot.shell_id);
                            reply
                        }
                        Err(code) => error(request_id, code),
                    }
                }
            }
            Command::Statistics { .. } | Command::Calls { .. } => {
                error(request_id, "observers_only")
            }
            Command::TakeTank {
                build, vehicle_id, ..
            } => {
                let (team, name) = (player.team, player.name.clone());
                match self
                    .battle
                    .take(id, team, &name, build.as_ref(), *vehicle_id)
                {
                    Ok(generation) => {
                        // A full side leaves a place on the other one.
                        let team = self.battle.team_of(id).unwrap();
                        self.players.get_mut(&id).unwrap().team = team;
                        self.welcome_to_battle(id, peer);
                        json!({"type":"reply","request_id":request_id,"ok":true,"generation":generation})
                    }
                    Err(code) => error(request_id, code),
                }
            }
            Command::TankInput {
                generation,
                sequence,
                signals,
                engine_enabled,
                ..
            } => match self
                .battle
                .input(id, *generation, *sequence, *signals, *engine_enabled)
            {
                Ok(()) => {
                    json!({"type":"reply","request_id":request_id,"ok":true,"input_sequence":sequence})
                }
                Err(code) => error(request_id, code),
            },
            Command::TankAim {
                generation,
                sequence,
                gun_angles,
                trigger,
                laying,
                ..
            } => match self
                .battle
                .aim(id, *generation, *sequence, *gun_angles, *trigger, *laying)
            {
                Ok(()) => {
                    json!({"type":"reply","request_id":request_id,"ok":true,"aim_sequence":sequence})
                }
                Err(code) => error(request_id, code),
            },
            Command::TankSiege {
                generation,
                enabled,
                ..
            } => settled(request_id, self.battle.siege(id, *generation, *enabled)),
            Command::ReleaseTank { generation, .. } => {
                settled(request_id, self.battle.release(id, *generation))
            }
            Command::Ping { .. } => {
                json!({"type":"reply", "request_id":request_id, "ok":true, "time_us":self.time_us})
            }
            Command::SetTeam { team, .. } => {
                let team = *team;
                if !(1..=2).contains(&team) {
                    error(request_id, "invalid_team")
                } else if self
                    .players
                    .iter()
                    .filter(|(other, p)| **other != id && p.team == team)
                    .count()
                    >= 15
                {
                    error(request_id, "team_full")
                } else {
                    self.players.get_mut(&id).unwrap().team = team;
                    publish_lobby = true;
                    json!({"type":"reply", "request_id":request_id, "ok":true})
                }
            }
            Command::Raycast { start, end, .. } => {
                if start
                    .0
                    .iter()
                    .chain(end.0.iter())
                    .any(|v| v.abs() > 1_000_000.0)
                {
                    error(request_id, "query_out_of_bounds")
                } else {
                    match self.battle.scene.world().raycast(*start, *end) {
                        Ok(hit) => {
                            json!({"type":"reply", "request_id":request_id, "ok":true, "hit":hit})
                        }
                        Err(message) => error(request_id, message),
                    }
                }
            }
            Command::EnvironmentQuery { x, z, .. } => match self.battle.scene.environment() {
                None => error(request_id, "environment_not_loaded"),
                Some(environment) => match environment.query(*x, *z) {
                    Ok(sample) => json!({"type":"reply", "request_id":request_id, "ok":true,
                        "map_identity":environment.identity(), "environment":sample}),
                    Err(message) => error(request_id, message),
                },
            },
            Command::ChassisProbeQuery {
                selection, pose, ..
            } => match (&self.vehicles, &self.physics, &self.vehicle_geometry) {
                (None, _, _) => error(request_id, "vehicle_catalogue_not_loaded"),
                (_, None, _) => error(request_id, "physics_parameters_not_loaded"),
                (_, _, None) => error(request_id, "vehicle_geometry_not_loaded"),
                (Some(catalogue), Some(parameters), Some(geometries)) => match geometries
                    .resolve(catalogue, selection)
                    .and_then(|geometry| {
                        crate::support::probe(&self.battle.scene, &geometry, parameters, **pose)
                    }) {
                    Ok(report) => json!({"type":"reply","request_id":request_id,"ok":true,
                                "geometry_source":"authored_bsp_bounds","report":report}),
                    Err(message) => error(request_id, message),
                },
            },
            Command::VehicleChassisQuery { selection, .. } => {
                match (&self.vehicles, &self.physics, &self.vehicle_geometry) {
                    (None, _, _) => error(request_id, "vehicle_catalogue_not_loaded"),
                    (_, None, _) => error(request_id, "physics_parameters_not_loaded"),
                    (_, _, None) => error(request_id, "vehicle_geometry_not_loaded"),
                    (Some(catalogue), Some(parameters), Some(geometries)) => match geometries
                        .resolve(catalogue, selection)
                        .and_then(|geometry| {
                            parameters
                                .geometry(geometry.mass_kg, geometry.input)
                                .map(|layout| (geometry, layout))
                        }) {
                        Ok((geometry, layout)) => {
                            json!({"type":"reply","request_id":request_id,"ok":true,
                            "geometry_source":"authored_bsp_bounds","geometry":geometry,"chassis_geometry":layout})
                        }
                        Err(message) => error(request_id, message),
                    },
                }
            }
            Command::ChassisGeometryQuery {
                selection,
                geometry,
                ..
            } => match (&self.vehicles, &self.physics) {
                (None, _) => error(request_id, "vehicle_catalogue_not_loaded"),
                (_, None) => error(request_id, "physics_parameters_not_loaded"),
                (Some(catalogue), Some(parameters)) => match catalogue
                    .resolve(selection)
                    .and_then(|drive| parameters.geometry(drive.mass_kg, **geometry))
                {
                    Ok(layout) => json!({"type":"reply","request_id":request_id,"ok":true,
                        "geometry_source":"query_input","selection":selection,"chassis_geometry":layout}),
                    Err(message) => error(request_id, message),
                },
            },
            Command::ClientPhysicsQuery { selection, .. } => match &self.vehicles {
                None => error(request_id, "vehicle_catalogue_not_loaded"),
                Some(catalogue) => match catalogue.resolve_client_physics(selection) {
                    Ok(physics) => {
                        json!({"type":"reply","request_id":request_id,"ok":true,"client_physics":physics})
                    }
                    Err(message) => error(request_id, message),
                },
            },
            Command::VehicleQuery { selection, .. } => match &self.vehicles {
                None => error(request_id, "vehicle_catalogue_not_loaded"),
                Some(catalogue) => match catalogue.resolve(selection) {
                    Ok(drive) => {
                        json!({"type":"reply","request_id":request_id,"ok":true,"bare_drive":drive})
                    }
                    Err(message) => error(request_id, message),
                },
            },
            Command::CollisionQuery { start, end, .. } => {
                if self.battle.scene.environment().is_none() {
                    error(request_id, "environment_not_loaded")
                } else if start
                    .0
                    .iter()
                    .chain(end.0.iter())
                    .any(|v| v.abs() > 1_000_000.0)
                {
                    error(request_id, "query_out_of_bounds")
                } else {
                    match self.battle.scene.raycast(*start, *end) {
                        Ok(trace) => {
                            json!({"type":"reply","request_id":request_id,"ok":true,"trace":trace})
                        }
                        Err(message) => error(request_id, message),
                    }
                }
            }
            Command::LaunchQuery {
                position,
                velocity,
                acceleration,
                lifetime_us,
                ..
            } => {
                if self
                    .battle
                    .projectiles
                    .snapshot()
                    .iter()
                    .filter(|p| p.owner_id == id)
                    .count()
                    >= MAX_PLAYER_PROJECTILES
                {
                    error(request_id, "player_projectile_capacity")
                } else {
                    let launch = Launch {
                        position: *position,
                        velocity: *velocity,
                        acceleration: *acceleration,
                        lifetime_us: *lifetime_us,
                    };
                    match self.battle.projectiles.launch(id, request_id, launch) {
                        Ok(flight) => {
                            self.broadcast(
                                json!({"type":"projectile_launch", "time_us":self.time_us,
                                "collision_scope":self.battle.scene.scope(),"projectile":flight}),
                            );
                            json!({"type":"reply", "request_id":request_id, "ok":true, "projectile_id":flight.id})
                        }
                        Err(message) => error(request_id, message),
                    }
                }
            }
            Command::Leave { .. } => {
                leave = true;
                json!({"type":"reply", "request_id":request_id, "ok":true})
            }
            Command::Hello { .. } => unreachable!(),
        };
        if leave {
            peer.send_and_close(response);
            self.disconnect(id);
            return;
        }
        // Everybody hears what a command did before its sender gets the answer.
        self.publish_battle();
        let player = self.players.get_mut(&id).unwrap();
        player.latest_request = request_id;
        player
            .history
            .push_back((request_id, command, response.clone()));
        if player.history.len() > REQUEST_HISTORY {
            player.history.pop_front();
        }
        peer.send(response);
        if publish_lobby {
            self.broadcast(self.lobby());
        }
    }

    pub fn disconnect(&mut self, id: u64) {
        self.observers.remove(&id);
        if self.players.remove(&id).is_none() {
            return;
        }
        if self.host_id == Some(id) {
            self.host_id = self.players.keys().next().copied();
        }
        self.battle.leave(id);
        self.publish_battle();
        // Admitted projectiles continue after the owner disconnects.
        self.broadcast(self.lobby());
    }

    pub fn tick(&mut self) {
        self.tick += 1;
        // Rational 30 Hz clock: no accumulating 33333-us truncation.
        self.time_us = (self.tick as u128 * 1_000_000 / crate::TICK_HZ as u128) as u64;
        for player in self.players.values_mut() {
            player.allowance = (player.allowance + COMMANDS_PER_TICK).min(COMMAND_BURST);
        }
        self.battle
            .advance(self.tick, self.time_us, self.players.len());
        self.publish_battle();
        if self.tick % 2 == 0 {
            self.publish_snapshots();
        }
        let closed: Vec<_> = self
            .players
            .iter()
            .filter_map(|(&id, p)| p.peer.closed().then_some(id))
            .collect();
        for id in closed {
            self.disconnect(id);
        }
    }

    fn publish_battle(&mut self) {
        for message in self.battle.take_messages() {
            self.broadcast(message);
        }
    }

    /// Each player sees its own vehicle, and the others as its team knows them.
    fn publish_snapshots(&self) {
        let common = json!({"type":"snapshot", "server_tick":self.tick, "time_us":self.time_us,
            "projectiles":self.battle.projectiles.snapshot(),
            "battle":self.battle.status(), "bases":self.battle.bases_snapshot()});
        let mut sides = [None, None];
        for (&id, player) in &self.players {
            let team = self.battle.team_of(id).unwrap_or(player.team);
            let side = &mut sides[usize::from(team - 1)];
            let vehicles = side.get_or_insert_with(|| self.battle.vehicles(team));
            let mut snapshot = common.clone();
            snapshot["vehicle"] = json!(self.battle.own(id));
            snapshot["vehicles"] = vehicles.clone();
            player.peer.snapshot(snapshot);
        }
    }

    fn lobby(&self) -> Value {
        json!({"type":"lobby", "protocol":PROTOCOL_VERSION, "host_player_id":self.host_id,
            "phase":"development", "gameplay_ready":false,
            "players":self.players.iter().map(|(&id,p)| json!({"id":id,"name":p.name,"team":p.team})).collect::<Vec<_>>()})
    }

    fn broadcast(&self, message: Value) {
        for player in self.players.values() {
            player.peer.send(message.clone());
        }
    }
}

fn gun_reply(request_id: u64, tank: Option<&crate::tank::Session>) -> Value {
    let state = tank.and_then(|tank| tank.gun_state());
    json!({"type":"reply", "request_id":request_id, "ok":true, "gun_state":state})
}

fn settled(request_id: u64, result: Result<(), &'static str>) -> Value {
    match result {
        Ok(()) => json!({"type":"reply","request_id":request_id,"ok":true}),
        Err(code) => error(request_id, code),
    }
}

fn error(request_id: u64, code: &str) -> Value {
    json!({"type":"reply", "request_id":request_id, "ok":false, "code":code})
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn json_coordinates_preserve_float32_boundary_ties() {
        // A BWWa cell centre from #1513 Redshire. An approximate decimal parser
        // used to move this f64 by one ULP, changing its local float32 coordinate
        // and the native point-height result. This applies to network commands,
        // not just the optional resource-audit reader.
        let raw = r#"{"type":"environment_query","request_id":1,"x":-167.43717765808105,"z":-556.1445083618164}"#;
        let Command::EnvironmentQuery { x, z, .. } = serde_json::from_str(raw).unwrap() else {
            panic!("wrong command")
        };
        assert_eq!(x.to_bits(), (-167.43717765808105f64).to_bits());
        assert_eq!(z.to_bits(), (-556.1445083618164f64).to_bits());
        assert_eq!(((x + 200.0) as f32).to_bits(), 0x42024054);
    }
}
