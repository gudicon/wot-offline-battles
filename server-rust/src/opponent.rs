//! One server crew. It drives with a player's own movement signals, over an
//! explicit patrol or a lane of the baked navigation graph under `tactics`, and
//! fires the same gun owner. Its team picks the enemy and the duty in `squad`.
use crate::collision::{CollisionScene, Trace};
use crate::cover::{Cover, Gun, Survey};
use crate::dispersion::Random;
use crate::driver::{self, ARRIVAL_RADIUS, Action, Driver, Obstacle, Steering, Surroundings};
use crate::geometry::Vec3;
use crate::gun::{Shot, Trigger};
use crate::gunnery::{self, AimError, Arc as Parabola, Bloom, Gunnery, Skill, wrap};
use crate::navigation::{
    self, DEEP_WATER, Follower, Graph, MOTION_HAZARDS, Request, SHALLOW, distance,
};
use crate::projectile::Projectiles;
use crate::radio::Errand;
use crate::shot_geometry::Pose;
use crate::squad::{Class, Duty, Member};
use crate::tactics::{Commander, Mode, Order, Profile, Sighting, Situation};
use crate::tank::Session;
use crate::target::{Chord, Target};
use serde::{Deserialize, Serialize};
use std::{
    collections::BTreeSet,
    f64::consts::{FRAC_PI_2, PI},
    sync::Arc,
};

/// Player ids are counted from one, so the owner of a crew never names a player.
const CREWS: u64 = 1 << 32;
const FORWARD: u32 = 1;
const BACKWARD: u32 = 2;
const LEFT: u32 = 4;
const RIGHT: u32 = 8;
/// Scenario driver limits: pivot first, then steer; give up a blocked leg.
const PIVOT_ERROR: f64 = 0.5;
const STEER_ERROR: f64 = 0.05;
const BLOCKED_SECONDS: f64 = 4.;
/// bot_runtime's gun_aligned tolerances.
const ALIGNED: [f64; 2] = [0.06, 0.04];
/// `_spg_exact_aligned` and the speed below which artillery counts as standing.
const ARTILLERY_ALIGNED: [f64; 2] = [1e-7; 2];
const ARTILLERY_STANDING: f64 = 0.05;
/// ArcProbeQueue: an arc may end early only on its last chord, near the target.
const ARC_CHORD_SECONDS: f64 = 0.2;
const ARC_SLOP_METRES: f64 = 7.;
/// Steering above this share of a full turn is a bend, taken within the radius.
const BEND: f64 = 0.3;
const BEND_RADIUS: f64 = 9.;
/// Cautious stopping distance of a crew which lets go of the throttle.
const REACTION_SECONDS: f64 = 0.3;
const BRAKING: f64 = 6.;
/// How a hull without throttle slows down, and how long it may seek the exact
/// place behind cover: rules of our own, for the source stops 4.5 m before it.
const COASTING: f64 = 1.5;
const SETTLE_SECONDS: f64 = 4.;
/// Within this distance it turns on the spot and then rolls straight, backwards
/// if that needs less turning. The source steers a full circle instead.
const SHUNT_METRES: f64 = 14.;
const SHUNT_ANGLE: f64 = 0.3;
const SHUNT_ARRIVAL: f64 = 0.7;
/// A crew settles for a fight after the first time and rises after the second,
/// but it does not crawl farther than this in siege mode.
const SIEGE_ENABLE_SECONDS: f64 = 0.3;
const SIEGE_DISABLE_SECONDS: f64 = 0.8;
const SIEGE_LONG_TRAVEL: f64 = 35.;
/// An ally whose middle is farther than this from the gun's line is beside it.
const ALLY_RADIUS: f64 = 8.;

pub fn owner(vehicle: u32) -> u64 {
    CREWS | u64::from(vehicle)
}

/// Scenario X/Z waypoints driven in a loop with a halt at each one.
#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Patrol {
    pub route: Vec<[f64; 2]>,
    pub halt_seconds: f64,
}

/// One lane of the navigation graph, fought along by the tactics.
#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Advance {
    pub team: u8,
    /// Without one the team divides its lanes when the battle starts.
    #[serde(default)]
    pub lane: Option<String>,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(untagged)]
pub enum Orders {
    Patrol(Patrol),
    Advance(Advance),
}

impl Orders {
    pub fn validate(&self) -> Result<(), &'static str> {
        match self {
            Self::Patrol(patrol)
                if patrol.route.is_empty()
                    || !patrol.route.iter().flatten().all(|value| value.is_finite())
                    || !patrol.halt_seconds.is_finite()
                    || patrol.halt_seconds < 0. =>
            {
                Err("invalid target orders")
            }
            _ => Ok(()),
        }
    }
}

