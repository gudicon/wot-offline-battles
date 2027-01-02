//! Where a server crew drives and what it faces: a port of the rules of
//! server_bot_ai.BotPlanner which turn one crew's duty into its order.
//!
//! Ranges, personality, route gates, retreats and leases follow that source.
//! The team's choices come from `squad`, and cover manoeuvres from `cover`.
//! Tactical skill is the chance of the crew's rating.
use crate::{
    cover::{Cover, Gun, Need, Step},
    dispersion::Random,
    geometry::Vec3,
    gunnery::Skill,
    navigation::{Key, distance},
    radio::Errand,
    squad::{Duty, SUPPORTED},
};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

/// The global tactics pass of the source.
pub const DECISION_SECONDS: f64 = 1.;
/// bot_gunnery.DEFAULT_RATING; every capability used here starts at zero.
const MODE_DWELL: f64 = 2.;
const RECENT_HIT: f64 = 6.;
const LOW_HEALTH: f64 = 0.18;
const RETREAT_RADIUS: f64 = 6.;
const RETREAT_PROGRESS: f64 = 2.;
const RETREAT_TIMEOUT: f64 = 10.;
const ROUTE_RADIUS: f64 = 13.;
const BATTERY_RADIUS: f64 = 15.;
const STAGING_RADIUS: f64 = 30.;
const SCREEN_RADIUS: f64 = 15.;
/// Cover is worth it a little beyond the range of the gun.
const COVER_REACH: f64 = 1.15;

/// planner.build_vehicle_profile of the mounted vehicle, from the client.
#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Profile {
    pub class_tag: String,
    pub dominant_role: String,
    pub roles: BTreeMap<String, f64>,
    pub desired_range: f64,
    pub fire_range: f64,
    pub armor: f64,
}

impl Profile {
    pub fn validate(&self) -> Result<(), &'static str> {
        let numbers = [self.desired_range, self.fire_range, self.armor];
        if !matches!(
            self.class_tag.as_str(),
            "heavyTank" | "mediumTank" | "lightTank" | "AT-SPG" | "SPG"
        ) || !numbers
            .iter()
            .chain(self.roles.values())
            .all(|value| value.is_finite() && *value >= 0.)
        {
            return Err("invalid_crew_profile");
        }
        Ok(())
    }

    pub fn artillery(&self) -> bool {
        self.class_tag == "SPG"
    }

    fn role(&self, name: &str) -> f64 {
        self.roles.get(name).copied().unwrap_or(0.)
    }

    pub fn desired(&self) -> f64 {
        self.desired_range.max(10.)
    }

    fn fire(&self) -> f64 {
        self.fire_range.max(self.desired())
    }

    /// Range within which a visible enemy stops this vehicle on its way.
    pub fn engagement(&self) -> f64 {
        if self.artillery() {
            return self.desired_range.max(40.).max(self.fire_range.min(2500.));
        }
        let mobility = self.role("scout").max(self.role("flanker"));
        (self.desired_range.max(40.) * 2. + mobility * 300.).clamp(340., 560.)
    }

    fn may_angle(&self) -> bool {
        self.class_tag != "AT-SPG" && (self.armor >= 60. || self.role("brawler") >= 0.55)
    }
}

/// `_personality`: stable traits of one vehicle identity.
#[derive(Default, Clone, Copy, Debug, PartialEq)]
pub struct Personality {
    pub aggression: f64,
    pub caution: f64,
    pub initiative: f64,
    pub teamwork: f64,
    pub adaptability: f64,
    pub patience: f64,
}

