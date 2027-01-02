//! One battle of a room: a roster of vehicles which drive, see, fight and
//! capture together. Players steer some of them and server crews the others.
//!
//! The battle starts when every crew and every connected player has a gun. Its
//! messages wait in an outbox, because only the room knows who listens.
use crate::{
    capture::{self, Bases},
    collision::CollisionScene,
    dispersion::Random,
    driver::Obstacle,
    equipment::{Equipment, Kit, valid_resistance},
    geometry::Vec3,
    gun::{Setting, Shot, Trigger},
    gunnery::{Gunnery, Skill},
    hull_contact::Shape,
    navigation::Graph,
    opponent::{self, Around, Enemy, Opponent, Orders},
    perils::submerged,
    projectile::{Event, Projectiles, RoundIdentity},
    radio::{self, Call, Wish},
    ram::{Episode, Ram},
    siege, spotting,
    squad::{self, Class, Field, Hostile, Squad},
    tactics::{DECISION_SECONDS, Profile},
    tally::{Credit, Damage, Hit, Kill, Tally},
    tank::{Build, Session, Template},
    target::{Aftermath, Impact, Target},
    vehicle::Selection,
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{
    collections::{BTreeMap, BTreeSet},
    sync::Arc,
};

pub const MAX_VEHICLES: usize = 30;
/// `luckyDevil` of the client's achievement conditions.
const LUCKY_RADIUS: f64 = 10.99;
/// The lobby remembers no more radio calls.
const MAX_CALLS: usize = 128;
/// Broken objects in one message.
const BROKEN_BATCH: usize = 512;
/// The working server's battle length and its bounds.
const BATTLE_SECONDS: u64 = 900;
const BATTLE_SECONDS_RANGE: std::ops::RangeInclusive<u64> = 60..=14_400;
/// How long armed vehicles wait for players who are still loading.
const LOADING_US: u64 = 90_000_000;
/// Hulls farther away than this never meet within one decision.
const NEIGHBOUR_METRES: f64 = 40.;

const PASS_US: u64 = (DECISION_SECONDS * 1e6) as u64;
/// Enemies farther away than this neither threaten a crew nor are shot at.
const LINE_METRES: f64 = 560.;
/// Six crews a second look for cover. The old server asked a client for three.
const SURVEY_TICKS: u64 = 5;

/// Whether the crew can hit the enemy, and the enemy the crew.
#[derive(Clone, Copy, Debug, Default)]
struct Line {
    shoots: bool,
    threatened: bool,
}

/// What the client's mounted vehicle brings into the battle.
#[derive(Clone, Debug, Deserialize, Serialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Fit {
    pub selection: Selection,
    pub definition: crate::gun::Definition,
    /// Vision and camouflage; required wherever somebody can be seen.
    #[serde(default)]
    pub spotting: Option<spotting::Definition>,
    #[serde(default)]
    pub equipment: Vec<Kit>,
    /// Perks of the loaders.
    #[serde(default)]
    pub loader: crate::loader::Perks,
    /// Skills which act on single events.
    #[serde(default)]
    pub talents: crate::talent::Talents,
    /// Driving factors of devices and crew.
    #[serde(default)]
    pub mobility: crate::mobility::Mobility,
    /// Toolbox and repair skills.
    #[serde(default)]
    pub repair: crate::critical::Repair,
    /// Crew levels which devices, brotherhood and food add.
    #[serde(default)]
    pub level_increase: f64,
    /// What devices take off a stun: duration, strength.
    #[serde(default)]
    pub stun_resistance: [f64; 2],
    /// Yaw limits of a gun which its hull has to turn.
    #[serde(default)]
    pub yaw_limits: Option<[f64; 2]>,
    #[serde(default)]
    pub siege: Option<siege::Definition>,
    /// The client's class name; crews weigh their enemies by it.
    #[serde(default)]
    pub class_tag: String,
}

impl Fit {
    fn validate(&self) -> Result<Equipment, &'static str> {
        self.definition.build()?;
        self.loader.validate()?;
        self.talents.validate()?;
        self.mobility.validate()?;
        self.repair.validate()?;
        if let Some(spotting) = &self.spotting {
            spotting.validate()?;
        }
        if !(0. ..=100.).contains(&self.level_increase) {
            return Err("invalid_level_increase");
        }
        if !valid_resistance(self.stun_resistance) {
            return Err("invalid_stun_resistance");
        }
        if let Some([low, high]) = self.yaw_limits {
            if !low.is_finite() || !high.is_finite() || low > high {
                return Err("invalid_yaw_limits");
            }
        }
        if let Some(siege) = &self.siege {
            siege.validate()?;
        }
        Equipment::new(&self.equipment)
    }
}

/// One place of the roster before anybody takes it.
pub struct Entry {
    pub team: u8,
    /// Empty for a player, who brings a name.
    pub name: String,
    pub template: Template,
    /// Armour, health and modules. Without them it can only drive.
    pub vehicle: Option<Target>,
    /// Absent for a player and for a parked vehicle without a crew.
    pub orders: Option<Orders>,
    /// Of the crew; a player's own skill is his business.
    pub skill: Skill,
    pub player: bool,
}

struct Actor {
    id: u32,
    entry: Entry,
    /// Place of the crew's lane in the squad's list.
    lane: Option<usize>,
    /// The name of the player who drives it in this generation.
    name: String,
    body: Option<Session>,
    hull: Option<Target>,
    crew: Option<Opponent>,
    vision: Option<spotting::Definition>,
    still: spotting::Stillness,
    loader: crate::loader::Perks,
    class_tag: String,
    /// What the other team knows of this vehicle.
    contact: spotting::Contact,
    /// Enemies who saw it at the last look, or died while they report it.
    watchers: Vec<u32>,
    /// For how long this crew would report after its death, and until when it does.
    report: f64,
    reports_until: f64,
    /// Who set the last fire aboard; zero for nobody.
    igniter: u32,
}

/// A finished battle as the working server announces it.
#[derive(Clone, Copy, Debug, Serialize)]
pub struct Outcome {
    pub winner: u8,
    pub reason: &'static str,
    pub base_team: u8,
}

pub struct Battle {
    pub scene: CollisionScene,
    pub projectiles: Projectiles,
    actors: Vec<Actor>,
    squads: [Squad; 2],
    touching: BTreeSet<[usize; 2]>,
    /// Damaging contacts of hostile hulls, by their identities.
    rams: BTreeMap<[u32; 2], Episode>,
    random: Random,
    navigation: Option<Arc<Graph>>,
    /// Capture circles of this map, if its navigation graph has them.
    bases: Option<Bases>,
    generation: u64,
    running: bool,
    tick: u64,
    time_us: u64,
    battle_us: u64,
    /// When the first player was ready.
    armed_us: Option<u64>,
    /// Everybody waits this long after the last one got ready.
    countdown_us: u64,
    starts_us: Option<u64>,
    /// When time runs out; absent until the battle starts.
    ends_us: Option<u64>,
    /// Next pass of each team.
    decides_us: [u64; 2],
    /// Lines of fire between crews and the enemies they know, by both vehicles.
    lines: BTreeMap<[u32; 2], Line>,
    /// The crew which looked for cover last.
    surveyed: usize,
    result: Option<Outcome>,
    outbox: Vec<Value>,
    tally: Tally,
    /// What players ask of crews by radio, the last one last.
    calls: Vec<Call>,
}

fn side(team: u8) -> usize {
    usize::from(team - 1)
}

impl Actor {
    fn alive(&self) -> bool {
        self.body.is_some() && self.hull.as_ref().is_none_or(Target::alive)
    }

    fn armed(&self) -> bool {
        self.body
            .as_ref()
            .is_some_and(|body| body.gun_state().is_some())
    }

    fn owner(&self) -> Option<u64> {
        self.body.as_ref().map(|body| body.owner)
    }

    fn clear(&mut self) {
        (self.body, self.hull, self.crew, self.vision) = (None, None, None, None);
        self.still = Default::default();
        self.loader = Default::default();
        self.contact = Default::default();
        (self.watchers, self.report, self.reports_until) = (Vec::new(), 0., 0.);
        self.name = self.entry.name.clone();
        self.class_tag = String::new();
    }