/// The living enemy at which a crew aims, while its team knows the place.
#[derive(Clone, Copy)]
pub struct Enemy<'a> {
    pub vehicle: &'a Target,
    pub velocity: Vec3,
}

/// What one crew sees around it in one tick.
#[derive(Clone, Copy, Default)]
pub struct Around<'a> {
    pub enemy: Option<Enemy<'a>>,
    /// Every vehicle and wreck which its hull can meet.
    pub neighbours: &'a [Obstacle],
    /// Living vehicles of its own team, without itself.
    pub allies: &'a [&'a Target],
    /// Dead vehicles, which stop every round.
    pub wrecks: &'a [&'a Target],
}

struct PatrolDriver {
    patrol: Patrol,
    waypoint: usize,
    halt: f64,
    closest: f64,
    blocked: f64,
}

/// Movement of a crew with a lane: decide, find the way, steer.
struct LaneDriver {
    graph: Arc<Graph>,
    commander: Commander,
    follower: Follower,
    driver: Driver,
    clock: f64,
    decided: Option<Order>,
    /// The place of a cover manoeuvre where it stands now, and since when.
    settling: Option<(Vec3, f64)>,
    /// Gates of the lane which this crew was given at the start.
    own: Vec<Vec3>,
    /// A lane which its team lent it.
    lent: Option<String>,
}

enum Helm {
    Patrol(PatrolDriver),
    Lane(Box<LaneDriver>),
}

pub struct Opponent {
    helm: Helm,
    team: u8,
    profile: Option<Profile>,
    /// The enemy of a patrol; on a lane the order names it.
    focus: Option<u32>,
    skill: Skill,
    /// Fires over obstacles at whatever its team sees, and only while standing.
    artillery: bool,
    gunnery: Gunnery,
    bloom: Bloom,
    signals: Option<u32>,
    sequence: u64,
    held: f64,
    laying: f64,
    opening: bool,
    error: Option<(u64, AimError)>,
    shots: u64,
    /// Wish for siege mode and how long it has held.
    siege: (bool, f64),
    surveys: usize,
}

/// Whether the scenery leaves the line from one gun to another vehicle open.
pub fn open(own: &Target, enemy: &Target, scene: &CollisionScene, wrecks: &[&Target]) -> bool {
    own.muzzle_ray()
        .is_ok_and(|(origin, _)| line_open(origin, enemy.center(), scene, wrecks))
}

/// Whether neither scenery nor a wreck stops a round on this line.
pub fn line_open(start: Vec3, end: Vec3, scene: &CollisionScene, wrecks: &[&Target]) -> bool {
    let line = end - start;
    let length = line.length();
    let clear = matches!(scene.shell_raycast(start, end), Ok(Trace::Clear));
    clear && length > 0. && {
        let direction = line * (1. / length);
        !wrecks
            .iter()
            .any(|wreck| crosses(wreck, start, direction, length))
    }
}

/// Whether a straight round of this length meets the vehicle.
fn crosses(vehicle: &Target, start: Vec3, direction: Vec3, length: f64) -> bool {
    let beside = |middle: Vec3| {
        let offset = middle - start;
        let along = offset.dot(direction);
        along > 0.
            && along < length + ALLY_RADIUS
            && (offset - direction * along).length() < ALLY_RADIUS
    };
    let mut pieces = vehicle.debris().iter().map(|body| Vec3(body.position));
    (beside(vehicle.center()) || pieces.any(beside))
        && vehicle
            .first_contact(Chord {
                start,
                direction,
                length,
            })
            .is_some()
}

/// Whether the scenery leaves this parabola open up to the target.
fn arc_clear(scene: &CollisionScene, arc: [Vec3; 3], seconds: f64, target: Vec3) -> bool {
    let [origin, velocity, acceleration] = arc;
    match scene.shell_ballistic(origin, velocity, acceleration, seconds) {
        Ok(Trace::Clear) => true,
        Ok(Trace::Hit { hit }) => {
            let chords = (seconds / ARC_CHORD_SECONDS).ceil();
            hit.fraction() * chords >= chords - 1.
                && (hit.position() - target).length() <= ARC_SLOP_METRES
        }
        _ => false,
    }
}

/// Side and pace signals; the native drive has no partial throttle.
fn signals(throttle: f64, turn: f64) -> u32 {
    let drive = if throttle > 0.01 {
        FORWARD
    } else if throttle < -0.01 {
        BACKWARD
    } else {
        0
    };
    drive
        | if turn.abs() <= STEER_ERROR / driver::FULL_TURN {
            0
        } else if turn > 0. {
            RIGHT
        } else {
            LEFT
        }
}

