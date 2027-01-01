//! Single-owner development room. Protocol 6 deliberately does not advertise v5 compatibility.
//! Vehicle simulation and gameplay readiness are not fabricated from collision-query results.
use crate::collision::CollisionScene;
use crate::environment::Environment;
use crate::geometry::{Vec3, World};
use crate::opponent::{Enemy, Opponent};
use crate::physics::{Geometry, Parameters};
use crate::projectile::{Event, Launch, Projectiles};
use crate::target::{OWN_ID, Target};
use crate::transport::Peer;
use crate::vehicle::{Catalogue, Selection};
use crate::vehicle_geometry::GeometryCatalogue;
use crate::{CLIENT_BUILD, PROTOCOL_VERSION};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::collections::{BTreeMap, VecDeque};

const MAX_PLAYERS: usize = 30;
const REQUEST_HISTORY: usize = 32;
const MAX_PLAYER_PROJECTILES: usize = 64;
/// Broken objects in one message to a late client.
const BROKEN_BATCH: usize = 512;
/// The working server's battle length and its bounds.
const BATTLE_SECONDS: u64 = 900;
const BATTLE_SECONDS_RANGE: std::ops::RangeInclusive<u64> = 60..=14_400;

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq)]
#[serde(tag = "type", rename_all = "snake_case", deny_unknown_fields)]
pub enum Command {
    Hello {
        protocol: u32,
        client_build: String,
        name: String,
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
    },
    TankGun {
        request_id: u64,
        generation: u64,
        selection: Selection,
        definition: Box<crate::gun::Definition>,
        /// Laying data for a target crew, which mounts this same gun.
        #[serde(default)]
        gunnery: Option<Box<crate::gunnery::Gunnery>>,
        /// Vision and camouflage of the controlled tank; a target requires them.
        #[serde(default)]
        spotting: Option<Box<crate::spotting::Definition>>,
        /// Consumables of the controlled tank and of a target crew.
        #[serde(default)]
        equipment: Vec<crate::equipment::Kit>,
        #[serde(default)]
        crew_equipment: Vec<crate::equipment::Kit>,
        /// Tactical traits of this same vehicle, for a crew with a lane.
        #[serde(default)]
        crew_profile: Option<Box<crate::tactics::Profile>>,
        /// Perks of the controlled tank's loaders.
        #[serde(default)]
        loader: crate::loader::Perks,
        /// Full reload of a target crew, whose devices and skills can differ.
        #[serde(default)]
        crew_reload_us: Option<u64>,
        /// Vision and camouflage of a target, whose crew and devices differ too.
        #[serde(default)]
        crew_spotting: Option<Box<crate::spotting::Definition>>,
        /// Driving factors of both crews.
        #[serde(default)]
        mobility: crate::mobility::Mobility,
        #[serde(default)]
        crew_mobility: crate::mobility::Mobility,
        /// Toolbox and repair skills of the controlled tank.
        #[serde(default)]
        repair: crate::critical::Repair,
        /// Crew levels which devices, brotherhood and food add to the controlled tank.
        #[serde(default)]
        level_increase: f64,
        /// What devices of the controlled tank take off a stun: duration, strength.
        #[serde(default)]
        stun_resistance: [f64; 2],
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
            | Self::TankGun { request_id, .. }
            | Self::TankFire { request_id, .. }
            | Self::TankEquipment { request_id, .. }
            | Self::TankGunSetting { request_id, .. }
            | Self::TankInput { request_id, .. }
            | Self::TankAim { request_id, .. }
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
    commands_this_tick: u32,
}

pub struct Room {
    scene: CollisionScene,
    vehicles: Option<Catalogue>,
    physics: Option<Parameters>,
    vehicle_geometry: Option<GeometryCatalogue>,
    players: BTreeMap<u64, Player>,
    host_id: Option<u64>,
    projectiles: Projectiles,
    tick: u64,
    time_us: u64,
    tank_template: Option<crate::tank::Template>,
    tank: Option<crate::tank::Session>,
    tank_generation: u64,
    target: Option<Target>,
    target_template: Option<crate::tank::Template>,
    /// Physical body of the target, alive with the controlled generation.
    target_tank: Option<crate::tank::Session>,
    /// Damaging contact of the two hulls.
    ramming: crate::ram::Episode,
    /// Collision pose, armour and health of the controlled tank.
    own: Option<Target>,
    /// Target crew; it starts once the controlled gun is configured.
    opponent: Option<Opponent>,
    /// Ways of the target crew over this map.
    navigation: Option<std::sync::Arc<crate::navigation::Graph>>,
    /// The controlled tank and the target, known once the gun is configured.
    vision: Option<[crate::spotting::Definition; 2]>,
    still: [crate::spotting::Stillness; 2],
    loader: crate::loader::Perks,
    target_contact: crate::spotting::Contact,
    own_contact: crate::spotting::Contact,
    random: crate::dispersion::Random,
    /// Capture circles of this map, if its navigation graph has them.
    bases: Option<crate::capture::Bases>,
    battle_us: u64,
    /// When time runs out; the battle starts with the controlled gun.
    ends_us: Option<u64>,
    /// How the battle of this generation ended; nothing moves afterwards.
    result: Option<Outcome>,
}

/// A finished battle as the working server announces it.
#[derive(Clone, Copy, Debug, serde::Serialize)]
struct Outcome {
    winner: u8,
    reason: &'static str,
    base_team: u8,
}

impl Room {
    pub fn new(
        world: World,
        environment: Option<Environment>,
        vehicles: Option<Catalogue>,
        physics: Option<Parameters>,
        vehicle_geometry: Option<GeometryCatalogue>,
    ) -> Result<Self, &'static str> {
        let scene = CollisionScene::new(world, environment)?;
        Ok(Self {
            scene,
            vehicles,
            physics,
            vehicle_geometry,
            players: BTreeMap::new(),
            host_id: None,
            projectiles: Projectiles::default(),
            tick: 0,
            time_us: 0,
            tank_template: None,
            tank: None,
            tank_generation: 0,
            target: None,
            target_template: None,
            target_tank: None,
            ramming: Default::default(),
            own: None,
            opponent: None,
            navigation: None,
            vision: None,
            still: Default::default(),
            loader: Default::default(),
            target_contact: Default::default(),
            own_contact: Default::default(),
            random: crate::dispersion::Random::default(),
            bases: None,
            battle_us: BATTLE_SECONDS * 1_000_000,
            ends_us: None,
            result: None,
        })
    }