    fn spawn(
        &mut self,
        owner: u64,
        generation: u64,
        build: Option<&Build>,
    ) -> Result<(), &'static str> {
        let template = match build {
            Some(build) => self.entry.template.with_build(build)?,
            None => self.entry.template.clone(),
        };
        self.clear();
        let body = template.start(owner, generation);
        self.hull = self.entry.vehicle.as_ref().map(|vehicle| {
            let mut hull = vehicle.twin(self.id, owner);
            hull.place(body.pose());
            if self.entry.player {
                hull.lay([0.; 2]);
            }
            if let Some(build) = build {
                hull.reinforce(&build.health);
            }
            hull
        });
        self.body = Some(body);
        Ok(())
    }

    fn arm(&mut self, owner: u64, generation: u64, fit: &Fit) -> Result<(), &'static str> {
        let equipment = fit.validate()?;
        if self.hull.is_some() && fit.spotting.is_none() {
            return Err("vehicle_spotting_required");
        }
        let body = self.body.as_mut().ok_or("tank_not_spawned")?;
        body.configure_gun(owner, generation, &fit.selection, &fit.definition)?;
        body.crew_mobility(&fit.mobility);
        body.mount_hull(fit.yaw_limits, fit.siege);
        if let Some(hull) = &mut self.hull {
            hull.equip(equipment);
            hull.repair_with(fit.repair.clone());
            hull.raise_crew(fit.level_increase);
            hull.trust(fit.talents.clone());
            hull.resist_stun(fit.stun_resistance);
        }
        self.vision = fit.spotting.clone();
        self.loader = fit.loader.clone();
        self.class_tag = fit.class_tag.clone();
        Ok(())
    }

    /// What this vehicle sees and hides with its present crew and devices.
    fn sight(&self, now: f64) -> Option<spotting::Sight> {
        let hull = self.hull.as_ref();
        Some(self.vision.as_ref()?.sight(
            self.still.seconds(now),
            hull.map_or(1., |v| v.factors().vision),
            |name| hull.is_some_and(|v| v.critical().is_out(name)),
        ))
    }

    fn obstacle(&self) -> Option<Obstacle> {
        let body = self.body.as_ref()?;
        let pose = body.pose();
        Some(Obstacle {
            position: pose.position,
            yaw: pose.yaw,
            half: body.half_extents(),
        })
    }
}

fn wrecks(actors: &[Actor]) -> Vec<&Target> {
    let hulls = actors.iter().filter_map(|actor| actor.hull.as_ref());
    hulls.filter(|hull| !hull.alive()).collect()
}

impl Battle {
    pub fn new(scene: CollisionScene) -> Self {
        Self {
            scene,
            projectiles: Projectiles::default(),
            actors: Vec::new(),
            squads: Default::default(),
            touching: BTreeSet::new(),
            rams: BTreeMap::new(),
            random: Random::default(),
            navigation: None,
            bases: None,
            generation: 0,
            running: false,
            tick: 0,
            time_us: 0,
            battle_us: BATTLE_SECONDS * 1_000_000,
            armed_us: None,
            countdown_us: 0,
            starts_us: None,
            ends_us: None,
            decides_us: [0; 2],
            lines: BTreeMap::new(),
            surveyed: 0,
            result: None,
            outbox: Vec::new(),
            tally: Tally::default(),
            calls: Vec::new(),
        }
    }