/// The driver's ground probe: the baked corridor of one graph edge, and the
/// world itself where that corridor has no answer.
struct Ground<'a> {
    graph: &'a Graph,
    follower: &'a Follower,
    scene: &'a CollisionScene,
    body: &'a Session,
    hull: Obstacle,
}

impl Surroundings for Ground<'_> {
    fn clear(&self, yaw: f64, bound: Option<f64>) -> bool {
        let (graph, position) = (self.graph, self.hull.position);
        let reach = bound.unwrap_or(f64::INFINITY).min(graph.cell_size());
        let end = position + Vec3([yaw.sin(), 0., yaw.cos()]) * reach;
        if graph.supports(position) && !graph.wades(position) {
            let ford = self.follower.admits_ford(graph, position, yaw);
            let mask = MOTION_HAZARDS | if ford { 0 } else { SHALLOW };
            if graph.motion_hazard(position, end, mask) {
                return false;
            }
            if graph.segment_clear(position, end) {
                return true;
            }
        }
        !graph.motion_hazard(position, end, DEEP_WATER)
            && self.body.path_clear(self.scene, yaw, reach)
    }

    fn fits(&self, yaw: f64) -> bool {
        self.graph
            .hull_fits(self.hull.position, yaw, self.hull.half)
    }
}

/// The straight way to a place close by.
fn shunt(ground: &Ground, neighbours: &[Obstacle], goal: Vec3) -> Option<Steering> {
    let hull = ground.hull;
    let left = distance(hull.position, goal);
    if left <= SHUNT_ARRIVAL || left > SHUNT_METRES {
        return None;
    }
    let way = goal - hull.position;
    let course = way.0[0].atan2(way.0[2]);
    let stands = |v: &Obstacle| {
        Obstacle {
            yaw: course,
            position: goal,
            ..hull
        }
        .overlaps(v)
    };
    if !ground.graph.segment_clear(hull.position, goal)
        || !ground.clear(course, Some(left))
        || neighbours.iter().any(stands)
    {
        return None;
    }
    let ahead = wrap(course - hull.yaw);
    let back = ahead.abs() > FRAC_PI_2;
    let error = if back { wrap(ahead + PI) } else { ahead };
    let rolls = error.abs() < SHUNT_ANGLE;
    let sense = if back { -1. } else { 1. };
    Some(Steering {
        throttle: if rolls { sense } else { 0. },
        // A hull turns the other way while it reverses.
        turn: (error / driver::FULL_TURN).clamp(-1., 1.) * if rolls { sense } else { 1. },
        yaw: hull.yaw + error,
        action: Action::Drive,
    })
}

impl LaneDriver {
    /// `bearing` is the turn which the gun needs from the hull, if any.
    #[allow(clippy::too_many_arguments)]
    fn drive(
        &mut self,
        seconds: f64,
        own: &Target,
        body: &Session,
        neighbours: &[Obstacle],
        bearing: Option<f64>,
        scene: &CollisionScene,
    ) -> u32 {
        self.clock += seconds;
        let Some(order) = self.decided else {
            return 0;
        };
        let pose = own.pose();
        let position = pose.position;
        let velocity = body.velocity();
        let speed = velocity.0[0] * pose.yaw.sin() + velocity.0[2] * pose.yaw.cos();
        let left = distance(position, order.goal);
        let holds = order.hold && !(order.mode.covers() && self.settles(order.goal, left));
        let target = self.follower.target(
            &self.graph,
            &Request {
                current: position,
                goal: order.goal,
                key: order.key,
                anchor: order.anchor,
                speed,
                moving: !holds,
            },
            self.clock,
        );
        let hull = Obstacle {
            position,
            yaw: pose.yaw,
            half: body.half_extents(),
        };
        let ground = Ground {
            graph: &self.graph,
            follower: &self.follower,
            scene,
            body,
            hull,
        };
        let shunt = shunt(&ground, neighbours, order.goal);
        let waits =
            left > navigation::DIRECT_METRES && distance(position, target) <= ARRIVAL_RADIUS;
        let steering = if waits && !holds {
            Steering::default()
        } else if let Some(steering) = shunt.filter(|_| order.mode.covers() && !holds) {
            steering
        } else {
            self.driver.drive(&driver::Situation {
                hull,
                target,
                neighbours,
                surroundings: &ground,
                moving: !holds,
                turning: body.turning_radius(),
                seconds,
            })
        };
        if body.met_scenery() && steering.throttle != 0. {
            let travel = pose.yaw + if speed < 0. { PI } else { 0. };
            let ahead = Vec3([travel.sin(), 0., travel.cos()]) * self.graph.cell_size();
            self.follower
                .report_blocked(&self.graph, position, position + ahead, self.clock);
        }
        // Beside its goal a standing hull has no heading left to take: turning
        // after the point it stands on only makes it creep around that point.
        let ahead =
            Some(order.goal).filter(|&goal| distance(position, goal) > navigation::DIRECT_METRES);
        let turn = match order.face.or(ahead) {
            _ if steering.action != Action::Arrived => steering.turn,
            Some(point) => driver::face(pose.yaw, position, point),
            None => 0.,
        };
        // A hull getting itself clear of something does not turn for its gun, and
        // artillery takes its position before it fights. A defender drives on, and
        // so does a crew which a player called.
        let driving = matches!(order.mode, Mode::Deploy | Mode::Defend)
            || order.mode.called()
            || (order.mode.covers() && !holds);
        match bearing.filter(|_| !driving) {
            Some(turn) if matches!(steering.action, Action::Arrived | Action::Drive) => {
                signals(0., turn)
            }
            _ => {
                let mut pace = self.pace(order.mode, turn, pose, speed, body);
                if order.mode.covers() {
                    pace = pace.min((2. * COASTING * left).sqrt());
                }
                let coasts = steering.throttle * speed > 0. && speed.abs() > pace;
                signals(if coasts { 0. } else { steering.throttle }, turn)
            }
        }
    }

