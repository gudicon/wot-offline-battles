//! Where a lone server crew drives and what it faces: a port of the parts of
//! server_bot_ai.BotPlanner which one vehicle against one enemy can use.
//!
//! Ranges, personality, route gates, retreats and leases follow that source.
//! Its team rules have no team here, and its cover manoeuvres are not joined.
//! A lone crew is the whole capture squad and the only defender of its base.
//! Tactical skill is the regular rating's chance.
use crate::{
    dispersion::Random,
    geometry::Vec3,
    navigation::{Key, distance},
};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// The global tactics pass of the source.
pub const DECISION_SECONDS: f64 = 1.;
/// bot_gunnery.DEFAULT_RATING; every capability used here starts at zero.
const CAPABILITY: f64 = 0.34;
const CONTACT_TTL: f64 = 8.;
const TARGET_LEASE: f64 = 2.;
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
/// A defender stays this long after the last invader left.
const BASE_CLEAR: f64 = 3.;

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

    fn desired(&self) -> f64 {
        self.desired_range.max(10.)
    }

    fn fire(&self) -> f64 {
        self.fire_range.max(self.desired())
    }

    fn engagement(&self) -> f64 {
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
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Personality {
    pub aggression: f64,
    pub caution: f64,
    pub initiative: f64,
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
    /// Artillery on its way to its battery position, and standing there.
    Deploy,
    Battery,
    /// Into the circle of the enemy base, which nobody known defends.
    Capture,
    /// Before that base, without the means to enter it.
    Screen,
    Defend,
}

impl Mode {
    pub fn name(self) -> &'static str {
        match self {
            Self::Route => "route",
            Self::Advance => "advance_contact",
            Self::Support => "support_hold",
            Self::Engage => "engage",
            Self::Withdraw => "withdraw",
            Self::LowHealth => "low_health_retreat",
            Self::UnderFire => "under_fire_withdraw",
            Self::Deploy => "artillery_deploy",
            Self::Battery => "artillery_hold",
            Self::Capture => "base_capture",
            Self::Screen => "base_screen",
            Self::Defend => "base_defense",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Order {
    pub mode: Mode,
    pub goal: Vec3,
    pub key: Key,
    /// Where the vehicle joined its lane, until it reaches the first gate.
    pub anchor: Option<Vec3>,
    pub face: Option<Vec3>,
    /// Stand and fight; the hull may only turn.
    pub hold: bool,
    pub fire: bool,
}

/// The enemy as this crew knows it at one moment.
#[derive(Clone, Copy, Debug)]
pub struct Sighting {
    pub position: Vec3,
    pub visible: bool,
    /// The gun has a clear lane to it.
    pub shootable: bool,
}

#[derive(Clone, Copy, Debug)]
pub struct Situation {
    pub position: Vec3,
    pub yaw: f64,
    /// Along the hull; negative while reversing.
    pub speed: f64,
    pub health: f64,
    pub weapon_ready: bool,
    /// Engine and both tracks still work.
    pub mobile: bool,
    /// A hostile vehicle stands in the circle of the own base.
    pub invaded: bool,
    pub enemy: Option<Sighting>,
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
    /// This crew answers an invasion; the time is when its base became clear.
    defence: Option<Option<f64>>,
    personality: Personality,
    angles: bool,
    mirrored: bool,
    lane: Vec<Vec3>,
    gate: Option<usize>,
    /// The gate this vehicle joined first, and from where.
    join: (usize, Vec3),
    contact: Option<(f64, Vec3)>,
    lease: Option<f64>,
    hit: Option<Hit>,
    retreat: Option<Retreat>,
    range: Option<(Mode, f64)>,
    anchor: Option<Anchor>,
    previous: Option<Order>,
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
        profile: Profile,
        lane: Vec<Vec3>,
        enemy_base: Option<Vec3>,
        objectives: Option<[Vec3; 2]>,
        random: &mut Random,
    ) -> Self {
        Self {
            battery: profile.artillery().then(|| battery(&lane, enemy_base)),
            objectives,
            defence: None,
            angles: profile.may_angle() && random.uniform() < CAPABILITY,
            profile,
            personality: Personality::of(id),
            mirrored: id % 2 == 1,
            lane,
            gate: None,
            join: (0, Vec3::default()),
            contact: None,
            lease: None,
            hit: None,
            retreat: None,
            range: None,
            anchor: None,
            previous: None,
        }
    }

    /// One hostile hit; whether it breaks contact is decided once.
    pub fn wounded(&mut self, share: f64, now: f64, random: &mut Random) {
        self.hit = Some(Hit {
            at: now,
            damage: share,
            withdraws: random.uniform() < CAPABILITY,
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

    /// `_update_base_defense` of a team of one.
    fn defends(&mut self, view: &Situation, now: f64) -> bool {
        if !view.mobile {
            self.defence = None;
        } else if view.invaded {
            self.defence = Some(None);
        } else if let Some(clear) = &mut self.defence {
            if now - *clear.get_or_insert(now) >= BASE_CLEAR {
                self.defence = None;
            }
        }
        self.defence.is_some()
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
    fn range_mode(&mut self, range: f64, far: f64, advances: bool, now: f64) -> Mode {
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
        let Some((current, since)) = self.range else {
            self.range = Some((preferred, now));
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
            self.range = Some((preferred, now));
        }
        preferred
    }

    fn stand(&mut self, order: &mut Order, position: Vec3) {
        let anchor = self.anchor.get_or_insert(Anchor {
            position,
            face: None,
        });
        (order.mode, order.hold) = (Mode::Engage, true);
        (order.goal, order.anchor) = (anchor.position, None);
        order.key = Key::Local(Mode::Engage.name());
    }

    /// A standing armoured hull shows one stable angle to its target.
    fn angle(&mut self, order: &mut Order, fires: bool, position: Vec3, enemy: Vec3) {
        if !self.angles
            || !order.hold
            || !fires
            || !matches!(
                order.mode,
                Mode::Engage | Mode::Support | Mode::LowHealth | Mode::UnderFire
            )
        {
            return;
        }
        let known = self
            .anchor
            .as_ref()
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
            position: place,
            face: Some(face),
        });
        (order.goal, order.face) = (place, Some(face));
    }

    pub fn decide(&mut self, view: &Situation, now: f64) -> Order {
        let order = self.order(view, now);
        self.previous = Some(order);
        order
    }

    fn order(&mut self, view: &Situation, now: f64) -> Order {
        let position = view.position;
        let defends = self.defends(view, now);
        let sighting = view.enemy.filter(|enemy| enemy.visible);
        if let Some(enemy) = sighting {
            self.contact = Some((now, enemy.position));
        }
        self.contact = self.contact.filter(|(seen, _)| now - seen <= CONTACT_TTL);
        let objectives = self.objectives;
        let unopposed = objectives.filter(|_| self.contact.is_none());
        let captures = unopposed.is_some() && view.mobile && !defends;
        let screens = unopposed.is_some() && !captures && !self.profile.artillery();
        let mut order = self.route(view, screens);
        let route = order;
        let back = self.retreat_point(position);
        let route_anchor = if self.join.0 == self.gate.unwrap_or(0) {
            self.join.1
        } else {
            self.lane[self.gate.unwrap_or(0).saturating_sub(1)]
        };
        self.hit = self.hit.take().filter(|hit| now - hit.at <= RECENT_HIT);
        let shootable = sighting.is_some_and(|enemy| enemy.shootable);
        let near =
            |enemy: &Sighting| distance(enemy.position, position) <= self.profile.engagement();
        let focus = sighting
            .filter(|enemy| near(enemy) || (view.invaded && defends && shootable))
            .filter(|_| shootable || self.lease.is_some_and(|until| now < until));
        if focus.is_none() {
            self.lease = None;
        } else if shootable && (!view.weapon_ready || self.lease.is_none_or(|until| now >= until)) {
            self.lease = Some(now + TARGET_LEASE);
        }
        let local = |mode: Mode, goal: Vec3| Order {
            mode,
            goal,
            key: Key::Local(mode.name()),
            anchor: None,
            face: None,
            hold: false,
            fire: false,
        };
        if let Some([own, _]) = objectives.filter(|_| defends) {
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
                goal: place,
                key: Key::Local(mode.name()),
                anchor: None,
                face: Some(focus.map_or(face, |enemy| enemy.position)),
                hold: arrived,
                fire: focus.as_ref().is_some_and(reached),
            };
        }
        let low = view.health <= LOW_HEALTH + self.personality.caution * 0.18;
        let withdraws = self.hit.as_ref().is_some_and(|hit| {
            hit.withdraws && (hit.damage >= LOW_HEALTH || !(shootable && view.weapon_ready))
        });
        let Some(focus) = focus else {
            (self.anchor, self.range) = (None, None);
            if let Some([_, base]) = unopposed.filter(|_| {
                screens && self.staged(position) && distance(order.goal, position) <= SCREEN_RADIUS
            }) {
                (order.mode, order.face, order.hold) = (Mode::Screen, Some(base), true);
                return order;
            }
            let threat = self.hit.as_ref().and(self.contact);
            if low {
                self.withdraw(&mut order, view, Mode::LowHealth, back, route.goal, now);
            } else if withdraws {
                self.withdraw(&mut order, view, Mode::UnderFire, back, route.goal, now);
            } else {
                self.retreat = None;
            }
            if order.face.is_none() {
                order.face = threat.map(|(_, place)| place);
            }
            return order;
        };
        let enemy = focus.position;
        let range = distance(enemy, position);
        let (desired, fire) = (self.profile.desired(), self.profile.fire());
        order.face = Some(enemy);
        order.fire = shootable && range <= fire;
        if low || withdraws {
            (self.anchor, self.range) = (None, None);
            let mode = if low {
                Mode::LowHealth
            } else {
                Mode::UnderFire
            };
            self.withdraw(&mut order, view, mode, back, enemy, now);
            // The source leaves the range of a hit withdrawal to the gunner.
            let fires = view.weapon_ready && if low { order.fire } else { shootable };
            self.angle(&mut order, fires, position, enemy);
            return order;
        }
        if !shootable {
            // A lane which closed a moment ago keeps the movement, not the fire.
            if let Some(previous) = self.previous.filter(|previous| {
                matches!(previous.mode, Mode::Advance | Mode::Support | Mode::Engage)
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
        let score = traits.aggression * 0.85 + traits.initiative * 0.3 - traits.caution * 0.55;
        let advances = score >= if brawler { 0.24 } else { 0.34 };
        let mode = self.range_mode(range, far, advances, now);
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
            self.stand(&mut order, position);
        }
        let fires = order.fire && view.weapon_ready;
        self.angle(&mut order, fires, position, enemy);
        order
    }
}

#[cfg(test)]
#[path = "tactics_tests.rs"]
mod tests;