    pub fn last(&mut self, seconds: u64) -> Result<(), &'static str> {
        if !BATTLE_SECONDS_RANGE.contains(&seconds) {
            return Err("battle length must be 60..14400 seconds");
        }
        self.battle_us = seconds * 1_000_000;
        Ok(())
    }

    /// Hold all vehicles until this many seconds after everybody is ready.
    pub fn count_down(&mut self, seconds: u64) -> Result<(), &'static str> {
        if seconds > 60 {
            return Err("countdown must be 0..60 seconds");
        }
        self.countdown_us = seconds * 1_000_000;
        Ok(())
    }

    pub fn navigate(&mut self, graph: Graph) -> Result<(), &'static str> {
        let world = self.scene.world().identity();
        if world.is_none_or(|identity| identity.map != graph.map()) {
            return Err("navigation graph belongs to another map");
        }
        self.bases = graph.objectives().map(Bases::new);
        self.squads = [1, 2].map(|team| Squad::new(graph.lanes(team)));
        self.navigation = Some(Arc::new(graph));
        Ok(())
    }

    /// Add one place; identities follow the order of the roster.
    pub fn enlist(&mut self, entry: Entry) -> Result<u32, &'static str> {
        let world = self.scene.world().identity();
        if self.scene.environment().is_none() || world != Some(&entry.template.map_identity) {
            return Err("tank profile requires the matching collision/environment map");
        }
        if !(1..=2).contains(&entry.team) || self.actors.len() >= MAX_VEHICLES {
            return Err("a battle has two teams and at most 30 vehicles");
        }
        if let Some(vehicle) = &entry.vehicle {
            if world != Some(vehicle.map_identity()) {
                return Err("vehicle armour requires a tank profile on the same map");
            }
            if &entry.template.selection != vehicle.selection() {
                return Err("vehicle armour and tank profile select different vehicles");
            }
        } else if entry.orders.is_some() || !self.actors.is_empty() {
            return Err("a vehicle among others requires its armour");
        }
        let lane = match &entry.orders {
            Some(Orders::Advance(advance)) => {
                if self.navigation.is_none() {
                    return Err("a crew's lane requires a navigation graph");
                }
                let lanes = self.squads[side(entry.team)].lanes();
                let lane = advance.lane.as_ref();
                let index = lane.map(|name| lanes.iter().position(|lane| &lane.id == name));
                if lanes.is_empty() || index == Some(None) {
                    return Err("a crew's lane is not in the navigation graph");
                }
                index.flatten()
            }
            _ => None,
        };
        let id = self.actors.len() as u32 + 1;
        self.actors.push(Actor {
            id,
            lane,
            name: entry.name.clone(),
            entry,
            body: None,
            hull: None,
            crew: None,
            vision: None,
            still: Default::default(),
            loader: Default::default(),
            class_tag: String::new(),
            contact: Default::default(),
            watchers: Vec::new(),
            report: 0.,
            reports_until: 0.,
            igniter: 0,
        });
        Ok(id)
    }

    /// Places for players, by their teams.
    pub fn seats(&self) -> [usize; 2] {
        [1, 2].map(|team| {
            let seats = self.actors.iter().filter(|v| v.entry.player);
            seats.filter(|actor| actor.entry.team == team).count()
        })
    }

    /// The team of the first place for a player.
    pub fn first_team(&self) -> u8 {
        let seat = self.actors.iter().find(|actor| actor.entry.player);
        seat.map_or(1, |actor| actor.entry.team)
    }

    pub fn has_enemies(&self) -> bool {
        self.actors.len() > 1
    }

    pub fn has_bases(&self) -> bool {
        self.bases.is_some()
    }

    pub fn seconds(&self) -> f64 {
        self.time_us as f64 / 1e6
    }

    pub fn finished(&self) -> bool {
        self.result.is_some()
    }

    /// What every vehicle did so far, its health and how the battle stands.
    pub fn statistics(&self) -> Value {
        let health = self.actors.iter().filter_map(|actor| {
            let hull = actor.hull.as_ref()?;
            let health = if actor.alive() { hull.health() } else { 0 };
            Some((actor.id, json!([health, hull.max_health()])))
        });
        let now = self.seconds();
        let vehicles = self.actors.iter().filter_map(|actor| {
            let pose = actor.hull.as_ref()?.pose();
            let order = actor.crew.as_ref().and_then(|crew| crew.order());
            let mobile = actor.hull.as_ref()?.critical().mobile();
            let [x, _, z] = pose.position.0;
            Some((
                actor.id,
                json!({"x":x, "z":z, "yaw":pose.yaw, "mobile":mobile,
                "mode":order.map(|order| order.mode.name()),
                "spotted":actor.alive() && actor.contact.known(now)}),
            ))
        });
        let bases = self.navigation.as_ref().and_then(|v| v.objectives());
        json!({"statistics":self.tally.rows(), "battle":self.status(), "result":self.result,
            "health":health.collect::<BTreeMap<_, _>>(),
            "vehicles":vehicles.collect::<BTreeMap<_, _>>(),
            "capturers":self.bases.as_ref().map(Bases::attempts),
            "bases":bases.map(|bases| bases.map(|place| [place.0[0], place.0[2]]))})
    }

    /// The waiting room's present list of radio calls; an empty one ends them all.
    pub fn answer_calls(&mut self, calls: Vec<Call>) -> Result<(), &'static str> {
        if calls.len() > MAX_CALLS {
            return Err("too_many_calls");
        }
        for call in &calls {
            let of = |id: u32| self.actors.iter().find(|actor| actor.id == id);
            let team = of(call.issuer).ok_or("unknown_vehicle")?.entry.team;
            let crew = |id: &u32| of(*id).is_some_and(|v| !v.entry.player && v.entry.team == team);
            if !call.crews.iter().all(crew) {
                return Err("crew_not_called_by_its_team");
            }
        }
        self.calls = calls;
        Ok(())
    }

    /// Messages for everybody since the last call.
    pub fn take_messages(&mut self) -> Vec<Value> {
        std::mem::take(&mut self.outbox)
    }

    fn index_of(&self, player: u64) -> Option<usize> {
        self.actors
            .iter()
            .position(|actor| actor.owner() == Some(player))
    }

    /// The vehicle of one player, checked against the generation it names.
    fn seat(&mut self, player: u64, generation: u64) -> Result<&mut Actor, &'static str> {
        let index = self.index_of(player).ok_or(if self.running {
            "tank_not_owned"
        } else {
            "tank_not_spawned"
        })?;
        if generation != self.generation {
            return Err("stale_tank_generation");
        }
        Ok(&mut self.actors[index])
    }

    pub fn body(&self, player: u64) -> Option<&Session> {
        self.actors[self.index_of(player)?].body.as_ref()
    }

    /// Give a player the named place or the next free one. The first one starts a generation.
    pub fn take(
        &mut self,
        player: u64,
        team: u8,
        name: &str,
        build: Option<&Build>,
        vehicle: Option<u32>,
    ) -> Result<u64, &'static str> {
        if self.actors.is_empty() {
            return Err("tank_profile_not_loaded");
        }
        if self.index_of(player).is_some() {
            return Err("tank_already_owned");
        }
        if self.result.is_some() || (self.ends_us.is_some() && self.has_enemies()) {
            return Err("battle_in_progress");
        }
        let free = |actor: &Actor| actor.entry.player && actor.body.is_none();
        let places = &self.actors;
        let index = match vehicle {
            Some(id) => places.iter().position(|v| free(v) && v.id == id),
            None => places
                .iter()
                .position(|actor| free(actor) && actor.entry.team == team)
                .or_else(|| places.iter().position(free)),
        };
        let index = index.ok_or("tank_already_owned")?;
        if !self.running {
            // Nothing of a refused body may start a generation.
            if let Some(build) = build {
                self.actors[index].entry.template.with_build(build)?;
            }
            let next = self.generation.checked_add(1);
            self.generation = next.ok_or("tank_generation_exhausted")?;
            self.running = true;
            self.scene.restore();
            for actor in self.actors.iter_mut().filter(|v| !v.entry.player) {
                actor.spawn(opponent::owner(actor.id), self.generation, None)?;
            }
        }
        let actor = &mut self.actors[index];
        actor.spawn(player, self.generation, build)?;
        actor.name = name.into();
        self.touching.clear();
        Ok(self.generation)
    }

    /// The player leaves; with the last one the whole generation ends.
    pub fn release(&mut self, player: u64, generation: u64) -> Result<(), &'static str> {
        self.seat(player, generation)?.clear();
        self.touching.clear();
        let id = self.index_of(player);
        debug_assert!(id.is_none());
        self.outbox
            .push(json!({"type":"tank_removed","generation":generation,"owner_id":player}));
        if self
            .actors
            .iter()
            .any(|v| v.entry.player && v.body.is_some())
        {
            return Ok(());
        }
        self.actors.iter_mut().for_each(Actor::clear);
        self.rams.clear();
        self.tally = Tally::default();
        self.running = false;
        self.calls.clear();
        (self.armed_us, self.starts_us) = (None, None);
        (self.ends_us, self.result) = (None, None);
        if let Some(bases) = &mut self.bases {
            bases.reset();
        }
        if let Some(graph) = &self.navigation {
            self.squads = [1, 2].map(|team| Squad::new(graph.lanes(team)));
        }
        Ok(())
    }

    pub fn leave(&mut self, player: u64) {
        if self.index_of(player).is_some() {
            let released = self.release(player, self.generation);
            debug_assert!(released.is_ok());
        }
    }

    pub fn arm(&mut self, player: u64, generation: u64, fit: &Fit) -> Result<(), &'static str> {
        self.seat(player, generation)?
            .arm(player, generation, fit)?;
        self.armed_us.get_or_insert(self.time_us);
        Ok(())
    }

    /// Arm server crews of one vehicle. A player with a seat describes them,
    /// because only the exact client knows its guns; the first answer counts.
    pub fn arm_crews(
        &mut self,
        player: u64,
        generation: u64,
        ids: &[u32],
        fit: &Fit,
        gunnery: &Gunnery,
        profile: Option<&Profile>,
    ) -> Result<(), &'static str> {
        self.seat(player, generation)?;
        fit.validate()?;
        if ids
            .iter()
            .any(|id| !self.actors.iter().any(|v| v.id == *id && !v.entry.player))
        {
            return Err("unknown_crew_vehicle");
        }
        for actor in self.actors.iter_mut().filter(|v| ids.contains(&v.id)) {
            if actor.armed() {
                continue;
            }
            // A parked vehicle needs its eyes and its camouflage, but no crew.
            let crew = actor.entry.orders.clone().map(|orders| {
                Opponent::new(
                    actor.entry.team,
                    orders,
                    gunnery.clone(),
                    profile.cloned(),
                    self.navigation.clone(),
                    actor.id,
                    actor.entry.skill,
                    &mut self.random,
                )
            });
            let crew = crew.transpose()?;
            actor.arm(opponent::owner(actor.id), generation, fit)?;
            actor.crew = crew;
        }
        Ok(())
    }

    /// Whether everybody is ready, or the last loading player is too late.
    fn start(&mut self, players: usize) {
        let Some(armed_us) = self.armed_us.filter(|_| self.ends_us.is_none()) else {
            return;
        };
        let crews = |v: &Actor| !v.entry.player && !v.armed();
        let seats = self.actors.iter().filter(|v| v.entry.player);
        let armed = seats.clone().filter(|v| v.armed()).count();
        let late = self.time_us - armed_us >= LOADING_US;
        // A seat which is left during the countdown does not stop it.
        if self.starts_us.is_none()
            && (self.actors.iter().any(crews) || (armed < players.min(seats.count()) && !late))
        {
            return;
        }
        let starts_us = self
            .starts_us
            .get_or_insert(self.time_us + self.countdown_us);
        if self.time_us < *starts_us {
            return;
        }
        self.divide_lanes();
        self.ends_us = Some(self.time_us + self.battle_us);
        // The teams decide and the vehicles look at different ticks.
        self.decides_us = [self.time_us, self.time_us + PASS_US / 2];
        let (now, count) = (self.seconds(), self.actors.len() as f64);
        for (index, actor) in self.actors.iter_mut().enumerate() {
            let delay = spotting::SAMPLE_SECONDS * index as f64 / count;
            actor.contact = spotting::Contact::from(now + delay);
        }
        self.lines.clear();
    }

    /// Crews without an explicit lane share those of their team.
    fn divide_lanes(&mut self) {
        for team in [1, 2] {
            let waiting = |actor: &&mut Actor| {
                let orders = actor.entry.orders.as_ref();
                actor.entry.team == team
                    && matches!(orders, Some(Orders::Advance(advance)) if advance.lane.is_none())
            };
            let lanes = self.squads[side(team)].lanes();
            let mut crews: Vec<_> = self.actors.iter_mut().filter(waiting).collect();
            let members: Vec<_> = crews
                .iter()
                .filter_map(|actor| {
                    let (hull, body) = (actor.hull.as_ref()?, actor.body.as_ref()?);
                    Some(actor.crew.as_ref()?.member(hull, body, None))
                })
                .collect();
            for (actor, lane) in crews.iter_mut().zip(squad::distribute(lanes, &members)) {
                if let (Some(crew), Some(lane)) = (&mut actor.crew, lane) {
                    crew.assign(&lanes[lane].id);
                    actor.lane = Some(lane);
                }
            }
        }
    }

    pub fn status(&self) -> Value {
        let left = self
            .ends_us
            .map(|ends| ends.saturating_sub(self.time_us) as f64 / 1e6);
        let waits = self.starts_us.filter(|_| left.is_none());
        let countdown = waits.map(|starts| starts.saturating_sub(self.time_us) as f64 / 1e6);
        json!({"generation":self.generation, "started":left.is_some(), "seconds_left":left,
            "countdown":countdown})
    }

    /// Every vehicle as one team knows it.
    pub fn vehicles(&self, team: u8) -> Value {
        let now = self.seconds();
        let known = self.actors.iter().filter_map(|actor| {
            let mut value = actor.hull.as_ref()?.snapshot();
            let body = actor.body.as_ref()?;
            value["owner_id"] = json!(body.owner);
            value["team"] = json!(actor.entry.team);
            value["name"] = json!(actor.name);
            value["player"] = json!(actor.entry.player);
            let crew = actor.entry.orders.as_ref();
            value["crew_level"] = json!(crew.map(|_| actor.entry.skill.crew_level()));
            value["spotted"] = json!(actor.entry.team == team || actor.contact.known(now));
            value["motion"] = json!(body.motion());
            Some(value)
        });
        Value::Array(known.collect())
    }

    /// The vehicle which one player drives, with everything its HUD shows.
    pub fn own(&self, player: u64) -> Option<Value> {
        let actor = &self.actors[self.index_of(player)?];
        let mut value = actor.body.as_ref()?.snapshot();
        let now = self.seconds();
        value["id"] = json!(actor.id);
        value["team"] = json!(actor.entry.team);
        value["observed"] = json!(
            actor.alive()
                && (actor.watchers.iter()).any(|&id| self.actors[id as usize - 1].alive())
        );
        value["condition"] = json!(actor.hull.as_ref().map(Target::condition));
        value["sight"] = json!(actor.sight(now).map(|sight| {
            let vision = actor.vision.as_ref().unwrap();
            let [stereoscope, net] = vision.still_devices(actor.still.seconds(now));
            json!({"view_range":sight.view_range, "stereoscope":stereoscope, "net":net})
        }));
        Some(value)
    }

    pub fn team_of(&self, player: u64) -> Option<u8> {
        Some(self.actors[self.index_of(player)?].entry.team)
    }

    pub fn bases_snapshot(&self) -> Option<Value> {
        self.bases.as_ref().map(|bases| {
            let [first, second] = bases.status();
            json!({"1":first, "2":second})
        })
    }

    /// What one joining player has to remove from its map first.
    pub fn broken_messages(&self) -> Vec<Value> {
        let batches = self.scene.broken().chunks(BROKEN_BATCH);
        batches.map(|items| self.broken_message(items)).collect()
    }

    fn broken_message(&self, items: &[crate::destructibles::Broken]) -> Value {
        json!({"type":"destructibles_broken", "generation":self.generation, "items":items})
    }

    pub fn fire(
        &mut self,
        player: u64,
        generation: u64,
        request_id: u64,
        selected: usize,
        trigger: Trigger,
    ) -> Result<Shot, &'static str> {
        if self.result.is_some() {
            return Err("battle_finished");
        }
        let index = self.index_of(player);
        self.seat(player, generation)?;
        let now = self.seconds();
        let actor = &mut self.actors[index.unwrap()];
        if self.ends_us.is_none() && actor.armed() {
            return Err("battle_not_started");
        }
        let shot = actor.body.as_mut().unwrap().fire(
            player,
            generation,
            request_id,
            selected,
            trigger,
            self.random.sample(),
            &mut self.projectiles,
        )?;
        actor.contact.fired(now);
        let id = actor.id;
        self.publish_shot(id, &shot);
        Ok(shot)
    }

    pub fn input(
        &mut self,
        player: u64,
        generation: u64,
        sequence: u64,
        signals: u32,
        engine_enabled: bool,
    ) -> Result<(), &'static str> {
        let body = self.seat(player, generation)?.body.as_mut();
        body.unwrap()
            .input(player, generation, sequence, signals, engine_enabled)
    }

    pub fn aim(
        &mut self,
        player: u64,
        generation: u64,
        sequence: u64,
        angles: [f64; 2],
        trigger: Option<Trigger>,
        laying: Option<siege::Laying>,
    ) -> Result<(), &'static str> {
        if let Some(laying) = &laying {
            laying.validate()?;
        }
        let body = self.seat(player, generation)?.body.as_mut().unwrap();
        body.aim(player, generation, sequence, angles)?;
        body.lay(laying);
        if let Some(trigger) = trigger {
            body.follow_burst(trigger);
        }
        Ok(())
    }

    /// The player asks for siege or travel mode.
    pub fn siege(
        &mut self,
        player: u64,
        generation: u64,
        enabled: bool,
    ) -> Result<(), &'static str> {
        let actor = self.seat(player, generation)?;
        let Some(hull) = actor.hull.as_ref().filter(|hull| hull.alive()) else {
            return Err("tank_destroyed");
        };
        let body = actor.body.as_mut().unwrap();
        body.request_siege(enabled, hull.critical())
    }

    /// Loaders roll their intuition for each shell which is changed now.
    pub fn gun_setting(
        &mut self,
        player: u64,
        generation: u64,
        setting: Setting,
    ) -> Result<bool, &'static str> {
        self.seat(player, generation)?;
        let index = self.index_of(player).unwrap();
        let (actor, random) = (&mut self.actors[index], &mut self.random);
        let hull = &actor.hull;
        let intuition = matches!(setting, Setting::CurrentShell { .. })
            && actor.loader.intuition(
                |name| hull.as_ref().is_some_and(|v| v.critical().is_out(name)),
                || random.uniform(),
            );
        let body = actor.body.as_mut().unwrap();
        body.gun_setting(player, generation, setting, intuition)
    }

    pub fn use_equipment(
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
        let hull = self.seat(player, generation)?.hull.as_mut();
        let hull = hull.ok_or("equipment_not_mounted")?;
        let aftermath = hull.use_equipment(id, selected, active)?;
        let vehicle = aftermath.vehicle_id;
        self.tally.row(vehicle).equipment.insert(id);
        self.publish_aftermath(aftermath);
        Ok(())
    }

    /// Advance to one absolute room time. `players` are connected.
    pub fn advance(&mut self, tick: u64, time_us: u64, players: usize) {
        let dt_us = time_us - self.time_us;
        (self.tick, self.time_us) = (tick, time_us);
        self.start(players);
        let held = self.countdown_us > 0 && self.ends_us.is_none();
        for body in self.actors.iter_mut().filter_map(|v| v.body.as_mut()) {
            body.hold(held);
        }
        if self.result.is_none() {
            self.simulate(dt_us);
        } else {
            // All tanks roll to a stop; nobody fights, burns or captures on.
            self.drive(dt_us);
            self.publish_broken();
            self.scene.advance_foliage(dt_us as f64 / 1e6);
        }
    }

    /// One tick of a battle, or of the wait before it.
    fn simulate(&mut self, dt_us: u64) {
        self.recover(dt_us);
        let rams = self.drive(dt_us);
        self.publish_broken();
        for ram in rams {
            let now = self.seconds();
            let [first, second] = &ram.vehicles;
            for (loss, other) in [(first, second), (second, first)] {
                if loss.damage > 0 {
                    self.interrupt_capture(loss.vehicle_id, other.vehicle_id);
                    self.count_damage(
                        other.vehicle_id,
                        loss.vehicle_id,
                        loss.damage,
                        loss.health == 0,
                        "ram",
                        None,
                    );
                    if let Some(index) = self.place(loss.vehicle_id) {
                        let team = self.actors[index].entry.team;
                        self.squads[side(team)].wounded(loss.vehicle_id, other.vehicle_id, now);
                    }
                }
            }
            self.outbox
                .push(json!({"type":"vehicle_ram", "server_tick":self.tick,
                "generation":self.generation, "ram":ram}));
        }
        self.endure(dt_us);
        self.disable_wrecks();
        self.scene.advance_foliage(dt_us as f64 / 1e6);
        self.advance_spotting();
        self.continue_bursts();
        if self.ends_us.is_some() {
            self.refresh_lines();
            for team in [1, 2] {
                if self.time_us >= self.decides_us[side(team)] {
                    self.decides_us[side(team)] += PASS_US;
                    self.decide(team);
                }
            }
            if self.tick % SURVEY_TICKS == 0 {
                self.survey_cover();
            }
            self.advance_crews(dt_us as f64 / 1e6);
        }
        self.advance_projectiles(dt_us);
        self.throw_turrets();
        self.disable_wrecks();
        if self.ends_us.is_some() {
            self.count_lone_stands();
        }
        self.impair();
        self.end_by_time_or_elimination();
        self.advance_capture();
    }

    fn place(&self, id: u32) -> Option<usize> {
        // Identities are places in the roster, counted from one.
        (id as usize)
            .checked_sub(1)
            .filter(|&index| index < self.actors.len())
    }

    /// Move every machine and return the contacts which hurt.
    fn drive(&mut self, dt_us: u64) -> Vec<Ram> {
        let fights = self.result.is_none();
        let mut rams = Vec::new();
        let mut sessions = Vec::new();
        let mut hulls = Vec::new();
        let mut debris = Vec::new();
        for actor in &mut self.actors {
            let Some(body) = &mut actor.body else {
                continue;
            };
            let pieces = actor.hull.iter().flat_map(Target::debris);
            debris.extend(pieces.map(|piece| (sessions.len(), *piece)));
            let [half_length, half_width] = body.half_extents();
            let shape = actor.hull.as_ref().map_or(
                // Only a vehicle which is alone on the map has no armour.
                Shape {
                    half_width,
                    half_length,
                    lower: 0.,
                    upper: 2.,
                },
                Target::shape,
            );
            sessions.push((body, shape));
            hulls.push((actor.id, actor.entry.team, actor.hull.as_mut()));
        }
        let episodes = &mut self.rams;
        let faults = crate::tank::advance_together(
            &mut sessions,
            &debris,
            &mut self.touching,
            &mut self.scene,
            dt_us,
            |[a, b], touch| {
                let (before, after) = hulls.split_at_mut(b);
                let (first, second) = (&mut before[a], &mut after[0]);
                // The product has no ram damage between allies.
                if !fights || first.1 == second.1 {
                    return;
                }
                if let (Some(one), Some(other)) = (&mut first.2, &mut second.2) {
                    let episode = episodes.entry([first.0, second.0]).or_default();
                    rams.extend(episode.observe(touch, [one, other]));
                }
            },
        );
        for (index, (id, _, hull)) in hulls.iter_mut().enumerate() {
            let body = &sessions[index].0;
            if let Some(hull) = hull {
                hull.place(body.pose());
                if let Some(angles) = body.gun_angles() {
                    hull.lay(angles);
                }
            }
            if let Some(reason) = &faults[index] {
                self.outbox.push(json!({"type":"tank_fault","vehicle_id":id,
                    "generation":self.generation,"reason":reason}));
            }
        }
        rams
    }

    /// Both teams look around at the source's two samples a second.
    fn advance_spotting(&mut self) {
        let now = self.seconds();
        for actor in &mut self.actors {
            if let Some(body) = &actor.body {
                actor.still.observe(now, body.motion_rates()[0]);
            }
            if actor.alive() {
                actor.report = actor.hull.as_ref().map_or(0., Target::last_report);
            } else if actor.report > 0. {
                actor.reports_until = now + std::mem::take(&mut actor.report);
            }
        }
        if self.ends_us.is_none() {
            return;
        }
        let looks: Vec<_> = self
            .actors
            .iter()
            .map(|actor| {
                let body = actor.body.as_ref().filter(|_| actor.alive())?;
                let speed = body.motion_rates()[0];
                Some((actor.sight(now)?, body.pose().position, speed))
            })
            .collect();
        let teams: Vec<u8> = self.actors.iter().map(|actor| actor.entry.team).collect();
        let (scene, mut credits, mut looked) = (&self.scene, Vec::new(), Vec::new());
        for (index, actor) in self.actors.iter_mut().enumerate() {
            let Some((hidden, position, speed)) = &looks[index] else {
                continue;
            };
            let (known, mut watchers) = (actor.contact.known(now), None);
            actor.contact.observe(now, |fired| {
                let seen = spotting::Seen {
                    position: *position,
                    speed: *speed,
                    fired,
                };
                // Everybody who sees it, because each of them earns an assist.
                let eyes = looks.iter().zip(&teams).enumerate();
                watchers = Some(Vec::from_iter(eyes.filter_map(|(other, (look, team))| {
                    let (view, eye, _) = look.as_ref().filter(|_| *team != teams[index])?;
                    let sees = spotting::detects(scene, (view, *eye), (hidden, seen));
                    sees.then_some(other as u32 + 1)
                })));
                watchers.as_ref().is_some_and(|seen| !seen.is_empty())
            });
            if let Some(watchers) = watchers {
                looked.push((index, watchers.clone()));
                credits.extend(self.tally.watched(actor.id, watchers, known));
            }
        }
        for (index, watchers) in looked {
            let Some((_, position, _)) = looks[index] else {
                continue;
            };
            let longer = watchers.iter().map(|&id| self.designated(id, position));
            let longer = longer.fold(0., f64::max);
            let lost: Vec<u32> = std::mem::take(&mut self.actors[index].watchers)
                .into_iter()
                .filter(|&id| !self.actors[id as usize - 1].alive())
                .collect();
            let actor = &mut self.actors[index];
            if !watchers.is_empty() {
                actor.contact.lengthen(now, longer);
            }
            actor.watchers = watchers;
            actor.watchers.extend(lost);
        }
        for index in 0..self.actors.len() {
            let reports = |&id: &u32| self.actors[id as usize - 1].reports_until > now;
            if self.actors[index].alive() && self.actors[index].watchers.iter().any(reports) {
                self.actors[index].contact.report(now);
            }
        }
        self.publish_credits(credits);
    }

    /// Seconds which one watcher's gun on the target adds to its visibility.
    fn designated(&self, watcher: u32, target: Vec3) -> f64 {
        let actor = &self.actors[watcher as usize - 1];
        let (Some(hull), Some(body)) = (&actor.hull, &actor.body) else {
            return 0.;
        };
        let (pose, [turret, _]) = (body.pose(), body.gun_angles().unwrap_or_default());
        let [x, _, z] = (target - pose.position).0;
        let aside = if x == 0. && z == 0. {
            0.
        } else {
            x.atan2(z) - pose.yaw - turret
        };
        hull.extra_memory(aside.sin().atan2(aside.cos()))
    }

    fn publish_credits(&mut self, credits: Vec<Credit>) {
        for credit in credits {
            self.outbox
                .push(json!({"type":"vehicle_credit", "server_tick":self.tick,
                "generation":self.generation, "credit":credit}));
        }
    }

    /// One team decides what each of its crews does next.
    fn decide(&mut self, team: u8) {
        let now = self.seconds();
        let known = |actor: &Actor| actor.alive() && actor.contact.known(now);
        let crews: Vec<usize> = (0..self.actors.len())
            .filter(|&index| {
                let actor = &self.actors[index];
                actor.entry.team == team && actor.crew.is_some() && actor.alive()
            })
            .collect();
        if crews.is_empty() {
            return;
        }
        for &index in &crews {
            for enemy in 0..self.actors.len() {
                let pair = [self.actors[index].id, self.actors[enemy].id];
                if !self.lines.contains_key(&pair) {
                    self.look_along(index, enemy);
                }
            }
        }
        let of = |index: usize| {
            let actor = &self.actors[index];
            Some((actor.hull.as_ref()?, actor.body.as_ref()?))
        };
        let members: Vec<_> = crews
            .iter()
            .filter_map(|&index| {
                let (hull, body) = of(index)?;
                let actor = &self.actors[index];
                Some(actor.crew.as_ref()?.member(hull, body, actor.lane))
            })
            .collect();
        let invaders = self.bases.as_ref().map(|bases| bases.invaders(team));
        let invaders = invaders.unwrap_or_default();
        let hostiles: Vec<Hostile> = self
            .actors
            .iter()
            .filter(|actor| actor.entry.team != team && known(actor))
            .filter_map(|actor| {
                let enemy = actor.hull.as_ref()?;
                let lanes = |of: fn(&Line) -> bool| {
                    let open = |id: &u32| self.lines.get(&[*id, actor.id]).is_some_and(of);
                    crews
                        .iter()
                        .map(|&index| self.actors[index].id)
                        .filter(open)
                        .collect()
                };
                let [health, max_health] = [enemy.health(), enemy.max_health()];
                Some(Hostile {
                    id: actor.id,
                    human: actor.entry.player,
                    position: enemy.pose().position,
                    health,
                    max_health,
                    class: Class::of(&actor.class_tag),
                    shooters: lanes(|line| line.shoots),
                    threatens: lanes(|line| line.threatened),
                    invades: invaders.contains(&actor.id),
                })
            })
            .collect();
        let enemies = self.actors.iter();
        let living = enemies
            .filter(|actor| actor.entry.team != team && actor.alive())
            .map(|actor| actor.id)
            .collect();
        let stands = self.navigation.as_ref().and_then(|v| v.capture_stands());
        let base = self.bases.as_ref().zip(stands).map(|(bases, stands)| {
            let status = bases.status()[side(team)];
            squad::Base {
                place: stands[side(team)],
                invaders: status.invaders,
                time_left: status.time_left,
            }
        });
        let calls = radio::latest(&self.calls);
        let callers: BTreeMap<u32, _> = self
            .actors
            .iter()
            .filter(|actor| actor.entry.team == team && actor.alive())
            .filter_map(|actor| Some((actor.id, actor.hull.as_ref()?.pose())))
            .map(|(id, pose)| (id, (pose.position, pose.yaw)))
            .collect();
        let squad = &mut self.squads[side(team)];
        let duties = squad.decide(
            &Field {
                members: &members,
                hostiles: &hostiles,
                living: &living,
                base,
                enemy_base: stands.map(|stands| stands[side(3 - team)]),
                now,
            },
            &mut self.random,
        );
        let mut taken = BTreeSet::new();
        let seen = hostiles.iter().map(|hostile| hostile.id).collect();
        for index in crews {
            let actor = &mut self.actors[index];
            let (Some(crew), Some(hull), Some(body)) = (&mut actor.crew, &actor.hull, &actor.body)
            else {
                continue;
            };
            let mut duty = duties[&actor.id].clone();
            let call = calls.get(&actor.id);
            if let Some(Wish::Target { target }) = call.map(|call| call.wish) {
                // Only an enemy which this gun reaches now draws it away.
                let reached = |v: &Hostile| v.id == target && v.shooters.contains(&actor.id);
                if duty.focus != Some(target)
                    && body.gun_state().is_some_and(|gun| gun.armed())
                    && hostiles.iter().any(reached)
                {
                    (duty.focus, duty.flank) = (Some(target), None);
                }
            }
            let own_base = stands.map(|stands| stands[side(team)]);
            let errand = call.and_then(|call| {
                let caller = callers.get(&call.issuer).copied();
                call.errand(actor.id, caller, own_base, self.navigation.as_deref())
            });
            let focus = hostiles.iter().find(|v| Some(v.id) == duty.focus);
            let focus = focus.map(|v| (v.position, v.shooters.contains(&actor.id)));
            let lanes = squad.lanes();
            crew.follow(duty.lane.map(|lane| lanes[lane].id.as_str()));
            crew.brief(&duty, focus, errand, hull, body, &taken, &seen);
            taken.extend(crew.taken());
        }
    }

    /// Measure every line of one part of the crews, so that each is at most one
    /// decision old and no single tick pays for all.
    fn refresh_lines(&mut self) {
        let ticks = u64::from(crate::TICK_HZ);
        for index in 0..self.actors.len() {
            if index as u64 % ticks == self.tick % ticks && self.actors[index].crew.is_some() {
                for enemy in 0..self.actors.len() {
                    self.look_along(index, enemy);
                }
            }
        }
    }

    /// The next crew in a fight looks for places behind something. It knows the
    /// guns of its enemy and of one more, which fires from another side.
    fn survey_cover(&mut self) {
        let now = self.seconds();
        let count = self.actors.len();
        let next = (1..=count)
            .map(|step| (self.surveyed + step) % count)
            .find_map(|index| {
                let actor = &self.actors[index];
                let target = actor
                    .crew
                    .as_ref()
                    .filter(|_| actor.alive())?
                    .seeks_cover()?;
                let enemy = &self.actors[self.place(target)?];
                (enemy.alive() && enemy.contact.known(now)).then_some((index, target))
            });
        let Some((index, target)) = next else {
            return;
        };
        self.surveyed = index;
        let Some(mut crew) = self.actors[index].crew.take() else {
            return;
        };
        let actor = &self.actors[index];
        if let (Some(hull), Some(body)) = (&actor.hull, &actor.body) {
            let place = hull.pose().position;
            let bearing = |enemy: &Target| {
                let way = enemy.pose().position - place;
                (way.0[0].atan2(way.0[2]), way.0[0].hypot(way.0[2]))
            };
            let known = |other: &&Actor| {
                other.entry.team != actor.entry.team && other.alive() && other.contact.known(now)
            };
            let enemies = self.actors.iter().filter(known);
            let (focus, others): (Vec<_>, Vec<_>) = enemies
                .filter_map(|other| other.hull.as_ref())
                .partition(|hull| hull.id == target);
            let mut threats = focus;
            if let Some(focus) = threats.first() {
                let main = bearing(focus).0;
                let risk = |enemy: &Target| {
                    let (yaw, range) = bearing(enemy);
                    (1. + crate::gunnery::wrap(yaw - main).abs()) / range.max(1.)
                };
                threats.extend(
                    others
                        .into_iter()
                        .max_by(|a, b| risk(a).total_cmp(&risk(b))),
                );
            }
            let allies: Vec<_> = self
                .actors
                .iter()
                .filter(|other| other.entry.team == actor.entry.team && other.alive())
                .filter_map(|other| Some(other.hull.as_ref()?.pose().position))
                .collect();
            let wrecks = wrecks(&self.actors);
            crew.survey(hull, body, &threats, &allies, &wrecks, &self.scene);
        }
        self.actors[index].crew = Some(crew);
    }

    /// Only an enemy which the team knows has a line; a later one is measured
    /// when the team decides.
    fn look_along(&mut self, index: usize, enemy: usize) {
        let now = self.seconds();
        let (actor, other) = (&self.actors[index], &self.actors[enemy]);
        let pair = [actor.id, other.id];
        let known = other.entry.team != actor.entry.team
            && actor.alive()
            && other.alive()
            && other.contact.known(now);
        let wrecks = wrecks(&self.actors);
        let line = (|| {
            let (crew, hull, body) = (
                actor.crew.as_ref()?,
                actor.hull.as_ref()?,
                actor.body.as_ref()?,
            );
            let target = other.hull.as_ref().filter(|_| known)?;
            let range = (target.pose().position - hull.pose().position).length();
            let reach = if crew.artillery() {
                f64::INFINITY
            } else {
                LINE_METRES
            };
            Some(Line {
                shoots: range <= reach && crew.shoots(hull, body, target, &self.scene, &wrecks),
                threatened: range <= LINE_METRES
                    && opponent::open(target, hull, &self.scene, &wrecks),
            })
        })();
        match line {
            Some(line) => self.lines.insert(pair, line),
            None => self.lines.remove(&pair),
        };
    }

    fn advance_crews(&mut self, seconds: f64) {
        let now = self.seconds();
        let obstacles: Vec<_> = self.actors.iter().map(Actor::obstacle).collect();
        let hulls = self.actors.iter().filter_map(|actor| actor.hull.as_ref());
        let debris: Vec<_> = hulls.flat_map(Target::debris).map(Obstacle::of).collect();
        for index in 0..self.actors.len() {
            let actor = &mut self.actors[index];
            if actor.crew.is_none() {
                continue;
            }
            let (Some(mut crew), Some(mut body), Some(mut hull)) =
                (actor.crew.take(), actor.body.take(), actor.hull.take())
            else {
                continue;
            };
            let actor = &self.actors[index];
            let place = hull.pose().position;
            let neighbours: Vec<Obstacle> = obstacles
                .iter()
                .enumerate()
                .filter(|(other, _)| *other != index)
                .filter_map(|(_, obstacle)| *obstacle)
                .chain(debris.iter().copied())
                .filter(|other| (other.position - place).length() < NEIGHBOUR_METRES)
                .collect();
            let allies: Vec<&Target> = self
                .actors
                .iter()
                .filter(|other| other.entry.team == actor.entry.team)
                .filter_map(|other| other.hull.as_ref().filter(|hull| hull.alive()))
                .collect();
            let actors = &self.actors;
            let wrecks = wrecks(actors);
            let enemy = crew.focus().and_then(|id| {
                let enemy = actors.iter().find(|other| other.id == id)?;
                (enemy.alive() && enemy.contact.known(now)).then_some(Enemy {
                    vehicle: enemy.hull.as_ref()?,
                    velocity: enemy.body.as_ref()?.velocity(),
                })
            });
            let shots = crew.advance(
                seconds,
                &mut body,
                &mut hull,
                Around {
                    enemy,
                    neighbours: &neighbours,
                    allies: &allies,
                    wrecks: &wrecks,
                },
                &self.scene,
                &mut self.random,
                &mut self.projectiles,
            );
            let actor = &mut self.actors[index];
            (actor.crew, actor.body, actor.hull) = (Some(crew), Some(body), Some(hull));
            let id = actor.id;
            for shot in shots {
                self.actors[index].contact.fired(now);
                self.publish_shot(id, &shot);
            }
        }
    }

    fn advance_projectiles(&mut self, dt_us: u64) {
        let mut vehicles: Vec<_> = self
            .actors
            .iter_mut()
            .filter_map(|actor| actor.hull.as_mut())
            .collect();
        let events = self
            .projectiles
            .advance_against(dt_us, &mut self.scene, &mut vehicles);
        self.publish_broken();
        for event in events {
            let message = match &event {
                Event::Ricochet(ricochet) => {
                    let flight = &ricochet.projectile;
                    self.report_wound(
                        (flight.owner_id, flight.id),
                        flight.round.as_ref(),
                        &ricochet.impact,
                    );
                    json!({"type":"projectile_ricochet", "server_tick":self.tick,
                        "ricochet":ricochet})
                }
                Event::Terminal(terminal) => {
                    for impact in terminal.impact.iter().chain(&terminal.others) {
                        self.report_wound(
                            (terminal.owner_id, terminal.id),
                            terminal.round.as_ref(),
                            impact,
                        );
                    }
                    self.tally.landed(terminal.id);
                    json!({"type":"projectile_terminal", "server_tick":self.tick,
                        "terminal":terminal})
                }
            };
            self.outbox.push(message);
        }
    }

    /// Exploded ammunition racks throw their turrets, each one only once.
    fn throw_turrets(&mut self) {
        let hulls = || self.actors.iter().filter_map(|actor| actor.hull.as_ref());
        let mut thrown = hulls().filter(|hull| hull.threw_turret()).count();
        for hull in self.actors.iter_mut().filter_map(|v| v.hull.as_mut()) {
            if !hull.loses_turret() {
                continue;
            }
            let may_fly = thrown < crate::turret::MAX_THROWN;
            let Some(throw) = hull.throw_turret(may_fly, &self.scene, &mut self.random) else {
                continue;
            };
            thrown += 1;
            self.outbox
                .push(json!({"type":"vehicle_turret", "server_tick":self.tick,
                "generation":self.generation, "turret":throw}));
        }
    }

    /// Crews and their team react to rounds which took health.
    fn report_wound(
        &mut self,
        (shooter, flight): (u64, u64),
        round: Option<&RoundIdentity>,
        impact: &Impact,
    ) {
        let now = self.seconds();
        let attacker = self.index_of(shooter);
        self.count_hit(attacker, flight, round, impact);
        let attacker = attacker.map(|index| (self.actors[index].id, self.actors[index].entry.team));
        let lit = |change: &crate::critical::Change| {
            matches!(change, crate::critical::Change::Fire { burning: true })
        };
        if let Some(index) = self.place(impact.vehicle_id) {
            if impact.critical.iter().any(lit) {
                self.actors[index].igniter = attacker.map_or(0, |(id, _)| id);
            }
        }
        let Some(index) = self.place(impact.vehicle_id).filter(|_| impact.damage > 0) else {
            return;
        };
        let actor = &mut self.actors[index];
        let team = actor.entry.team;
        // Nobody answers a stray round of an ally.
        if attacker.is_some_and(|(_, other)| other == team) {
            return;
        }
        if let (Some(crew), Some(hull)) = (&mut actor.crew, &actor.hull) {
            let share = f64::from(impact.damage) / f64::from(hull.max_health());
            crew.wounded(share, &mut self.random);
            if let Some((id, _)) = attacker {
                self.squads[side(team)].wounded(impact.vehicle_id, id, now);
            }
        }
    }

    /// The working server's order: lost teams, then the clock, then a capture.
    fn end_by_time_or_elimination(&mut self) {
        let Some(ends_us) = self.ends_us else {
            return;
        };
        if self.has_enemies() {
            let alive = [1, 2].map(|team| {
                let mut members = self.actors.iter().filter(|v| v.entry.team == team);
                members.any(Actor::alive)
            });
            let winner = match alive {
                [true, true] => None,
                [true, false] => Some(1),
                [false, true] => Some(2),
                [false, false] => Some(0),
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
        for (id, points) in self.bases.iter().flat_map(Bases::earned) {
            self.tally.row(id).capture_points += points;
        }
        for body in self.actors.iter_mut().filter_map(|v| v.body.as_mut()) {
            body.disable();
        }
        for terminal in self.projectiles.cancel("battle_finished") {
            self.outbox.push(json!({"type":"projectile_terminal",
                "server_tick":self.tick, "terminal":terminal}));
        }
        self.outbox
            .push(json!({"type":"battle_result", "server_tick":self.tick,
            "generation":self.generation, "result":outcome}));
    }

    fn advance_capture(&mut self) {
        if self.result.is_some()
            || self.ends_us.is_none()
            || self.tick % u64::from(crate::TICK_HZ) != 0
        {
            return;
        }
        let Some(bases) = &mut self.bases else {
            return;
        };
        let vehicles: Vec<_> = self
            .actors
            .iter()
            .filter(|actor| actor.alive())
            .filter_map(|actor| {
                Some(capture::Vehicle {
                    id: actor.id,
                    team: actor.entry.team,
                    position: actor.body.as_ref()?.pose().position,
                })
            })
            .collect();
        if let Some(base_team) = bases.second(&vehicles) {
            self.finish(3 - base_team, "base captured", base_team);
        }
    }

    /// Damage to a vehicle costs it what it had captured.
    fn interrupt_capture(&mut self, vehicle: u32, attacker: u32) {
        let lost = self.bases.as_mut().map_or(0, |bases| bases.hurt(vehicle));
        if lost > 0 && attacker > 0 && !self.allied(vehicle, attacker) {
            self.tally.row(attacker).dropped_points += lost;
        }
    }

    fn allied(&self, one: u32, other: u32) -> bool {
        let team = |id| self.place(id).map(|index| self.actors[index].entry.team);
        team(one) == team(other)
    }

    fn count_hit(
        &mut self,
        attacker: Option<usize>,
        flight: u64,
        round: Option<&RoundIdentity>,
        impact: &Impact,
    ) {
        let id = attacker.map_or(0, |index| self.actors[index].id);
        if impact.damage > 0 || !impact.critical.is_empty() {
            self.interrupt_capture(impact.vehicle_id, id);
        }
        let shells = attacker
            .and_then(|index| self.actors[index].body.as_ref()?.gun_state())
            .map(|gun| gun.definition().shells.as_slice());
        let shell = shells.unwrap_or_default().iter();
        let shell = shell
            .clone()
            .find(|v| round.is_some_and(|round| round.shell_id == v.id));
        let shell = shell.map_or((0., false), |v| {
            (v.impact.damage, v.impact.explosion.is_some())
        });
        let allies = self.allied(id, impact.vehicle_id);
        // Who threw the track before this hit earns an assist for its damage.
        self.count_damage(
            id,
            impact.vehicle_id,
            impact.damage,
            impact.health == 0,
            "shot",
            Some((flight, impact.position)),
        );
        let hull = self.place(impact.vehicle_id);
        let hull = hull.and_then(|index| self.actors[index].hull.as_ref());
        let hit = Hit {
            shell: flight,
            potential: shell.0,
            explosive: shell.1,
            max_health: hull.map_or(0, Target::max_health),
        };
        self.tally.hit(id, impact, allies, hit);
    }

    fn count_damage(
        &mut self,
        attacker: u32,
        target: u32,
        amount: u32,
        destroyed: bool,
        cause: &'static str,
        shell: Option<(u64, Vec3)>,
    ) {
        if amount == 0 {
            return;
        }
        let destroyed = destroyed.then(|| self.kill(attacker, target, shell));
        let hull = self
            .place(target)
            .and_then(|index| self.actors[index].hull.as_ref());
        let (immobile, stunned) = hull.map_or((false, false), |hull| {
            (!hull.critical().mobile(), hull.stunned())
        });
        let credits = self.tally.damage(Damage {
            attacker,
            target,
            allies: self.allied(attacker, target),
            amount,
            destroyed,
            shell: shell.map(|(flight, _)| flight),
            cause,
            immobile,
            stunned,
        });
        self.publish_credits(credits);
    }

    /// The circumstances of one kill; an allied one also makes enemies lucky.
    fn kill(&mut self, attacker: u32, target: u32, shell: Option<(u64, Vec3)>) -> Kill {
        let of = |id| self.place(id).map(|index| &self.actors[index]);
        let speed = |id| {
            let body = of(id).and_then(|actor| actor.body.as_ref());
            body.map_or(0., |body| body.motion_rates()[0].abs())
        };
        let team = of(attacker).map_or(0, |actor| actor.entry.team);
        let invaders = self.bases.as_ref().filter(|_| team > 0);
        let invaders = invaders.map(|bases| bases.invaders(team));
        let enemy = |actor: &&Actor| actor.entry.team != team && actor.alive();
        let kill = Kill {
            distance: shell.and_then(|(flight, at)| self.tally.distance(flight, at)),
            defended_base: invaders.is_some_and(|ids| ids.contains(&target)),
            actor_speed: speed(attacker),
            victim_speed: speed(target),
            last_enemy: !self.actors.iter().any(|actor| enemy(&actor)),
        };
        if attacker != target && self.allied(attacker, target) {
            let place = |actor: &Actor| Some(actor.hull.as_ref()?.pose().position);
            let scene = of(target).and_then(place);
            let beside = |actor: &&Actor| {
                let offset = place(actor).zip(scene).map(|(at, scene)| at - scene);
                enemy(actor) && offset.is_some_and(|offset| offset.length() <= LUCKY_RADIUS)
            };
            let lucky: Vec<_> = self.actors.iter().filter(beside).map(|v| v.id).collect();
            for id in lucky {
                self.tally.row(id).feats.lucky = true;
            }
        }
        kill
    }

    /// Remember how many enemies the last one of a team still had.
    fn count_lone_stands(&mut self) {
        let living = [1, 2].map(|team| {
            let team = self.actors.iter().filter(|v| v.entry.team == team);
            let living: Vec<_> = team.clone().filter(|v| v.alive()).map(|v| v.id).collect();
            (team.count(), living)
        });
        for (own, enemies) in [(0, 1), (1, 0)] {
            if let (2.., [last]) = (living[own].0, &living[own].1[..]) {
                self.tally
                    .stands_alone(*last, living[enemies].1.len() as u32);
            }
        }
    }

    /// Clients must remove an object before they see what happens behind it.
    fn publish_broken(&mut self) {
        let items = self.scene.newly_broken();
        if !items.is_empty() {
            let message = json!({"type":"destructibles_broken",
                "generation":self.generation, "items":items});
            self.outbox.push(message);
        }
    }

    /// Fires burn and crews repair before anything else happens this tick.
    fn recover(&mut self, elapsed_us: u64) {
        let hulls = self.actors.iter_mut().filter_map(|v| v.hull.as_mut());
        let results: Vec<_> = hulls.flat_map(|hull| hull.recover(elapsed_us)).collect();
        for aftermath in results {
            if aftermath.damage > 0 {
                let vehicle = aftermath.vehicle_id;
                let igniter = self
                    .place(vehicle)
                    .map_or(0, |index| self.actors[index].igniter);
                self.interrupt_capture(vehicle, igniter);
                self.count_damage(
                    igniter,
                    vehicle,
                    aftermath.damage,
                    aftermath.health == 0,
                    aftermath.cause,
                    None,
                );
            }
            self.publish_aftermath(aftermath);
        }
    }

    /// Hard landings and water hurt without anybody to blame.
    /// What happens before the battle, such as settling on the ground, is free.
    fn endure(&mut self, elapsed_us: u64) {
        let begun = self.ends_us.is_some();
        let environment = self.scene.environment();
        let mut results = Vec::new();
        for actor in &mut self.actors {
            let (Some(body), Some(hull)) = (&mut actor.body, &mut actor.hull) else {
                continue;
            };
            let landing = body.take_landing();
            if !begun {
                continue;
            }
            results.extend(hull.fall(landing));
            let submerged = environment
                .is_some_and(|map| submerged(map, hull.pose().position, hull.turret_ring()));
            body.submerge(submerged);
            results.extend(hull.breathe(submerged, elapsed_us));
        }
        for aftermath in results {
            let (vehicle, damage) = (aftermath.vehicle_id, aftermath.damage);
            self.interrupt_capture(vehicle, 0);
            self.count_damage(
                0,
                vehicle,
                damage,
                aftermath.health == 0,
                aftermath.cause,
                None,
            );
            self.publish_aftermath(aftermath);
        }
    }

    fn publish_aftermath(&mut self, aftermath: Aftermath) {
        let hurt = self
            .place(aftermath.vehicle_id)
            .filter(|_| aftermath.cause == "fire");
        let attacker = hurt.map_or(0, |index| self.actors[index].igniter);
        self.outbox
            .push(json!({"type":"vehicle_critical", "server_tick":self.tick,
            "generation":self.generation, "attacker_id":attacker, "aftermath":aftermath}));
    }

    /// Module and crew losses act on every drive and gun from the next step.
    fn impair(&mut self) {
        for actor in &mut self.actors {
            let (Some(hull), Some(body)) = (&actor.hull, &mut actor.body) else {
                continue;
            };
            let mut factors = hull.factors();
            factors.mobility *= hull.engine_power();
            factors.reload *= actor
                .loader
                .reload_factor(|name| hull.critical().is_out(name), hull.health_share());
            body.impair(hull.critical(), &factors);
            body.sharpen(hull.device_chance());
        }
    }

    fn disable_wrecks(&mut self) {
        for actor in &mut self.actors {
            if let (Some(hull), Some(body)) = (&actor.hull, &mut actor.body) {
                if !hull.alive() {
                    body.disable();
                }
            }
        }
    }

    /// Launch the burst rounds of players which this tick owes.
    fn continue_bursts(&mut self) {
        let now = self.seconds();
        for index in 0..self.actors.len() {
            let actor = &mut self.actors[index];
            if actor.crew.is_some() {
                continue;
            }
            let Some(body) = &mut actor.body else {
                continue;
            };
            let mut shots = Vec::new();
            while let Some(shot) = body.continue_burst(&mut self.random, &mut self.projectiles) {
                actor.contact.fired(now);
                shots.push(shot);
            }
            let id = actor.id;
            for shot in shots {
                self.publish_shot(id, &shot);
            }
        }
    }

    fn publish_shot(&mut self, vehicle: u32, shot: &Shot) {
        self.tally.shot(vehicle, shot.shell_id);
        let shooter = self.place(vehicle).map(|index| &self.actors[index]);
        let origin = shooter.and_then(|v| Some(v.hull.as_ref()?.pose().position));
        let gun = shooter.and_then(|v| v.body.as_ref()?.gun_state());
        self.tally.launched(
            shot.flight.id,
            origin.unwrap_or(shot.flight.position),
            gun.is_some_and(|gun| !gun.armed()),
        );
        self.outbox
            .push(json!({"type":"projectile_launch","time_us":self.time_us,
            "generation":self.generation,"vehicle_id":vehicle,"shell_id":shot.shell_id,
            "burst_index":shot.burst_index,"burst_count":shot.burst_count,
            "collision_scope":self.scene.scope(),"projectile":shot.flight}));
    }
}

#[cfg(test)]
#[path = "battle_tests.rs"]
mod tests;