    /// Whether a vehicle in cover still rolls on to the exact place.
    fn settles(&mut self, goal: Vec3, left: f64) -> bool {
        let known = self.settling.filter(|(place, _)| *place == goal);
        let (_, since) = *self.settling.insert(known.unwrap_or((goal, self.clock)));
        left > SHUNT_ARRIVAL && self.clock - since < SETTLE_SECONDS
    }

    /// The same question before the next decision.
    fn rolls(&self, position: Vec3) -> bool {
        let Some(order) = self.decided.filter(|order| order.mode.covers()) else {
            return false;
        };
        let since = self.settling.filter(|(place, _)| *place == order.goal);
        distance(position, order.goal) > SHUNT_ARRIVAL
            && since.is_none_or(|(_, since)| self.clock - since < SETTLE_SECONDS)
    }

    /// The native drive knows only full throttle, so a crew which wants less
    /// lets go of it above its pace. The shares are the source's throttles;
    /// slowing down for a bend, and where the ground ends within the stopping
    /// distance, is a rule of our own against machines which slide off the road.
    fn pace(&self, mode: Mode, turn: f64, pose: Pose, speed: f64, body: &Session) -> f64 {
        let share = match mode {
            Mode::Advance => 0.72,
            Mode::Flank => 0.78,
            Mode::TakeCover => 0.72,
            Mode::CoverPeek => 0.56,
            _ => 1.,
        };
        let full = body.full_speed();
        let pace = if full > 0. {
            full * share
        } else {
            f64::INFINITY
        };
        let position = pose.position;
        let stop = speed * REACTION_SECONDS + speed * speed / (2. * BRAKING);
        let end = position + Vec3([pose.yaw.sin(), 0., pose.yaw.cos()]) * stop;
        let ends =
            speed > 0. && self.graph.supports(position) && !self.graph.segment_clear(position, end);
        if (ends || turn.abs() > BEND) && body.traverse() > 0. {
            pace.min(BEND_RADIUS * body.traverse())
        } else {
            pace
        }
    }
}

