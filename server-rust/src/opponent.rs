//! Development crew for the physical target. It drives with a player's own
//! movement signals, over an explicit patrol or a lane of the baked navigation
//! graph under `tactics`, and fires the same gun owner.
use crate::collision::{CollisionScene, Trace};
use crate::dispersion::Random;
use crate::driver::{self, ARRIVAL_RADIUS, Action, Driver, Obstacle, Steering, Surroundings};
use crate::geometry::Vec3;
use crate::gun::{Shot, Trigger};
use crate::gunnery::{self, AimError, Arc as Parabola, Bloom, Gunnery, LEAD_ERROR, wrap};
use crate::navigation::{
    self, DEEP_WATER, Follower, Graph, MOTION_HAZARDS, Request, SHALLOW, distance,
};
use crate::projectile::Projectiles;
use crate::shot_geometry::Pose;
use crate::tactics::{Commander, DECISION_SECONDS, Mode, Order, Profile, Sighting, Situation};
use crate::tank::Session;
use crate::target::Target;
use serde::{Deserialize, Serialize};
use std::{f64::consts::PI, sync::Arc};

/// Trusted player ids start at one, so this never names a connected player.
pub const OWNER: u64 = 0;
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

/// Scenario X/Z waypoints driven in a loop with a halt at each one.
#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Patrol {
    pub route: Vec<[f64; 2]>,
    pub halt_seconds: f64,
}

/// One lane of the navigation graph, fought along by the regular tactics.
#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Advance {
    pub team: u8,
    pub lane: String,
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

/// The controlled vehicle as the opponent's gunner sees it.
pub struct Enemy<'a> {
    pub vehicle: &'a Target,
    pub velocity: Vec3,
    /// Known to this crew: detected now or within the spotting memory.
    pub spotted: bool,
    /// Inside the circle of this crew's own base.
    pub invades: bool,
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
    decided: Option<(f64, Order)>,
}

enum Helm {
    Patrol(PatrolDriver),
    Lane(Box<LaneDriver>),
}

pub struct Opponent {
    helm: Helm,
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

impl LaneDriver {
    /// `bearing` is the turn which the gun needs from the hull, if any.
    #[allow(clippy::too_many_arguments)]
    fn drive(
        &mut self,
        seconds: f64,
        own: &Target,
        body: &Session,
        enemy: &Enemy,
        shootable: bool,
        bearing: Option<f64>,
        scene: &CollisionScene,
    ) -> u32 {
        self.clock += seconds;
        let pose = own.pose();
        let position = pose.position;
        let velocity = body.velocity();
        let speed = velocity.0[0] * pose.yaw.sin() + velocity.0[2] * pose.yaw.cos();
        let order = match self.decided {
            Some((at, order)) if self.clock - at < DECISION_SECONDS => order,
            _ => {
                let order = self.commander.decide(
                    &Situation {
                        position,
                        yaw: pose.yaw,
                        speed,
                        health: own.health_share(),
                        weapon_ready: body.gun_state().is_some_and(|gun| gun.ready()),
                        mobile: own.critical().mobile(),
                        invaded: enemy.invades,
                        enemy: Some(Sighting {
                            position: enemy.vehicle.pose().position,
                            visible: enemy.spotted,
                            shootable,
                        }),
                    },
                    self.clock,
                );
                self.decided = Some((self.clock, order));
                order
            }
        };
        let target = self.follower.target(
            &self.graph,
            &Request {
                current: position,
                goal: order.goal,
                key: order.key,
                anchor: order.anchor,
                speed,
                moving: !order.hold,
            },
            self.clock,
        );
        let hull = Obstacle {
            position,
            yaw: pose.yaw,
            half: body.half_extents(),
        };
        let waits = distance(position, order.goal) > navigation::DIRECT_METRES
            && distance(position, target) <= ARRIVAL_RADIUS;
        let steering = if waits && !order.hold {
            Steering::default()
        } else {
            self.driver.drive(&driver::Situation {
                hull,
                target,
                neighbour: Some(Obstacle {
                    position: enemy.vehicle.pose().position,
                    yaw: enemy.vehicle.pose().yaw,
                    // Both vehicles mount the same selection.
                    half: hull.half,
                }),
                surroundings: &Ground {
                    graph: &self.graph,
                    follower: &self.follower,
                    scene,
                    body,
                    hull,
                },
                moving: !order.hold,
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
        // artillery takes its position before it fights. A defender drives on.
        match bearing.filter(|_| !matches!(order.mode, Mode::Deploy | Mode::Defend)) {
            Some(turn) if matches!(steering.action, Action::Arrived | Action::Drive) => {
                signals(0., turn)
            }
            _ => signals(steering.throttle, turn),
        }
    }
}

impl Opponent {
    /// `Orders::Advance` needs the profile and the graph besides its own names;
    /// a patrol takes only its class from the profile.
    pub fn new(
        orders: Orders,
        gunnery: Gunnery,
        profile: Option<Profile>,
        graph: Option<Arc<Graph>>,
        id: u32,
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
            Orders::Advance(Advance { team, lane: name }) => {
                let (profile, graph) = profile.zip(graph).ok_or("target_profile_required")?;
                profile.validate()?;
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
                    commander: Commander::new(id, profile, lane, enemy_base, objectives, random),
                    follower: Follower::new(if id % 2 == 1 { 1. } else { -1. }),
                    driver: Driver::default(),
                    graph,
                    clock: 0.,
                    decided: None,
                }))
            }
        };
        Ok(Self {
            helm,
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
        })
    }