impl Personality {
    pub fn of(id: u32) -> Self {
        let value = (u64::from(id) * 1_103_515_245 + 12_345) & 0x7fff_ffff;
        let trait_of = |base: f64, shift: u32, span: u64| {
            ((base + ((value >> shift) % span) as f64 / 100.) * 1000.).round() / 1000.
        };
        Self {
            aggression: trait_of(0.35, 0, 41),
            caution: trait_of(0.25, 8, 41),
            initiative: trait_of(0.25, 20, 61),
            teamwork: trait_of(0.3, 12, 51),
            adaptability: trait_of(0.3, 4, 51),
            patience: trait_of(0.25, 16, 56),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    Route,
    Advance,
    Support,
    Engage,
    Withdraw,
    LowHealth,
    UnderFire,
    /// Out of the lanes of enemies on two sides.
    Crossfire,
    /// To a place behind something, standing there, out of it to fire, and back.
    TakeCover,
    CoverHold,
    CoverPeek,
    CoverReturn,
    /// Around an enemy which another gun keeps busy.
    Flank,
    /// Artillery on its way to its battery position, and standing there.
    Deploy,
    Battery,
    /// Into the circle of the enemy base, which nobody known defends.
    Capture,
    /// Before that base, without the means to enter it.
    Screen,
    Defend,
    /// A player called this crew by radio.
    CalledOn,
    CalledBack,
    CalledToStand,
    CalledHome,
    CalledToSquare,
    CalledToFollow,
}

impl Mode {
    /// A player sends this crew somewhere.
    pub fn called(self) -> bool {
        matches!(
            self,
            Self::CalledOn
                | Self::CalledBack
                | Self::CalledHome
                | Self::CalledToSquare
                | Self::CalledToFollow
        )
    }

    /// A part of one cover manoeuvre.
    pub fn covers(self) -> bool {
        matches!(
            self,
            Self::TakeCover | Self::CoverHold | Self::CoverPeek | Self::CoverReturn
        )
    }

    pub fn name(self) -> &'static str {
        match self {
            Self::Route => "route",
            Self::Advance => "advance_contact",
            Self::Support => "support_hold",
            Self::Engage => "engage",
            Self::Withdraw => "withdraw",
            Self::LowHealth => "low_health_retreat",
            Self::UnderFire => "under_fire_withdraw",
            Self::Crossfire => "crossfire_withdraw",
            Self::Flank => "flank",
            Self::TakeCover => "take_cover",
            Self::CoverHold => "cover_hold",
            Self::CoverPeek => "cover_peek",
            Self::CoverReturn => "cover_return",
            Self::Deploy => "artillery_deploy",
            Self::Battery => "artillery_hold",
            Self::Capture => "base_capture",
            Self::Screen => "base_screen",
            Self::Defend => "base_defense",
            Self::CalledOn => "team_attack",
            Self::CalledBack => "team_turnback",
            Self::CalledToStand => "team_stop",
            Self::CalledHome => "team_back_to_base",
            Self::CalledToSquare => "team_attention_cell",
            Self::CalledToFollow => "team_follow",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Order {
    pub mode: Mode,
    /// The enemy to aim at.
    pub target: Option<u32>,
    pub goal: Vec3,
    pub key: Key,
    /// Where the vehicle joined its lane, until it reaches the first gate.
    pub anchor: Option<Vec3>,
    pub face: Option<Vec3>,
    /// Stand and fight; the hull may only turn.
    pub hold: bool,
    pub fire: bool,
}

/// The focus of this crew, which its team sees now.
#[derive(Clone, Copy, Debug)]
pub struct Sighting {
    pub id: u32,
    pub position: Vec3,
    /// The gun has a clear lane to it.
    pub shootable: bool,
}

#[derive(Clone, Copy, Debug)]
pub struct Situation<'a> {
    pub position: Vec3,
    pub yaw: f64,
    /// Along the hull; negative while reversing.
    pub speed: f64,
    pub health: f64,
    pub gun: Gun,
    pub duty: &'a Duty,
    pub focus: Option<Sighting>,
    /// Places which other crews of the team take now.
    pub taken: &'a BTreeSet<(i32, i32)>,
    /// Enemies which the team sees now.
    pub seen: &'a BTreeSet<u32>,
}

struct Hit {
    at: f64,
    /// Share of the full health.
    damage: f64,
    withdraws: bool,
}

struct Retreat {
    mode: Mode,
    target: Vec3,
    best: f64,
    progress_at: f64,
    /// Final position and facing of a finished withdrawal.
    hold: Option<[Vec3; 2]>,
}

struct Anchor {
    target: u32,
    position: Vec3,
    face: Option<Vec3>,
}

/// `_artillery_anchor`: the gate of the own lane which suits a battery best, a
/// little before the own base. Returns it and the enemy base to face.
fn battery(lane: &[Vec3], enemy_base: Option<Vec3>) -> [Vec3; 2] {
    let (own, end) = (lane[0], lane[lane.len() - 1]);
    let enemy = enemy_base
        .filter(|&base| distance(base, own) >= 1.)
        .unwrap_or(end);
    let axis = enemy - own;
    let length = distance(enemy, own).max(1.);
    let radius = (length * 0.16).clamp(35., 120.);
    let score = |gate: &Vec3| {
        let offset = *gate - own;
        let away = distance(*gate, own);
        let progress = (offset.0[0] * axis.0[0] + offset.0[2] * axis.0[2]) / (length * length);
        let outside = (progress - 0.3).max(-0.12 - progress).max(0.);
        outside * length * 8.
            + (radius * 0.35 - away).max(0.) * 5.
            + (away - radius).abs()
            + (progress - 0.12).abs() * length * 0.2
    };
    let gate = lane.iter().min_by(|a, b| score(a).total_cmp(&score(b)));
    [*gate.unwrap(), enemy]
}

pub struct Commander {
    profile: Profile,
    /// Position and facing of artillery.
    battery: Option<[Vec3; 2]>,
    /// Own and enemy capture circle, on a map which has them.
    objectives: Option<[Vec3; 2]>,
    personality: Personality,
    skill: Skill,
    pub cover: Cover,
    pub(crate) angles: bool,
    mirrored: bool,
    lane: Vec<Vec3>,
    gate: Option<usize>,
    /// The gate this vehicle joined first, and from where.
    join: (usize, Vec3),
    hit: Option<Hit>,
    retreat: Option<Retreat>,
    /// The range mode against one enemy, and since when.
    range: Option<(u32, Mode, f64)>,
    anchor: Option<Anchor>,
    previous: Option<Order>,
    /// The next leg of the lane and the way back, as the last decision saw them.
    passage: Option<(Order, Vec3)>,
}

/// Gates are passed, not visited: also accept the corridor to the next one.
fn passed(position: Vec3, lane: &[Vec3], index: usize) -> bool {
    let gate = lane[index];
    if distance(position, gate) <= ROUTE_RADIUS {
        return true;
    }
    let Some(&next) = lane.get(index + 1) else {
        return false;
    };
    let (along, offset) = (next - gate, position - gate);
    let squared = along.0[0].powi(2) + along.0[2].powi(2);
    if squared <= 1e-6 {
        return false;
    }
    let progress = (offset.0[0] * along.0[0] + offset.0[2] * along.0[2]) / squared;
    progress > 0. && distance(position, gate + along * progress.min(1.)) <= ROUTE_RADIUS
}

impl Commander {
    pub fn new(
        id: u32,
        skill: Skill,
        profile: Profile,
        lane: Vec<Vec3>,
        enemy_base: Option<Vec3>,
        objectives: Option<[Vec3; 2]>,
        random: &mut Random,
    ) -> Self {
        Self {
            battery: profile.artillery().then(|| battery(&lane, enemy_base)),
            objectives,
            cover: Cover::new(skill.chance(0.), random),
            angles: profile.may_angle() && random.uniform() < skill.chance(0.),
            skill,
            profile,
            personality: Personality::of(id),
            mirrored: id % 2 == 1,
            lane,
            gate: None,
            join: (0, Vec3::default()),
            hit: None,
            retreat: None,
            range: None,
            anchor: None,
            previous: None,
            passage: None,
        }
    }

    /// One hostile hit; whether it breaks contact is decided once.
    pub fn wounded(&mut self, share: f64, now: f64, random: &mut Random) {
        self.hit = Some(Hit {
            at: now,
            damage: share,
            withdraws: random.uniform() < self.skill.chance(0.),
        });
    }

    /// `screening` stops the lane one gate before the enemy base.
    fn route(&mut self, view: &Situation, screening: bool) -> Order {
        let end = self.lane.len() - 1;
        let (position, last) = (view.position, end - usize::from(screening && end > 0));
        let index = self.gate.unwrap_or_else(|| {
            let away = |index: &usize| distance(self.lane[*index], position);
            let nearest = (0..=end)
                .min_by(|a, b| away(a).total_cmp(&away(b)))
                .unwrap();
            // Point zero is the own flag behind the line-up.
            let mut index = nearest.max(1).min(last);
            while index < last && away(&index) < 30. {
                index += 1;
            }
            while view.speed > 0.5 && index < last {
                let delta = self.lane[index] - position;
                let bearing = delta.0[0].atan2(delta.0[2]);
                if crate::gunnery::wrap(bearing - view.yaw).abs() <= 1.75 {
                    break;
                }
                index += 1;
            }
            self.join = (index, position);
            index
        });
        let mut index = index.min(last);
        while index < last && passed(position, &self.lane, index) {
            index += 1;
        }
        self.gate = Some(index);
        let joining = self.join.0 == index;
        Order {
            mode: Mode::Route,
            goal: self.lane[index],
            key: if joining {
                Key::Join(index)
            } else {
                Key::Route(index)
            },
            target: None,
            anchor: joining.then_some(self.join.1),
            face: None,
            hold: false,
            fire: false,
        }
    }

    /// Whether the lane brought this crew to the last gate before the enemy base.
    fn staged(&self, position: Vec3) -> bool {
        let screen = self.lane.len().saturating_sub(2);
        self.gate.is_some_and(|gate| gate >= screen)
            && distance(self.lane[screen], position) <= STAGING_RADIUS
    }

    /// The team sends this crew along another lane, or back to its own.
    pub fn follow(&mut self, lane: Vec<Vec3>) {
        self.lane = lane;
        self.gate = None;
    }

    /// The proved way back: the join point, then the previous gate.
    fn retreat_point(&self, position: Vec3) -> Vec3 {
        let index = self.gate.unwrap_or(0);
        let (joined, from) = self.join;
        if joined == index && distance(from, position) > RETREAT_RADIUS {
            from
        } else {
            self.lane[index.saturating_sub(1)]
        }
    }

    /// One withdrawal to an explicit arrival or timeout.
    fn withdraw(
        &mut self,
        order: &mut Order,
        view: &Situation,
        mode: Mode,
        back: Vec3,
        face: Vec3,
        now: f64,
    ) {
        let position = view.position;
        if self.retreat.as_ref().is_none_or(|known| known.mode != mode) {
            self.retreat = Some(Retreat {
                mode,
                target: back,
                best: distance(back, position),
                progress_at: now,
                hold: None,
            });
        }
        let retreat = self.retreat.as_mut().unwrap();
        let remaining = distance(retreat.target, position);
        if remaining + RETREAT_PROGRESS < retreat.best {
            (retreat.best, retreat.progress_at) = (remaining, now);
        }
        let arrived = remaining <= RETREAT_RADIUS;
        if retreat.hold.is_none() && (arrived || now - retreat.progress_at >= RETREAT_TIMEOUT) {
            let place = if arrived { retreat.target } else { position };
            retreat.hold = Some([place, face]);
        }
        order.mode = mode;
        order.key = Key::Local(mode.name());
        order.anchor = None;
        match retreat.hold {
            Some([place, face]) => {
                (order.goal, order.face, order.hold) = (place, Some(face), true);
            }
            None => (order.goal, order.hold) = (retreat.target, false),
        }
    }

    /// One range mode with a small hysteresis and a dwell time.
    fn range_mode(&mut self, enemy: u32, range: f64, far: f64, advances: bool, now: f64) -> Mode {
        let fire = self.profile.fire();
        let slack = (far * 0.06).clamp(8., 20.);
        let reach = |mode| {
            if mode == Mode::Support && range > fire {
                Mode::Advance
            } else {
                mode
            }
        };
        let distant = reach(if advances {
            Mode::Advance
        } else {
            Mode::Support
        });
        let mut preferred = if range > far { distant } else { Mode::Engage };
        let Some((_, current, since)) = self.range.filter(|known| known.0 == enemy) else {
            self.range = Some((enemy, preferred, now));
            return preferred;
        };
        let previous = reach(current);
        if previous == Mode::Engage {
            if range <= fire.min(far + slack) {
                preferred = Mode::Engage;
            }
        } else if range >= far - slack {
            preferred = previous;
        }
        if now - since < MODE_DWELL
            && (range - far).abs() <= slack
            && (previous != Mode::Support || range <= fire)
        {
            preferred = previous;
        }
        if preferred != current {
            self.range = Some((enemy, preferred, now));
        }
        preferred
    }

    fn stand(&mut self, order: &mut Order, target: u32, position: Vec3) {
        self.anchor = self.anchor.take().filter(|anchor| anchor.target == target);
        let anchor = self.anchor.get_or_insert(Anchor {
            target,
            position,
            face: None,
        });
        (order.mode, order.hold) = (Mode::Engage, true);
        (order.goal, order.anchor) = (anchor.position, None);
        order.key = Key::Local(Mode::Engage.name());
    }

    /// A standing armoured hull shows one stable angle to its target.
    fn angle(&mut self, order: &mut Order, fires: bool, position: Vec3, enemy: Vec3) {
        let Some(target) = order.target else {
            return;
        };
        if !self.angles
            || !order.hold
            || !fires
            || !matches!(
                order.mode,
                Mode::Engage | Mode::Support | Mode::LowHealth | Mode::UnderFire | Mode::Crossfire
            )
        {
            return;
        }
        let known = self
            .anchor
            .as_ref()
            .filter(|anchor| anchor.target == target)
            .and_then(|anchor| Some((anchor.position, anchor.face?)));
        let (place, face) = known.unwrap_or_else(|| {
            let delta = enemy - position;
            let degrees = 12. + self.personality.caution * 18.;
            let radians = if self.mirrored { -degrees } else { degrees }.to_radians();
            let (sine, cosine) = radians.sin_cos();
            let face = position
                + Vec3([
                    delta.0[0] * cosine - delta.0[2] * sine,
                    0.,
                    delta.0[0] * sine + delta.0[2] * cosine,
                ]);
            (position, face)
        });
        self.anchor = Some(Anchor {
            target,
            position: place,
            face: Some(face),
        });
        (order.goal, order.face) = (place, Some(face));
    }

    pub fn decide(&mut self, view: &Situation, now: f64) -> Order {
        self.cover.forget_unseen(view.seen);
        let order = self.order(view, now);
        if !order.mode.covers() {
            self.cover.leave();
        }
        self.previous = Some(order);
        order
    }

    /// Go behind something against the vehicle at which this order aims.
    fn hide(
        &mut self,
        order: &mut Order,
        view: &Situation,
        need: Need,
        enemy: Vec3,
        now: f64,
    ) -> bool {
        let Some(target) = order.target else {
            return false;
        };
        let face = order.face.unwrap_or(enemy);
        let step = self.cover.step(
            (target, face),
            need,
            &self.personality,
            view.position,
            &view.gun,
            view.taken,
            now,
        );
        let Some(Step {
            mode,
            goal,
            face,
            hold,
        }) = step
        else {
            return false;
        };
        (self.anchor, self.range, self.retreat) = (None, None, None);
        *order = Order {
            mode,
            goal,
            key: Key::Local(mode.name()),
            anchor: None,
            face: face.or(order.face),
            hold,
            ..*order
        };
        true
    }

    /// A player's call replaces the movement of the tactics, not their target.
    pub fn called(&self, order: Order, errand: Errand, position: Vec3) -> Order {
        let Some((route, back)) = self.passage else {
            return order;
        };
        let go = |mode: Mode, place: Vec3| Order {
            mode,
            goal: place,
            key: Key::Local(mode.name()),
            anchor: None,
            face: Some(place),
            hold: false,
            ..order
        };
        match errand {
            Errand::Shoot(_) => order,
            Errand::Go { mode, place } => go(mode, place),
            Errand::Lane { back: true } => go(Mode::CalledBack, back),
            Errand::Lane { back: false } => Order {
                mode: Mode::CalledOn,
                goal: route.goal,
                key: route.key,
                anchor: route.anchor,
                face: order.target.map_or(Some(route.goal), |_| order.face),
                hold: false,
                ..order
            },
            Errand::Stand => Order {
                face: order.face,
                hold: true,
                ..go(Mode::CalledToStand, position)
            },
        }
    }

    fn order(&mut self, view: &Situation, now: f64) -> Order {
        let position = view.position;
        let duty = view.duty;
        let objectives = self.objectives;
        let unopposed = objectives.filter(|_| duty.unopposed);
        let captures = unopposed.is_some() && duty.captures;
        let screens = unopposed.is_some() && !captures && !self.profile.artillery();
        let mut order = self.route(view, screens);
        let route = order;
        let back = self.retreat_point(position);
        self.passage = Some((route, back));
        let route_anchor = if self.join.0 == self.gate.unwrap_or(0) {
            self.join.1
        } else {
            self.lane[self.gate.unwrap_or(0).saturating_sub(1)]
        };
        self.hit = self.hit.take().filter(|hit| now - hit.at <= RECENT_HIT);
        let focus = view.focus;
        let target = focus.map(|enemy| enemy.id);
        let shootable = focus.is_some_and(|enemy| enemy.shootable);
        let local = |mode: Mode, goal: Vec3| Order {
            mode,
            target,
            goal,
            key: Key::Local(mode.name()),
            anchor: None,
            face: None,
            hold: false,
            fire: false,
        };
        if let Some([own, _]) = objectives.filter(|_| duty.defends) {
            // Nothing of a fight stops a defender on its way.
            self.anchor = None;
            let reached = |enemy: &Sighting| {
                shootable && distance(enemy.position, position) <= self.profile.fire()
            };
            return Order {
                face: focus.map(|enemy| enemy.position),
                fire: focus.as_ref().is_some_and(reached),
                ..local(Mode::Defend, own)
            };
        }
        if let Some([_, enemy]) = unopposed.filter(|_| captures && self.staged(position)) {
            self.anchor = None;
            return local(Mode::Capture, enemy);
        }
        if let Some([place, face]) = self.battery {
            // Artillery neither answers hits nor leaves its place for an enemy.
            let arrived = distance(place, position) <= BATTERY_RADIUS;
            let mode = if arrived { Mode::Battery } else { Mode::Deploy };
            let reached = |enemy: &Sighting| {
                shootable && distance(enemy.position, position) <= self.profile.fire()
            };
            return Order {
                mode,
                target,
                goal: place,
                key: Key::Local(mode.name()),
                anchor: None,
                face: Some(focus.map_or(face, |enemy| enemy.position)),
                hold: arrived,
                fire: focus.as_ref().is_some_and(reached),
            };
        }
        let low = view.health <= LOW_HEALTH + self.personality.caution * 0.18;
        // A hit breaks contact when it was heavy, or when neither this gun nor
        // enough allies can answer the vehicle which fired it.
        let withdraws = self.hit.as_ref().is_some_and(|hit| {
            let answered = duty.threat.is_some_and(|threat| {
                threat.shootable && view.gun.ready || threat.support >= SUPPORTED
            });
            hit.withdraws && (hit.damage >= LOW_HEALTH || !answered)
        });
        let Some(focus) = focus else {
            (self.anchor, self.range) = (None, None);
            if let Some([_, base]) = unopposed.filter(|_| {
                screens && self.staged(position) && distance(order.goal, position) <= SCREEN_RADIUS
            }) {
                (order.mode, order.face, order.hold) = (Mode::Screen, Some(base), true);
                return order;
            }
            // Without a fight of its own it still turns its gun to who hit it.
            if let Some(threat) = duty.threat {
                let reached = distance(threat.position, position) <= self.profile.fire();
                let mut sheltered = Order {
                    target: Some(threat.id),
                    fire: threat.shootable && reached,
                    face: Some(threat.position),
                    ..order
                };
                let need = if low { Need::Shelter } else { Need::Urgent };
                if self.hide(&mut sheltered, view, need, threat.position, now) {
                    return sheltered;
                }
            }
            if low {
                self.withdraw(&mut order, view, Mode::LowHealth, back, route.goal, now);
            } else if withdraws {
                self.withdraw(&mut order, view, Mode::UnderFire, back, route.goal, now);
            } else {
                self.retreat = None;
            }
            if order.face.is_none() {
                order.face = duty.threat.map(|threat| threat.position);
            }
            if let Some(threat) = duty.threat {
                let reached = distance(threat.position, position) <= self.profile.fire();
                (order.target, order.fire) = (Some(threat.id), threat.shootable && reached);
            }
            return order;
        };
        let enemy = focus.position;
        let range = distance(enemy, position);
        let (desired, fire) = (self.profile.desired(), self.profile.fire());
        (order.target, order.face) = (target, Some(enemy));
        order.fire = shootable && range <= fire;
        if low || withdraws || duty.exposed {
            (self.anchor, self.range) = (None, None);
            let (mut mode, mut fires, mut enemy) = (Mode::LowHealth, order.fire, enemy);
            if !low && withdraws {
                // It faces the vehicle which hit it. The source leaves the range
                // of this withdrawal to the gunner.
                (mode, fires) = (Mode::UnderFire, shootable);
                if let Some(threat) = duty.threat {
                    (fires, enemy) = (threat.shootable, threat.position);
                    let reached = distance(enemy, position) <= fire;
                    (order.target, order.face) = (Some(threat.id), Some(enemy));
                    order.fire = fires && reached;
                }
            } else if !low {
                mode = Mode::Crossfire;
            }
            // A crew which was hit looks for cover at every range.
            let need = if low { Need::Shelter } else { Need::Urgent };
            let near = mode == Mode::UnderFire || range <= fire * COVER_REACH;
            if near && self.hide(&mut order, view, need, enemy, now) {
                return order;
            }
            self.withdraw(&mut order, view, mode, back, enemy, now);
            self.angle(&mut order, fires && view.gun.ready, position, enemy);
            return order;
        }
        if !shootable {
            if self.cover.target().is_some()
                && self.hide(&mut order, view, Need::Tactical, enemy, now)
            {
                return order;
            }
            // A lane which closed a moment ago keeps the movement, not the fire.
            if let Some(previous) = self.previous.filter(|previous| {
                previous.target == target
                    && (previous.mode.covers()
                        || matches!(previous.mode, Mode::Advance | Mode::Support | Mode::Engage))
            }) {
                return Order {
                    goal: if previous.mode == Mode::Advance {
                        enemy
                    } else {
                        previous.goal
                    },
                    fire: false,
                    ..previous
                };
            }
            (self.anchor, self.range, self.retreat) = (None, None, None);
            return route;
        }
        self.retreat = None;
        let traits = self.personality;
        let far = desired * (1.08 + traits.caution * 0.18);
        let close = desired * (0.48 + traits.aggression * 0.1);
        let brawler = self.profile.dominant_role == "brawler";
        let score = traits.aggression * 0.85
            + traits.initiative * 0.3
            + duty.support * (0.35 + traits.teamwork * 0.25)
            - traits.caution * 0.55;
        let advances = score >= if brawler { 0.24 } else { 0.34 };
        if let Some(point) = duty.flank.filter(|_| range > close && range <= fire) {
            (self.anchor, self.range) = (None, None);
            (order.mode, order.goal) = (Mode::Flank, point);
            (order.key, order.anchor) = (Key::Local(Mode::Flank.name()), None);
            return order;
        }
        let mode = self.range_mode(focus.id, range, far, advances, now);
        let fights = range <= far && mode == Mode::Engage;
        if (fights || self.cover.target().is_some())
            && range <= fire * COVER_REACH
            && self.hide(&mut order, view, Need::Tactical, enemy, now)
        {
            return order;
        }
        if (range > far || mode != Mode::Engage) && mode == Mode::Advance {
            self.anchor = None;
            (order.mode, order.goal) = (mode, enemy);
            (order.key, order.anchor) = (Key::Local(mode.name()), None);
        } else if mode == Mode::Support {
            (order.mode, order.goal, order.hold) = (mode, position, true);
            (order.key, order.anchor) = (Key::Local(mode.name()), None);
        } else if range < close && !brawler {
            (self.anchor, self.range) = (None, None);
            (order.mode, order.goal) = (Mode::Withdraw, route_anchor);
            (order.key, order.anchor) = (Key::Local(Mode::Withdraw.name()), None);
        } else {
            self.stand(&mut order, focus.id, position);
        }
        let fires = order.fire && view.gun.ready;
        self.angle(&mut order, fires, position, enemy);
        order
    }
}

#[cfg(test)]
#[path = "tactics_tests.rs"]
mod tests;