impl Opponent {
    /// `Orders::Advance` needs the profile and the graph besides its own names;
    /// a patrol takes only its class from the profile.
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        team: u8,
        orders: Orders,
        gunnery: Gunnery,
        profile: Option<Profile>,
        graph: Option<Arc<Graph>>,
        id: u32,
        skill: Skill,
        random: &mut Random,
    ) -> Result<Self, &'static str> {
        orders.validate()?;
        gunnery.validate()?;
        let artillery = profile.as_ref().is_some_and(Profile::artillery);
        let helm = match orders {
            Orders::Patrol(patrol) => Helm::Patrol(PatrolDriver {
                patrol,
                waypoint: 0,
                halt: 0.,
                closest: f64::INFINITY,
                blocked: 0.,
            }),
            Orders::Advance(Advance { lane: name, .. }) => {
                let (profile, graph) = profile
                    .clone()
                    .zip(graph)
                    .ok_or("target_profile_required")?;
                profile.validate()?;
                let name = name.or_else(|| Some(graph.lanes(team).first()?.id.clone()));
                let name = name.ok_or("crew_requires_lane")?;
                let lane = graph.lane(team, &name).ok_or("unknown_target_lane")?;
                let enemy_base = graph.base(3 - team);
                let objectives = graph.capture_stands().map(|[first, second]| {
                    if team == 1 {
                        [first, second]
                    } else {
                        [second, first]
                    }
                });
                Helm::Lane(Box::new(LaneDriver {
                    own: lane.clone(),
                    lent: None,
                    commander: Commander::new(
                        id, skill, profile, lane, enemy_base, objectives, random,
                    ),
                    follower: Follower::new(if id % 2 == 1 { 1. } else { -1. }),
                    driver: Driver::default(),
                    graph,
                    clock: 0.,
                    decided: None,
                    settling: None,
                }))
            }
        };
        Ok(Self {
            helm,
            team,
            profile,
            focus: None,
            skill,
            artillery,
            gunnery,
            bloom: Bloom::default(),
            signals: None,
            sequence: 0,
            held: 0.,
            laying: 0.,
            opening: true,
            error: None,
            shots: 0,
            siege: (false, 0.),
            surveys: 0,
        })
    }

    pub fn artillery(&self) -> bool {
        self.artillery
    }

    /// The enemy at which this crew aims.
    pub fn focus(&self) -> Option<u32> {
        match &self.helm {
            Helm::Lane(lane) => lane.decided.and_then(|order| order.target),
            Helm::Patrol(_) => self.focus,
        }
    }

    /// This crew as its team weighs it.
    pub fn member(&self, own: &Target, body: &Session, lane: Option<usize>) -> Member {
        let gun = body.gun_state();
        let profile = self.profile.as_ref();
        let class_tag = profile.map_or("", |profile| &profile.class_tag);
        Member {
            id: own.id,
            position: own.pose().position,
            health: own.health_share(),
            speed: body.full_speed(),
            skill: self.skill,
            class: Class::of(class_tag),
            class_tag: class_tag.into(),
            roles: profile.map_or_else(Default::default, |profile| profile.roles.clone()),
            desired: profile.map_or(0., Profile::desired),
            lane,
            // A patrol keeps its route whatever happens to a base.
            mobile: matches!(self.helm, Helm::Lane(_)) && own.critical().mobile(),
            ready: gun.is_some_and(|gun| gun.fires()),
            armed: gun.is_some_and(|gun| gun.armed()),
            engagement: match (&self.helm, profile) {
                (Helm::Lane(_), Some(profile)) => profile.engagement(),
                _ => f64::INFINITY,
            },
            damage: gun.map_or(0., |gun| gun.shell().impact.damage),
            cover: self.cover().and_then(|cover| cover.target()),
        }
    }

    fn cover(&self) -> Option<&Cover> {
        match &self.helm {
            Helm::Lane(lane) => Some(&lane.commander.cover),
            Helm::Patrol(_) => None,
        }
    }

    /// The place behind which this crew stands or goes.
    pub fn taken(&self) -> Option<(i32, i32)> {
        self.cover()?.taken()
    }

    /// The enemy against whom cover may help this crew now.
    pub fn seeks_cover(&self) -> Option<u32> {
        let order = self.order().filter(|_| !self.artillery)?;
        let fights = matches!(order.mode, Mode::Engage | Mode::Advance) && order.fire;
        let flees = matches!(
            order.mode,
            Mode::UnderFire | Mode::LowHealth | Mode::Crossfire
        );
        let target = order.target?;
        ((fights || flees || order.mode.covers()) && self.cover()?.interested(target))
            .then_some(target)
    }

    /// Look around for places behind something; the first threat is that enemy.
    pub fn survey(
        &mut self,
        own: &Target,
        body: &Session,
        threats: &[&Target],
        allies: &[Vec3],
        wrecks: &[&Target],
        scene: &CollisionScene,
    ) {
        let (Some(enemy), Some(order)) = (threats.first(), self.order()) else {
            return;
        };
        let Helm::Lane(lane) = &self.helm else {
            return;
        };
        let survey = Survey {
            graph: &lane.graph,
            scene,
            own,
            half: body.half_extents(),
            threats,
            wrecks,
            allies,
            route: order.goal,
            turn: self.surveys,
        };
        let found = survey.run(lane.commander.cover.place(), |hull| {
            self.shoots(hull, body, enemy, scene, wrecks)
        });
        self.surveys += 1;
        if let Helm::Lane(lane) = &mut self.helm {
            lane.commander.cover.learn(enemy.id, found, lane.clock);
        }
    }

    /// The team has decided: take the duty and turn it into an order. `enemy` is
    /// the place of the duty's focus, and whether this gun has a lane to it.
    #[allow(clippy::too_many_arguments)]
    pub fn brief(
        &mut self,
        duty: &Duty,
        enemy: Option<(Vec3, bool)>,
        errand: Option<Errand>,
        own: &Target,
        body: &Session,
        taken: &BTreeSet<(i32, i32)>,
        seen: &BTreeSet<u32>,
    ) {
        self.focus = duty.focus;
        let Helm::Lane(lane) = &mut self.helm else {
            return;
        };
        let pose = own.pose();
        let velocity = body.velocity();
        let focus = duty.focus.zip(enemy);
        let order = lane.commander.decide(
            &Situation {
                position: pose.position,
                yaw: pose.yaw,
                speed: velocity.0[0] * pose.yaw.sin() + velocity.0[2] * pose.yaw.cos(),
                health: own.health_share(),
                gun: body.gun_state().map_or_else(Gun::default, |gun| Gun {
                    shots: self.shots,
                    ready: gun.ready(),
                    bursting: gun.bursting(),
                    follows: gun.follows(),
                    reload: gun.reload_seconds(),
                    rolling: lane.rolls(pose.position),
                }),
                taken,
                seen,
                duty,
                focus: focus.map(|(id, (position, shootable))| Sighting {
                    id,
                    position,
                    shootable,
                }),
            },
            lane.clock,
        );
        lane.decided = Some(errand.map_or(order, |errand| {
            lane.commander.called(order, errand, pose.position)
        }));
    }

    /// Take a place in the line-up which the team has just divided.
    pub fn assign(&mut self, name: &str) {
        if let Helm::Lane(lane) = &mut self.helm {
            if let Some(gates) = lane.graph.lane(self.team, name) {
                lane.own = gates.clone();
                lane.commander.follow(gates);
            }
        }
    }

    /// Follow a lane which the team lends, or return to the own one.
    pub fn follow(&mut self, lent: Option<&str>) {
        if let Helm::Lane(lane) = &mut self.helm {
            if lane.lent.as_deref() != lent {
                let gates = lent.and_then(|name| lane.graph.lane(self.team, name));
                lane.commander
                    .follow(gates.unwrap_or_else(|| lane.own.clone()));
                lane.lent = lent.map(str::to_owned);
            }
        }
    }

    /// A hostile round took this share of the full health.
    pub fn wounded(&mut self, share: f64, random: &mut Random) {
        if let Helm::Lane(lane) = &mut self.helm {
            lane.commander.wounded(share, lane.clock, random);
        }
    }

    /// What the tactics want now; absent for a patrol.
    pub fn order(&self) -> Option<Order> {
        match &self.helm {
            Helm::Lane(lane) => lane.decided,
            Helm::Patrol(_) => None,
        }
    }
}