    /// The side this crew fights for. A patrol stands against the players' first team.
    pub fn team(orders: Option<&Orders>) -> u8 {
        match orders {
            Some(Orders::Advance(advance)) => advance.team,
            _ => 2,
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
            Helm::Lane(lane) => lane.decided.map(|(_, order)| order),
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
    /// Raw local gun angles for a lead shot which this gun can lay. Artillery also
    /// needs one of its two arcs to clear the scenery.
    fn solve(
        &mut self,
        own: &Target,
        body: &Session,
        enemy: &Enemy,
        scene: &CollisionScene,
        random: &mut Random,
    ) -> Option<[f64; 2]> {
        let (origin, _) = own.muzzle_ray().ok()?;
        let shell = body.gun_state()?.shell();
        let point = enemy.vehicle.center();
        let delta = point - origin;
        let flat = delta.0[0].hypot(delta.0[2]);
        if flat <= 1. {
            return None;
        }
        let epoch = gunnery::bias_epoch(self.held);
        let error = match self.error {
            Some((current, error)) if current == epoch => error,
            _ => random.aim_error(LEAD_ERROR),
        };
        self.error = Some((epoch, error));
        let [lateral, vertical] = error.offset(self.gunnery.dispersion_angle, delta.length());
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
                enemy.velocity * error.lead_scale,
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
            let open = || {
                !self.artillery || arc_clear(scene, parabola, flight, enemy.vehicle.pose().position)
            };
            (self.gunnery.reaches(angles) && open()).then_some(angles)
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
        enemy: Enemy,
        scene: &CollisionScene,
        random: &mut Random,
        projectiles: &mut Projectiles,
    ) -> Vec<Shot> {
        let mut shots = Vec::new();
        if !own.alive() {
            return shots;
        }
        let factors = own.factors();
        let gunnery = self.gunnery.impaired(&factors);
        let pose = own.pose();
        let engaged = enemy.vehicle.alive();
        let visible = engaged
            && enemy.spotted
            && (self.artillery
                || own.muzzle_ray().is_ok_and(|(origin, _)| {
                    matches!(
                        scene.shell_raycast(origin, enemy.vehicle.center()),
                        Ok(Trace::Clear)
                    )
                }));
        let wanted = if visible {
            self.held += seconds;
            self.laying += seconds;
            self.solve(own, body, &enemy, scene, random)
        } else {
            None
        };
        let shootable = wanted.is_some();
        // A gun with a narrow arc needs its hull to face what it shoots at.
        let bearing = wanted.and_then(|angles| gunnery.hull_turn(angles[0]));
        let signals = match &mut self.helm {
            _ if !engaged => 0,
            // Driving on would turn such a gun away again before it has fired, and
            // artillery fires only while it stands.
            Helm::Patrol(_) if shootable && (gunnery.limited() || self.artillery) => {
                bearing.map_or(0, |turn| signals(0., turn))
            }
            Helm::Patrol(patrol) => patrol.drive(pose, seconds),
            Helm::Lane(lane) => lane.drive(seconds, own, body, &enemy, shootable, bearing, scene),
        };
        if self.signals != Some(signals) {
            self.sequence += 1;
            if body
                .input(OWNER, body.generation, self.sequence, signals, true)
                .is_ok()
            {
                self.signals = Some(signals);
            }
        }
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
            if let Ok(trigger) = self.trigger(own) {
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
            || !gunnery::may_fire(self.held, self.laying, self.bloom.factor, self.opening)
            || !body.gun_state().is_some_and(|gun| gun.ready())
            || self.order().is_some_and(|order| !order.fire)
        {
            return shots;
        }
        let (Ok(trigger), Some(gun)) = (self.trigger(own), body.gun_state()) else {
            return shots;
        };
        self.shots += 1;
        let selected = gun.selected();
        if let Ok(shot) = body.fire(
            OWNER,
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

    /// The present barrel and circle of this crew's gun.
    fn trigger(&self, own: &Target) -> Result<Trigger, &'static str> {
        let (origin, direction) = own.muzzle_ray()?;
        Ok(Trigger {
            origin,
            direction,
            dispersion_angle: self.gunnery.dispersion_angle * self.bloom.factor,
        })
    }
}

#[cfg(test)]
#[path = "opponent_tests.rs"]
mod tests;