    pub fn with_battle_seconds(mut self, seconds: u64) -> Result<Self, &'static str> {
        if !BATTLE_SECONDS_RANGE.contains(&seconds) {
            return Err("battle length must be 60..14400 seconds");
        }
        self.battle_us = seconds * 1_000_000;
        Ok(self)
    }

    pub fn with_destructibles(
        mut self,
        value: crate::destructibles::Destructibles,
    ) -> Result<Self, &'static str> {
        self.scene = self.scene.with_destructibles(value)?;
        Ok(self)
    }

    pub fn with_foliage(mut self, value: crate::spotting::Foliage) -> Result<Self, &'static str> {
        self.scene = self.scene.with_foliage(value)?;
        Ok(self)
    }

    pub fn with_navigation(
        mut self,
        graph: crate::navigation::Graph,
    ) -> Result<Self, &'static str> {
        let world = self.scene.world().identity();
        if world.is_none_or(|identity| identity.map != graph.map()) {
            return Err("navigation graph belongs to another map");
        }
        self.bases = graph.objectives().map(crate::capture::Bases::new);
        self.navigation = Some(std::sync::Arc::new(graph));
        Ok(self)
    }

    pub fn with_tank(mut self, template: crate::tank::Template) -> Result<Self, &'static str> {
        if self.scene.environment().is_none()
            || self.scene.world().identity() != Some(&template.map_identity)
        {
            return Err("tank profile requires the matching collision/environment map");
        }
        self.tank_template = Some(template);
        Ok(self)
    }

    /// Add one physical damageable vehicle. Its hull box also describes the
    /// controlled tank, so both must mount the same selected vehicle.
    pub fn with_target(
        mut self,
        target: Target,
        template: crate::tank::Template,
    ) -> Result<Self, &'static str> {
        let Some(own) = &self.tank_template else {
            return Err("target requires a tank profile");
        };
        if self.scene.world().identity() != Some(target.map_identity())
            || &template.map_identity != target.map_identity()
        {
            return Err("target requires a tank profile on the same map");
        }
        if &own.selection != target.selection() || &template.selection != target.selection() {
            return Err("target and tank profile select different vehicles");
        }
        if let Some(crate::opponent::Orders::Advance(advance)) = &target.orders {
            let graph = self.navigation.as_ref();
            let graph = graph.ok_or("target lane requires a navigation graph")?;
            graph
                .lane(advance.team, &advance.lane)
                .ok_or("target lane is not in the navigation graph")?;
        }
        self.target = Some(target);
        self.target_template = Some(template);
        Ok(self)
    }

    fn target_snapshot(&self) -> Option<Value> {
        self.target.as_ref().map(|target| {
            let mut value = target.snapshot();
            value["spotted"] = json!(self.target_contact.known(self.seconds()));
            value["motion"] = json!(self.target_tank.as_ref().map(|tank| tank.motion()));
            value
        })
    }

    fn seconds(&self) -> f64 {
        self.time_us as f64 / 1e6
    }

    fn crew_team(&self) -> u8 {
        let orders = self.target.as_ref().and_then(|v| v.orders.as_ref());
        Opponent::team(orders)
    }

    fn bases_snapshot(&self) -> Option<Value> {
        self.bases.as_ref().map(|bases| {
            let [first, second] = bases.status();
            json!({"1":first, "2":second})
        })
    }

    fn vehicle_snapshot(&self) -> Option<Value> {
        self.tank.as_ref().map(|tank| {
            let mut value = tank.snapshot();
            value["condition"] = json!(self.own.as_ref().map(Target::condition));
            value["sight"] = json!(self.vision.as_ref().map(|[own, _]| {
                let still = self.still[0].seconds(self.seconds());
                let [stereoscope, net] = own.still_devices(still);
                json!({"view_range":self.sight(own, still, self.own.as_ref()).view_range,
                    "stereoscope":stereoscope, "net":net})
            }));
            value
        })
    }

    fn sight(
        &self,
        vehicle: &crate::spotting::Definition,
        still: f64,
        condition: Option<&Target>,
    ) -> crate::spotting::Sight {
        vehicle.sight(
            still,
            condition.map_or(1., |v| v.factors().vision),
            |name| condition.is_some_and(|v| v.critical().is_out(name)),
        )
    }

    #[allow(clippy::too_many_arguments)]
    fn configure_gun(
        &mut self,
        id: u64,
        generation: u64,
        selection: &Selection,
        definition: &crate::gun::Definition,
        gunnery: Option<&crate::gunnery::Gunnery>,
        spotting: [Option<&crate::spotting::Definition>; 2],
        equipment: [&[crate::equipment::Kit]; 2],
        profile: Option<&crate::tactics::Profile>,
        loader: &crate::loader::Perks,
        crew_reload_us: Option<u64>,
        [mobility, crew_mobility]: [&crate::mobility::Mobility; 2],
        repair: &crate::critical::Repair,
        level_increase: f64,
        stun_resistance: [f64; 2],
    ) -> Result<(), &'static str> {
        let [own_kits, crew_kits] = equipment.map(crate::equipment::Equipment::new);
        let (own_kits, crew_kits) = (own_kits?, crew_kits?);
        loader.validate()?;
        mobility.validate()?;
        crew_mobility.validate()?;
        repair.validate()?;
        if !(0. ..=100.).contains(&level_increase) {
            return Err("invalid_level_increase");
        }
        if !crate::equipment::valid_resistance(stun_resistance) {
            return Err("invalid_stun_resistance");
        }
        let crew_gun = crate::gun::Definition {
            reload_us: crew_reload_us.unwrap_or(definition.reload_us),
            ..definition.clone()
        };
        crew_gun.build()?;
        let tank = self.tank.as_mut().ok_or("tank_not_spawned")?;
        let [own_spotting, crew_spotting] = spotting;
        for vehicle in spotting.into_iter().flatten() {
            vehicle.validate()?;
        }
        if self.target.is_some() && own_spotting.is_none() {
            return Err("target_spotting_required");
        }
        let orders = self.target.as_ref().and_then(|v| v.orders.clone());
        let crew = match (orders, &mut self.target_tank) {
            (Some(orders), Some(body)) => {
                let gunnery = gunnery.ok_or("target_gunnery_required")?;
                let random = &mut self.random;
                let opponent = Opponent::new(
                    orders,
                    gunnery.clone(),
                    profile.cloned(),
                    self.navigation.clone(),
                    crate::target::TARGET_ID,
                    random,
                )?;
                Some((opponent, body))
            }
            _ => None,
        };
        tank.configure_gun(id, generation, selection, definition)?;
        tank.crew_mobility(mobility);
        if let Some((opponent, body)) = crew {
            body.configure_gun(body.owner, generation, selection, &crew_gun)?;
            body.crew_mobility(crew_mobility);
            self.opponent = Some(opponent);
            if let Some(target) = &mut self.target {
                target.equip(crew_kits);
            }
        }
        if let Some(own) = &mut self.own {
            own.equip(own_kits);
            own.repair_with(repair.clone());
            own.raise_crew(level_increase);
            own.resist_stun(stun_resistance);
        }
        self.vision = own_spotting.map(|own| [own, crew_spotting.unwrap_or(own)].map(Clone::clone));
        self.loader = loader.clone();
        self.ends_us.get_or_insert(self.time_us + self.battle_us);
        Ok(())
    }

    pub fn command(&mut self, id: u64, peer: &Peer, command: Command) {
        if let Command::Hello {
            protocol,
            client_build,
            name,
        } = command
        {
            if self.players.contains_key(&id) {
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
            } else if self.players.len() >= MAX_PLAYERS {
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
            // The first player drives the tank which the target's crew fights.
            let first = 3 - self.crew_team();
            let team1 = self.players.values().filter(|p| p.team == 1).count();
            let team2 = self.players.len() - team1;
            let team = match team1.cmp(&team2) {
                std::cmp::Ordering::Less => 1,
                std::cmp::Ordering::Equal => first,
                std::cmp::Ordering::Greater => 2,
            };
            self.players.insert(
                id,
                Player {
                    peer: peer.clone(),
                    name: name.trim().into(),
                    team,
                    latest_request: 0,
                    history: VecDeque::new(),
                    commands_this_tick: 0,
                },
            );
            if self.host_id.is_none() {
                self.host_id = Some(id);
            }
            let mut capabilities =
                vec!["room_v1", "static_collision_query_v1", "ballistic_query_v2"];
            if self.tank_template.is_some() {
                capabilities.push("tank_control_v2");
                capabilities.push("tank_aim_v1");
                capabilities.push("tank_gun_v15");
                if self.target.is_some() {
                    capabilities.push("tank_target_v8");
                }
                if self.bases.is_some() {
                    capabilities.push("base_capture_v1");
                }
                if self.scene.destructibles().is_some() {
                    capabilities.push("destructibles_v1");
                }
            }
            if self.scene.environment().is_some() {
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
                        if self.scene.environment().is_some() {
                            capabilities.push("chassis_probe_query_v1");
                        }
                    }
                }
            }
            peer.send(
                json!({"type":"welcome", "protocol":PROTOCOL_VERSION, "client_build":CLIENT_BUILD,
                "player_id":id, "simulation":"rust", "gameplay_ready":false,
                "capabilities":capabilities,
                "map_identity":self.scene.world().identity(),
                "collision_scope":self.scene.scope(),
                "collision_triangles":self.scene.world().triangle_count()}),
            );
            if self.tank.is_some() {
                peer.send(
                    json!({"type":"tank_spawn","vehicle":self.vehicle_snapshot(),
                    "target":self.target_snapshot(),
                    "battle_seconds":self.battle_us / 1_000_000}),
                );
                let generation = self.tank.as_ref().map(|tank| tank.generation);
                for items in self.scene.broken().chunks(BROKEN_BATCH) {
                    peer.send(broken_message(generation, items));
                }
            }
            self.broadcast(self.lobby());
            return;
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
        player.commands_this_tick += 1;
        if player.commands_this_tick > 8 {
            peer.send(error(request_id, "rate_limit"));
            return;
        }
        let mut publish_lobby = false;
        let mut leave = false;
        let response = match &command {
            Command::TankGun {
                generation,
                selection,
                definition,
                gunnery,
                spotting,
                equipment,
                crew_equipment,
                crew_profile,
                loader,
                crew_reload_us,
                crew_spotting,
                mobility,
                crew_mobility,
                repair,
                level_increase,
                stun_resistance,
                ..
            } => {
                match self.configure_gun(
                    id,
                    *generation,
                    selection,
                    definition,
                    gunnery.as_deref(),
                    [spotting.as_deref(), crew_spotting.as_deref()],
                    [equipment, crew_equipment],
                    crew_profile.as_deref(),
                    loader,
                    *crew_reload_us,
                    [mobility, crew_mobility],
                    repair,
                    *level_increase,
                    *stun_resistance,
                ) {
                    Ok(()) => gun_reply(request_id, self.tank.as_ref().unwrap()),
                    Err(code) => error(request_id, code),
                }
            }
            Command::TankGunSetting {
                generation,
                setting,
                ..
            } => match self.gun_setting(id, *generation, *setting) {
                Ok(instant) => {
                    let mut reply = gun_reply(request_id, self.tank.as_ref().unwrap());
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
            } => match self.use_equipment(id, *generation, *kit, *selected, *active) {
                Ok(()) => json!({"type":"reply","request_id":request_id,"ok":true}),
                Err(code) => error(request_id, code),
            },
            Command::TankFire {
                generation,
                selected,
                trigger,
                ..
            } => {
                let capacity = self
                    .projectiles
                    .snapshot()
                    .iter()
                    .filter(|p| p.owner_id == id)
                    .count();
                if self.result.is_some() {
                    error(request_id, "battle_finished")
                } else if capacity >= MAX_PLAYER_PROJECTILES {
                    error(request_id, "player_projectile_capacity")
                } else {
                    match self
                        .tank
                        .as_mut()
                        .ok_or("tank_not_spawned")
                        .and_then(|tank| {
                            tank.fire(
                                id,
                                *generation,
                                request_id,
                                *selected,
                                *trigger,
                                self.random.sample(),
                                &mut self.projectiles,
                            )
                        }) {
                        Ok(shot) => {
                            self.own_contact.fired(self.seconds());
                            self.publish_shot(*generation, &shot);
                            json!({"type":"reply","request_id":request_id,"ok":true,
                                "projectile_id":shot.flight.id,"shell_id":shot.shell_id,
                                "gun_state":self.tank.as_ref().and_then(|tank| tank.gun_state())})
                        }
                        Err(code) => error(request_id, code),
                    }
                }
            }
            Command::TakeTank { build, .. } => {
                if self.host_id != Some(id) {
                    error(request_id, "host_required")
                } else if self.tank.is_some() {
                    error(request_id, "tank_already_owned")
                } else if let Some(template) = &self.tank_template {
                    let template = match build {
                        Some(build) => template.with_build(build),
                        None => Ok(template.clone()),
                    };
                    if let Err(code) = template {
                        error(request_id, code)
                    } else if let (Ok(template), Some(generation)) =
                        (template, self.tank_generation.checked_add(1))
                    {
                        let tank = template.start(id, generation);
                        self.tank_generation = generation;
                        self.scene.restore();
                        let pose = tank.pose();
                        self.tank = Some(tank);
                        self.opponent = None;
                        self.forget();
                        if let (Some(target), Some(template)) =
                            (&mut self.target, &self.target_template)
                        {
                            let body = template.start(0, generation);
                            target.reset();
                            target.place(body.pose());
                            let mut own = target.twin(OWN_ID, id);
                            own.place(pose);
                            own.lay([0.; 2]);
                            if let Some(build) = build {
                                own.reinforce(&build.health);
                            }
                            self.own = Some(own);
                            self.target_tank = Some(body);
                        }
                        self.broadcast(
                            json!({"type":"tank_spawn","vehicle":self.vehicle_snapshot(),
                            "target":self.target_snapshot(),
                            "battle_seconds":self.battle_us / 1_000_000}),
                        );
                        json!({"type":"reply","request_id":request_id,"ok":true,"generation":generation})
                    } else {
                        error(request_id, "tank_generation_exhausted")
                    }
                } else {
                    error(request_id, "tank_profile_not_loaded")
                }
            }
            Command::TankInput {
                generation,
                sequence,
                signals,
                engine_enabled,
                ..
            } => match self.tank.as_mut() {
                None => error(request_id, "tank_not_spawned"),
                Some(tank) => {
                    match tank.input(id, *generation, *sequence, *signals, *engine_enabled) {
                        Ok(()) => {
                            json!({"type":"reply","request_id":request_id,"ok":true,"input_sequence":sequence})
                        }
                        Err(code) => error(request_id, code),
                    }
                }
            },
            Command::TankAim {
                generation,
                sequence,
                gun_angles,
                trigger,
                ..
            } => match self.tank.as_mut() {
                None => error(request_id, "tank_not_spawned"),
                Some(tank) => match tank.aim(id, *generation, *sequence, *gun_angles) {
                    Ok(()) => {
                        if let Some(trigger) = trigger {
                            tank.follow_burst(*trigger);
                        }
                        json!({"type":"reply","request_id":request_id,"ok":true,"aim_sequence":sequence})
                    }
                    Err(code) => error(request_id, code),
                },
            },
            Command::ReleaseTank { generation, .. } => match &self.tank {
                None => error(request_id, "tank_not_spawned"),
                Some(tank) if tank.owner != id => error(request_id, "tank_not_owned"),
                Some(tank) if tank.generation != *generation => {
                    error(request_id, "stale_tank_generation")
                }
                Some(_) => {
                    self.remove_tank();
                    json!({"type":"reply","request_id":request_id,"ok":true})
                }
            },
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
                    match self.scene.world().raycast(*start, *end) {
                        Ok(hit) => {
                            json!({"type":"reply", "request_id":request_id, "ok":true, "hit":hit})
                        }
                        Err(message) => error(request_id, message),
                    }
                }
            }
            Command::EnvironmentQuery { x, z, .. } => match self.scene.environment() {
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
                        crate::support::probe(&self.scene, &geometry, parameters, **pose)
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
                if self.scene.environment().is_none() {
                    error(request_id, "environment_not_loaded")
                } else if start
                    .0
                    .iter()
                    .chain(end.0.iter())
                    .any(|v| v.abs() > 1_000_000.0)
                {
                    error(request_id, "query_out_of_bounds")
                } else {
                    match self.scene.raycast(*start, *end) {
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
                    match self.projectiles.launch(id, request_id, launch) {
                        Ok(flight) => {
                            self.broadcast(
                                json!({"type":"projectile_launch", "time_us":self.time_us,
                                "collision_scope":self.scene.scope(),"projectile":flight}),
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
        if self.players.remove(&id).is_none() {
            return;
        }
        if self.host_id == Some(id) {
            self.host_id = self.players.keys().next().copied();
        }
        if self.tank.as_ref().is_some_and(|tank| tank.owner == id) {
            self.remove_tank();
        }
        // Admitted projectiles continue after the owner disconnects.
        self.broadcast(self.lobby());
    }

    pub fn tick(&mut self) {
        self.tick += 1;
        // Rational 30 Hz clock: no accumulating 33333-us truncation.
        let new_time = (self.tick as u128 * 1_000_000 / crate::TICK_HZ as u128) as u64;
        let dt_us = new_time - self.time_us;
        self.time_us = new_time;
        for player in self.players.values_mut() {
            player.commands_this_tick = 0;
        }
        if self.result.is_none() {
            self.simulate(dt_us);
        } else {
            // Both tanks roll to a stop; nobody fights, burns or captures on.
            self.drive(dt_us);
            self.publish_broken();
            self.scene.advance_foliage(dt_us as f64 / 1e6);
        }
        if self.tick % 2 == 0 {
            let snapshot = json!({"type":"snapshot", "server_tick":self.tick, "time_us":self.time_us,
                "projectiles":self.projectiles.snapshot(),"vehicle":self.vehicle_snapshot(),
                "target":self.target_snapshot(), "bases":self.bases_snapshot()});
            for player in self.players.values() {
                player.peer.snapshot(snapshot.clone());
            }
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

    /// Move both machines and return the contacts which hurt.
    fn drive(&mut self, dt_us: u64) -> Vec<crate::ram::Ram> {
        let fights = self.result.is_none();
        let mut faults = [None, None];
        let mut rams = Vec::new();
        if let Some(tank) = &mut self.tank {
            let generation = tank.generation;
            let reasons = match (&mut self.target_tank, &mut self.target, &mut self.own) {
                (Some(body), Some(target), Some(own)) => {
                    let shape = target.shape();
                    let reasons = crate::tank::advance_pair(
                        [tank, body],
                        [shape, shape],
                        &mut self.scene,
                        dt_us,
                        |touch| {
                            if fights {
                                rams.extend(self.ramming.observe(touch, [own, target]));
                            }
                        },
                    );
                    target.place(body.pose());
                    reasons
                }
                _ => [tank.advance(&mut self.scene, dt_us), None],
            };
            faults = reasons.map(|reason| reason.map(|reason| (generation, reason)));
        }
        for (kind, fault) in ["tank_fault", "target_fault"].into_iter().zip(faults) {
            if let Some((generation, reason)) = fault {
                self.broadcast(json!({"type":kind,"generation":generation,"reason":reason}));
            }
        }
        rams
    }

    /// One tick of a running battle.
    fn simulate(&mut self, dt_us: u64) {
        self.recover(dt_us);
        let rams = self.drive(dt_us);
        self.publish_broken();
        for ram in rams {
            for loss in ram.vehicles.iter().filter(|loss| loss.damage > 0) {
                self.interrupt_capture(loss.vehicle_id);
            }
            let generation = self.tank.as_ref().map(|tank| tank.generation);
            self.broadcast(json!({"type":"vehicle_ram", "server_tick":self.tick,
                "generation":generation, "ram":ram}));
        }
        self.disable_wrecks();
        self.scene.advance_foliage(dt_us as f64 / 1e6);
        self.advance_spotting();
        self.continue_burst();
        self.advance_opponent(dt_us as f64 / 1e6);
        let mut vehicles: Vec<_> = self
            .target
            .as_mut()
            .into_iter()
            .chain(self.own.as_mut())
            .collect();
        let events = self
            .projectiles
            .advance_against(dt_us, &mut self.scene, &mut vehicles);
        self.publish_broken();
        for event in &events {
            let impact = match event {
                Event::Ricochet(ricochet) => Some(&ricochet.impact),
                Event::Terminal(terminal) => terminal.impact.as_ref(),
            };
            self.report_wound(impact);
        }
        for event in events {
            self.broadcast(match event {
                Event::Ricochet(ricochet) => json!({"type":"projectile_ricochet",
                    "server_tick":self.tick, "ricochet":ricochet}),
                Event::Terminal(terminal) => json!({"type":"projectile_terminal",
                    "server_tick":self.tick, "terminal":terminal}),
            });
        }
        self.disable_wrecks();
        self.impair();
        self.end_by_time_or_elimination();
        self.advance_capture();
    }

    /// The working server's order: lost teams, then the clock, then a capture.
    fn end_by_time_or_elimination(&mut self) {
        let Some(ends_us) = self.ends_us else {
            return;
        };
        if let (Some(own), Some(target)) = (&self.own, &self.target) {
            let (crew, player) = (self.crew_team(), 3 - self.crew_team());
            let winner = match (own.alive(), target.alive()) {
                (true, true) => None,
                (true, false) => Some(player),
                (false, true) => Some(crew),
                (false, false) => Some(0),
            };
            if let Some(winner) = winner {
                return self.finish(winner, "team_eliminated", 0);
            }
        }
        if self.time_us >= ends_us {
            self.finish(0, "battle_timeout", 0);
        }
    }

    /// Nobody fights on and every shell in the air gets its terminal.
    fn finish(&mut self, winner: u8, reason: &'static str, base_team: u8) {
        let outcome = Outcome {
            winner,
            reason,
            base_team,
        };
        self.result = Some(outcome);
        for body in [&mut self.tank, &mut self.target_tank]
            .into_iter()
            .flatten()
        {
            body.disable();
        }
        for terminal in self.projectiles.cancel("battle_finished") {
            self.broadcast(json!({"type":"projectile_terminal",
                "server_tick":self.tick, "terminal":terminal}));
        }
        let generation = self.tank.as_ref().map(|tank| tank.generation);
        self.broadcast(json!({"type":"battle_result", "server_tick":self.tick,
            "generation":generation, "result":outcome}));
    }

    /// The battle, and with it every capture, starts with the controlled gun.
    fn advance_capture(&mut self) {
        if self.result.is_some() || self.tick % u64::from(crate::TICK_HZ) != 0 {
            return;
        }
        let crew_team = self.crew_team();
        let (Some(bases), Some(tank)) = (&mut self.bases, &self.tank) else {
            return;
        };
        if tank.gun_state().is_none() {
            return;
        }
        let mut vehicles = Vec::new();
        if self.own.as_ref().is_none_or(Target::alive) {
            vehicles.push(crate::capture::Vehicle {
                id: OWN_ID,
                team: 3 - crew_team,
                position: tank.pose().position,
            });
        }
        if let (Some(target), Some(body)) = (&self.target, &self.target_tank) {
            if target.alive() {
                vehicles.push(crate::capture::Vehicle {
                    id: target.id,
                    team: crew_team,
                    position: body.pose().position,
                });
            }
        }
        if let Some(base_team) = bases.second(&vehicles) {
            self.finish(3 - base_team, "base captured", base_team);
        }
    }

    /// Damage to a vehicle costs it what it had captured.
    fn interrupt_capture(&mut self, vehicle: u32) {
        if let Some(bases) = &mut self.bases {
            bases.hurt(vehicle);
        }
    }

    /// A crew reacts to hostile rounds which took health.
    fn report_wound(&mut self, impact: Option<&crate::target::Impact>) {
        if let Some(impact) = impact.filter(|i| i.damage > 0 || !i.critical.is_empty()) {
            self.interrupt_capture(impact.vehicle_id);
        }
        let (Some(impact), Some(target), Some(crew)) = (impact, &self.target, &mut self.opponent)
        else {
            return;
        };
        if impact.vehicle_id == target.id && impact.damage > 0 {
            let share = f64::from(impact.damage) / f64::from(target.max_health());
            crew.wounded(share, &mut self.random);
        }
    }

    /// Clients must remove an object before they see what happens behind it.
    fn publish_broken(&mut self) {
        let generation = self.tank.as_ref().map(|tank| tank.generation);
        let items = self.scene.newly_broken();
        if !items.is_empty() {
            let message = broken_message(generation, items);
            self.broadcast(message);
        }
    }

    /// Fires burn and crews repair before anything else happens this tick.
    fn recover(&mut self, elapsed_us: u64) {
        let Some(generation) = self.tank.as_ref().map(|tank| tank.generation) else {
            return;
        };
        let results: Vec<_> = [&mut self.own, &mut self.target]
            .into_iter()
            .flatten()
            .flat_map(|vehicle| vehicle.recover(elapsed_us))
            .collect();
        for aftermath in results {
            if aftermath.damage > 0 {
                self.interrupt_capture(aftermath.vehicle_id);
            }
            self.publish_aftermath(generation, aftermath);
        }
    }

    /// Loaders roll their intuition for each shell which is changed now.
    fn gun_setting(
        &mut self,
        player: u64,
        generation: u64,
        setting: crate::gun::Setting,
    ) -> Result<bool, &'static str> {
        let tank = self.tank.as_mut().ok_or("tank_not_spawned")?;
        let own = &self.own;
        let intuition = matches!(setting, crate::gun::Setting::CurrentShell { .. })
            && self.loader.intuition(
                |name| own.as_ref().is_some_and(|v| v.critical().is_out(name)),
                || self.random.uniform(),
            );
        tank.gun_setting(player, generation, setting, intuition)
    }

    fn publish_aftermath(&self, generation: u64, aftermath: crate::target::Aftermath) {
        self.broadcast(json!({"type":"vehicle_critical", "server_tick":self.tick,
            "generation":generation, "aftermath":aftermath}));
    }

    fn use_equipment(
        &mut self,
        player: u64,
        generation: u64,
        id: u32,
        selected: Option<crate::critical::Extra>,
        active: Option<bool>,
    ) -> Result<(), &'static str> {
        if self.result.is_some() {
            return Err("battle_finished");
        }
        match &self.tank {
            None => return Err("tank_not_spawned"),
            Some(tank) if tank.owner != player => return Err("tank_not_owned"),
            Some(tank) if tank.generation != generation => return Err("stale_tank_generation"),
            Some(_) => {}
        }
        let own = self.own.as_mut().ok_or("equipment_not_mounted")?;
        let aftermath = own.use_equipment(id, selected, active)?;
        self.publish_aftermath(generation, aftermath);
        Ok(())
    }

    /// Module and crew losses act on both drives and guns from the next step.
    fn impair(&mut self) {
        if let (Some(target), Some(body)) = (&self.target, &mut self.target_tank) {
            body.impair(target.critical(), &target.factors());
        }
        if let (Some(own), Some(tank)) = (&self.own, &mut self.tank) {
            let mut factors = own.factors();
            factors.mobility *= own.engine_power();
            factors.reload *= self
                .loader
                .reload_factor(|name| own.critical().is_out(name), own.health_share());
            tank.impair(own.critical(), &factors);
        }
    }

    fn disable_wrecks(&mut self) {
        for (vehicle, body) in [
            (&self.target, &mut self.target_tank),
            (&self.own, &mut self.tank),
        ] {
            if let (Some(vehicle), Some(body)) = (vehicle, body) {
                if !vehicle.alive() {
                    body.disable();
                }
            }
        }
    }

    fn forget(&mut self) {
        self.vision = None;
        self.still = Default::default();
        self.loader = Default::default();
        self.target_contact = Default::default();
        self.own_contact = Default::default();
    }

    /// Each crew looks for the other vehicle at the source's two samples a second.
    fn advance_spotting(&mut self) {
        let now = self.seconds();
        for (still, body) in self.still.iter_mut().zip([&self.tank, &self.target_tank]) {
            if let Some(body) = body {
                still.observe(now, body.motion_rates()[0]);
            }
        }
        let (Some([own_vision, crew_vision]), Some(tank), Some(body), Some(own), Some(target)) = (
            &self.vision,
            &self.tank,
            &self.target_tank,
            &self.own,
            &self.target,
        ) else {
            return;
        };
        if !own.alive() || !target.alive() {
            return;
        }
        let scene = &self.scene;
        let sights = [
            self.sight(own_vision, self.still[0].seconds(now), Some(own)),
            self.sight(crew_vision, self.still[1].seconds(now), Some(target)),
        ];
        let look = |observer: &crate::tank::Session, from: usize, seen: &crate::tank::Session| {
            let (view, hidden) = (sights[from], sights[1 - from]);
            let (eye, position) = (observer.pose().position, seen.pose().position);
            let speed = seen.motion_rates()[0];
            move |fired| {
                let seen = crate::spotting::Seen {
                    position,
                    speed,
                    fired,
                };
                crate::spotting::detects(scene, (&view, eye), (&hidden, seen))
            }
        };
        self.target_contact.observe(now, look(tank, 0, body));
        self.own_contact.observe(now, look(body, 1, tank));
    }

    fn advance_opponent(&mut self, seconds: f64) {
        let team = self.crew_team();
        let invades = self.bases.as_ref().is_some_and(|bases| bases.invaded(team));
        let (Some(tank), Some(own)) = (&self.tank, &mut self.own) else {
            return;
        };
        let spotted = self.own_contact.known(self.time_us as f64 / 1e6);
        own.place(tank.pose());
        if let Some(angles) = tank.gun_angles() {
            own.lay(angles);
        }
        let (Some(opponent), Some(body), Some(target)) =
            (&mut self.opponent, &mut self.target_tank, &mut self.target)
        else {
            return;
        };
        let shots = opponent.advance(
            seconds,
            body,
            target,
            Enemy {
                vehicle: own,
                velocity: tank.velocity(),
                spotted,
                invades,
            },
            &self.scene,
            &mut self.random,
            &mut self.projectiles,
        );
        let generation = body.generation;
        for shot in shots {
            self.target_contact.fired(self.seconds());
            self.publish_shot(generation, &shot);
        }
    }

    /// Launch the player's burst rounds which this tick owes.
    fn continue_burst(&mut self) {
        while let Some((generation, shot)) = self.tank.as_mut().and_then(|tank| {
            let shot = tank.continue_burst(&mut self.random, &mut self.projectiles)?;
            Some((tank.generation, shot))
        }) {
            self.own_contact.fired(self.seconds());
            self.publish_shot(generation, &shot);
        }
    }

    fn publish_shot(&self, generation: u64, shot: &crate::gun::Shot) {
        self.broadcast(json!({"type":"projectile_launch","time_us":self.time_us,
            "generation":generation,"shell_id":shot.shell_id,
            "burst_index":shot.burst_index,"burst_count":shot.burst_count,
            "collision_scope":self.scene.scope(),"projectile":shot.flight}));
    }

    fn remove_tank(&mut self) {
        self.target_tank = None;
        self.ramming = Default::default();
        self.own = None;
        self.opponent = None;
        self.ends_us = None;
        self.result = None;
        if let Some(bases) = &mut self.bases {
            bases.reset();
        }
        self.forget();
        if let Some(tank) = self.tank.take() {
            self.broadcast(json!({"type":"tank_removed","generation":tank.generation}));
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

fn broken_message(generation: Option<u64>, items: &[crate::destructibles::Broken]) -> Value {
    json!({"type":"destructibles_broken", "generation":generation, "items":items})
}

fn gun_reply(request_id: u64, tank: &crate::tank::Session) -> Value {
    json!({"type":"reply", "request_id":request_id, "ok":true, "gun_state":tank.gun_state()})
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

#[cfg(test)]
#[path = "room_tests.rs"]
mod battle_tests;