impl PatrolDriver {
    fn next_leg(&mut self, halt: f64) {
        self.waypoint = (self.waypoint + 1) % self.patrol.route.len();
        self.halt = halt;
        self.closest = f64::INFINITY;
        self.blocked = 0.;
    }

    fn drive(&mut self, pose: Pose, seconds: f64) -> u32 {
        if self.halt > 0. {
            self.halt -= seconds;
            return 0;
        }
        let [x, z] = self.patrol.route[self.waypoint];
        let (dx, dz) = (x - pose.position.0[0], z - pose.position.0[2]);
        let distance = dx.hypot(dz);
        if distance <= ARRIVAL_RADIUS {
            self.next_leg(self.patrol.halt_seconds);
            return 0;
        }
        let error = wrap(dx.atan2(dz) - pose.yaw);
        let turn = if error.abs() <= STEER_ERROR {
            0
        } else if error > 0. {
            RIGHT
        } else {
            LEFT
        };
        if error.abs() > PIVOT_ERROR {
            return turn;
        }
        if distance < self.closest - 0.25 {
            self.closest = distance;
            self.blocked = 0.;
        } else {
            self.blocked += seconds;
            if self.blocked > BLOCKED_SECONDS {
                self.next_leg(0.);
                return 0;
            }
        }
        FORWARD | turn
    }
}

impl Opponent {
    /// Whether this gun could lay itself on a hostile vehicle from where it stands.
    pub fn shoots(
        &self,
        own: &Target,
        body: &Session,
        enemy: &Target,
        scene: &CollisionScene,
        wrecks: &[&Target],
    ) -> bool {
        let exact = AimError::default();
        self.sees(own, enemy, scene, wrecks)
            && self
                .aims(own, body, enemy, Vec3::default(), exact, scene)
                .is_some()
    }

    /// Artillery fires over what it cannot see through.
    fn sees(
        &self,
        own: &Target,
        enemy: &Target,
        scene: &CollisionScene,
        wrecks: &[&Target],
    ) -> bool {
        self.artillery || open(own, enemy, scene, wrecks)
    }

    /// Raw local gun angles for a lead shot which this gun can lay. Artillery also
    /// needs one of its two arcs to clear the scenery.
    fn aims(
        &self,
        own: &Target,
        body: &Session,
        enemy: &Target,
        velocity: Vec3,
        error: AimError,
        scene: &CollisionScene,
    ) -> Option<[f64; 2]> {
        let (origin, _) = own.muzzle_ray().ok()?;
        let shell = body.gun_state()?.shell();
        let point = enemy.center();
        let delta = point - origin;
        let flat = delta.0[0].hypot(delta.0[2]);
        if flat <= 1. {
            return None;
        }
        let [lateral, vertical] =
            self.skill
                .offset(&error, self.gunnery.dispersion_angle, delta.length());
        let aim = point
            + Vec3([
                delta.0[2] / flat * lateral,
                vertical,
                -delta.0[0] / flat * lateral,
            ]);
        let arcs: &[Parabola] = if self.artillery {
            &[Parabola::Low, Parabola::High]
        } else {
            &[Parabola::Low]
        };
        arcs.iter().find_map(|&arc| {
            let (aim, pitch, flight) = gunnery::intercept(
                origin,
                aim,
                velocity * error.lead_scale,
                shell.speed,
                shell.gravity,
                arc,
            )?;
            if shell.speed * flight > shell.max_distance {
                return None;
            }
            let yaw = (aim.0[0] - origin.0[0]).atan2(aim.0[2] - origin.0[2]);
            let direction = Vec3([
                yaw.sin() * pitch.cos(),
                -pitch.sin(),
                yaw.cos() * pitch.cos(),
            ]);
            let angles = own.pose().local_angles(direction).ok()?;
            let parabola = [
                origin,
                direction * shell.speed,
                Vec3([0., -shell.gravity, 0.]),
            ];
            let open =
                || !self.artillery || arc_clear(scene, parabola, flight, enemy.pose().position);
            // A siege vehicle counts what it reaches once it has settled.
            let reached = match body.siege() {
                Some(siege) => siege.definition().reaches(angles[1] + body.present_lean()),
                None => self.gunnery.reaches(angles),
            };
            (reached && open()).then_some(angles)
        })
    }

    /// Whether a round along this ray, or its blast, would meet an ally first.
    fn endangers(&self, body: &Session, ray: &Trigger, enemy: &Target, allies: &[&Target]) -> bool {
        let Some(gun) = body.gun_state() else {
            return false;
        };
        let (place, line) = (enemy.center(), enemy.center() - ray.origin);
        let blast = gun
            .shell()
            .impact
            .explosion
            .map_or(0., |blast| blast.radius);
        allies.iter().any(|ally| {
            let crossed =
                !self.artillery && crosses(ally, ray.origin, ray.direction, line.length());
            crossed || (blast > 0. && (ally.center() - place).length() < blast + ALLY_RADIUS / 2.)
        })
    }

    /// One room tick after physics: steer, lay the gun and perhaps fire. Several
    /// rounds leave only when a running burst owes them.
    /// A refused round stays a local hold; the next tick decides again.
    #[allow(clippy::too_many_arguments)]
    pub fn advance(
        &mut self,
        seconds: f64,
        body: &mut Session,
        own: &mut Target,
        around: Around,
        scene: &CollisionScene,
        random: &mut Random,
        projectiles: &mut Projectiles,
    ) -> Vec<Shot> {
        let mut shots = Vec::new();
        if !own.alive() {
            return shots;
        }
        let factors = own.factors();
        let settled = body.siege().is_some_and(|siege| siege.enabled());
        let active = if settled {
            self.gunnery.sieged()
        } else {
            self.gunnery.clone()
        };
        let gunnery = active.impaired(&factors);
        let pose = own.pose();
        let visible = around
            .enemy
            .filter(|enemy| self.sees(own, enemy.vehicle, scene, around.wrecks));
        let wanted = visible.and_then(|enemy| {
            self.held += seconds;
            self.laying += seconds;
            let epoch = gunnery::bias_epoch(self.held);
            let error = match self.error {
                Some((current, error)) if current == epoch => error,
                _ => random.aim_error(self.skill.lead_error),
            };
            self.error = Some((epoch, error));
            self.aims(own, body, enemy.vehicle, enemy.velocity, error, scene)
        });
        let shootable = wanted.is_some();
        // A gun with a narrow arc needs its hull to face what it shoots at.
        let bearing = wanted.and_then(|angles| gunnery.hull_turn(angles[0]));
        let signals = match &mut self.helm {
            // Driving on would turn such a gun away again before it has fired, and
            // artillery fires only while it stands.
            Helm::Patrol(_) if shootable && (gunnery.limited() || self.artillery) => {
                bearing.map_or(0, |turn| signals(0., turn))
            }
            Helm::Patrol(patrol) => patrol.drive(pose, seconds),
            Helm::Lane(lane) => lane.drive(seconds, own, body, around.neighbours, bearing, scene),
        };
        if self.signals != Some(signals) {
            self.sequence += 1;
            if body
                .input(body.owner, body.generation, self.sequence, signals, true)
                .is_ok()
            {
                self.signals = Some(signals);
            }
        }
        self.settle(seconds, body, own, wanted);
        let current = [pose.turret_yaw, pose.gun_pitch];
        let angles = wanted.map_or(current, |wanted| gunnery.slew(current, wanted, seconds));
        own.lay(angles);
        let [speed, rotation] = body.motion_rates();
        self.bloom.advance(
            &gunnery,
            factors.dispersion,
            seconds,
            [
                speed,
                rotation,
                wrap(angles[0] - current[0]).abs() / seconds,
            ],
        );
        // An admitted burst goes on along the present barrel, seen target or not.
        while body.gun_state().is_some_and(|gun| gun.burst_due()) {
            if let Ok(trigger) = self.trigger(own, &active) {
                body.follow_burst(trigger);
            }
            if let Some(shot) = body.continue_burst(random, projectiles) {
                self.bloom.shot(&gunnery, factors.dispersion, shot.last());
                shots.push(shot);
            }
        }
        let Some(wanted) = wanted else {
            return shots;
        };
        let aligned = if self.artillery {
            ARTILLERY_ALIGNED
        } else {
            ALIGNED
        };
        if wrap(wanted[0] - angles[0]).abs() > aligned[0]
            || (wanted[1] - angles[1]).abs() > aligned[1]
            || (self.artillery && speed.abs() > ARTILLERY_STANDING)
            || !self
                .skill
                .may_fire(self.held, self.laying, self.bloom.factor, self.opening)
            || !body.gun_state().is_some_and(|gun| gun.ready())
            || body.siege().is_some_and(|siege| siege.switching())
            || self.order().is_some_and(|order| !order.fire)
        {
            return shots;
        }
        let (Ok(trigger), Some(gun)) = (self.trigger(own, &active), body.gun_state()) else {
            return shots;
        };
        if visible.is_some_and(|enemy| self.endangers(body, &trigger, enemy.vehicle, around.allies))
        {
            return shots;
        }
        self.shots += 1;
        let selected = gun.selected();
        if let Ok(shot) = body.fire(
            body.owner,
            body.generation,
            self.shots,
            selected,
            trigger,
            random.sample(),
            projectiles,
        ) {
            self.bloom.shot(&gunnery, factors.dispersion, shot.last());
            self.opening = false;
            self.laying = 0.;
            shots.push(shot);
        }
        shots
    }

    /// `_update_bot_siege_intent`: settle down to shoot, and rise for a long way.
    fn settle(&mut self, seconds: f64, body: &mut Session, own: &Target, wanted: Option<[f64; 2]>) {
        let Some(siege) = body.siege().copied() else {
            return;
        };
        let pose = own.pose();
        body.lay(wanted.map(|[yaw, pitch]| {
            let level = pitch.cos();
            let local = Vec3([yaw.sin() * level, -pitch.sin(), yaw.cos() * level]);
            crate::siege::Laying {
                direction: pose.vector(local),
                // The crew turns its hull itself.
                turns: false,
            }
        }));
        let far = self.order().is_some_and(|order| {
            !order.hold && distance(pose.position, order.goal) > SIEGE_LONG_TRAVEL
        });
        let desired = wanted.is_some() && !far;
        if desired != self.siege.0 {
            self.siege = (desired, 0.);
            return;
        }
        if siege.switching() || desired == siege.enabled() {
            self.siege.1 = 0.;
            return;
        }
        self.siege.1 += seconds;
        let patience = if desired {
            SIEGE_ENABLE_SECONDS
        } else {
            SIEGE_DISABLE_SECONDS
        };
        if self.siege.1 >= patience && !body.gun_state().is_some_and(|gun| gun.bursting()) {
            self.siege.1 = 0.;
            // A dead engine keeps the present mode.
            let _ = body.request_siege(desired, own.critical());
        }
    }

    /// The present barrel and circle of this crew's gun.
    fn trigger(&self, own: &Target, active: &Gunnery) -> Result<Trigger, &'static str> {
        let (origin, direction) = own.muzzle_ray()?;
        Ok(Trigger {
            origin,
            direction,
            dispersion_angle: active.dispersion_angle * self.bloom.factor,
        })
    }
}

#[cfg(test)]
#[path = "opponent_tests.rs"]
mod tests;
