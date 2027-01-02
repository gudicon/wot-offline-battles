//! What the crews of one team decide together: a port of the team rules of
//! server_bot_ai.BotPlanner. Targets, defenders, capturers, flanks, crossfire
//! and lanes follow that source; `tactics` then turns each duty into one order.
//!
//! Calls of players change a duty afterwards; see `radio`.
use crate::{
    dispersion::Random,
    geometry::Vec3,
    gunnery::{Skill, wrap},
    navigation::distance,
    tactics::Personality,
};
use std::collections::{BTreeMap, BTreeSet};

const TARGET_LEASE: f64 = 2.;
const SWITCH_MARGIN: f64 = 3.;
const CLOSE_THREAT: f64 = 50.;
const CLOSE_THREAT_SCORE: f64 = 100.;
const CLOSE_THREAT_FOCUS: usize = 4;
const ATTACKER_SCORE: f64 = 140.;
const REACH_SCORE: f64 = 0.018;
const NEAREST_SCORE: f64 = 0.12;
const HUMAN_SCORE: f64 = 60.;
const HEALTH_SCORE: f64 = 28.;
const MAX_DEFENDERS: usize = 3;
const MAX_CAPTURERS: usize = 3;
const RELEASE_SECONDS: f64 = 3.;
const ARRIVAL: f64 = 13.;
const RECENT_HIT: f64 = 6.;
const CONTACT_TTL: f64 = 8.;
const CROSSFIRE_ANGLE: f64 = 55.;
const CROSSFIRE_METRES: f64 = 360.;
const CROSSFIRE_RISK: f64 = 0.35;
/// Below this much support a crew breaks off an exposed fight.
pub const SUPPORTED: f64 = 0.7;
const REBALANCE_SECONDS: f64 = 4.;
/// ai/planner.py's weight of a class and its penalty for a shared battery lane.
const CLASS_AFFINITY: f64 = 42.;
const BATTERY_REPEAT: f64 = 120.;
const LANE_LEASE: f64 = 6.;
const MIN_CLASS_AFFINITY: f64 = 0.2;
/// Ratings above which a crew answers its attacker, and prefers a player.
const RETALIATION: f64 = 0.17;
const HUMAN: f64 = 0.505;

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum Class {
    Artillery,
    /// The slow destroyers, which answer a distant alarm last.
    Destroyer,
    Heavy,
    #[default]
    Other,
}

/// One lane of this team as the lane laws weigh it.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Lane {
    pub id: String,
    /// X and Z of its gates.
    pub gates: Vec<[f64; 2]>,
    pub capacity: usize,
    pub risk: f64,
    pub roles: BTreeMap<String, f64>,
    /// Keyed by class tag; absent when the map does not weigh classes.
    pub classes: Option<BTreeMap<String, f64>>,
}

impl Class {
    pub fn of(tag: &str) -> Self {
        match tag {
            "SPG" => Self::Artillery,
            "AT-SPG" => Self::Destroyer,
            "heavyTank" => Self::Heavy,
            _ => Self::Other,
        }
    }
}

/// One living crew of this team.
#[derive(Clone, Debug, Default)]
pub struct Member {
    pub id: u32,
    pub position: Vec3,
    /// Share of the full health.
    pub health: f64,
    pub skill: Skill,
    /// Full forward speed, m/s.
    pub speed: f64,
    pub class: Class,
    /// The client's name of that class.
    pub class_tag: String,
    pub roles: BTreeMap<String, f64>,
    /// Range at which this crew prefers to fight.
    pub desired: f64,
    /// Place in the squad's list of lanes; absent for a patrol.
    pub lane: Option<usize>,
    pub mobile: bool,
    /// The gun can fire now; `armed` that it ever can again.
    pub ready: bool,
    pub armed: bool,
    /// Range within which a visible enemy stops this crew on its way.
    pub engagement: f64,
    /// Nominal damage of the selected shell.
    pub damage: f64,
    /// The enemy against whom this crew uses cover; hiding does not lose it.
    pub cover: Option<u32>,
}

/// One living enemy which this team sees now.
#[derive(Clone, Debug, Default)]
pub struct Hostile {
    pub id: u32,
    pub human: bool,
    pub position: Vec3,
    pub health: u32,
    pub max_health: u32,
    pub class: Class,
    /// Crews with a clear lane to it.
    pub shooters: BTreeSet<u32>,
    /// Crews to which this enemy has a clear lane.
    pub threatens: BTreeSet<u32>,
    /// It stands in the circle of this team's base.
    pub invades: bool,
}

/// The team's own circle.
#[derive(Clone, Copy, Debug)]
pub struct Base {
    pub place: Vec3,
    pub invaders: usize,
    pub time_left: f64,
}

/// What one team knows at the moment of a decision.
#[derive(Clone, Copy, Debug)]
pub struct Field<'a> {
    pub members: &'a [Member],
    /// Enemies which are seen now.
    pub hostiles: &'a [Hostile],
    /// Every enemy which still lives, seen or not.
    pub living: &'a BTreeSet<u32>,
    pub base: Option<Base>,
    pub enemy_base: Option<Vec3>,
    pub now: f64,
}

/// The enemy which hit this crew a moment ago, where it was last seen.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Threat {
    pub id: u32,
    pub position: Vec3,
    pub shootable: bool,
    pub support: f64,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Duty {
    pub focus: Option<u32>,
    pub threat: Option<Threat>,
    pub defends: bool,
    /// Nobody of the other team is known, so its base may be taken.
    pub unopposed: bool,
    pub captures: bool,
    /// How well allies cover a fight with the focus, 0..1.
    pub support: f64,
    /// Two enemies fire at this crew from too different sides.
    pub exposed: bool,
    /// Where a flanking attack on the focus leads.
    pub flank: Option<Vec3>,
    /// The lane to follow, when the team moves this crew to another one.
    pub lane: Option<usize>,
}

/// Which competences one crew shows; only the last one holds for the battle.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Reads {
    pub nearest: bool,
    pub priority: bool,
    pub retaliation: bool,
    pub human: bool,
    pub crossfire: bool,
    pub flank: bool,
}

#[derive(Clone, Copy, Debug)]
struct Lease {
    target: u32,
    until: f64,
}

#[derive(Default)]
struct Reservation {
    count: usize,
    damage: f64,
    smallest: f64,
}

#[derive(Default)]
struct Alarm {
    responders: BTreeSet<u32>,
    need: usize,
    clear_since: Option<f64>,
    release_since: Option<f64>,
}

#[derive(Default)]
pub struct Squad {
    lanes: Vec<Lane>,
    /// A lane which the team lent to one crew, and until when.
    lent: BTreeMap<u32, (usize, f64)>,
    rebalance_at: f64,
    /// Enemies known within the contact memory: when, where and how healthy.
    seen: BTreeMap<u32, (f64, Vec3, f64)>,
    leases: BTreeMap<u32, Lease>,
    /// Rolled once for each target lease, and for having none.
    reads: BTreeMap<u32, (Option<f64>, Reads)>,
    hits: BTreeMap<u32, (u32, f64)>,
    alarm: Alarm,
    capturers: Vec<u32>,
}

#[derive(Clone, Copy)]
struct Candidate {
    score: f64,
    member: usize,
    hostile: usize,
    range: f64,
}

impl Member {
    fn eta(&self, point: Vec3) -> f64 {
        3. + distance(point, self.position) * 1.3 / (self.speed * 0.65).clamp(4., 22.)
    }
}

impl Hostile {
    fn focus_limit(&self, range: f64) -> usize {
        let wanted = match self.health {
            1800.. => 3,
            900.. => 2,
            _ if matches!(self.class, Class::Heavy | Class::Destroyer) => 2,
            _ => 1,
        };
        if range <= CLOSE_THREAT {
            wanted.max(CLOSE_THREAT_FOCUS)
        } else {
            wanted
        }
    }
}

impl Reservation {
    /// Enough guns already answer this enemy, with one whole shot to spare.
    fn saturated(&self, hostile: &Hostile, range: f64) -> bool {
        if range <= CLOSE_THREAT {
            return self.count >= hostile.focus_limit(range);
        }
        self.count >= 2 && self.damage - self.smallest >= f64::from(hostile.health.max(1))
    }

    fn reserve(&mut self, damage: f64) {
        self.smallest = if self.count == 0 {
            damage
        } else {
            self.smallest.min(damage)
        };
        self.count += 1;
        self.damage += damage;
    }
}

impl Squad {
    pub fn new(lanes: Vec<Lane>) -> Self {
        Self {
            lanes,
            ..Self::default()
        }
    }

    pub fn lanes(&self) -> &[Lane] {
        &self.lanes
    }

    /// An enemy took health of this crew.
    pub fn wounded(&mut self, member: u32, attacker: u32, now: f64) {
        self.hits.insert(member, (attacker, now));
    }

    /// One global pass; each crew rolls its competences once for each decision.
    pub fn decide(&mut self, field: &Field, random: &mut Random) -> BTreeMap<u32, Duty> {
        for member in field.members {
            let occasion = self.leases.get(&member.id).map(|lease| lease.until);
            let known = self.reads.get(&member.id).copied();
            if known.is_none_or(|(at, _)| at != occasion) {
                let mut shows = |onset| random.uniform() < member.skill.chance(onset);
                let reads = Reads {
                    nearest: shows(0.),
                    priority: shows(0.),
                    retaliation: shows(RETALIATION),
                    human: shows(HUMAN),
                    crossfire: shows(0.),
                    flank: known.map_or_else(|| shows(0.), |(_, v)| v.flank),
                };
                self.reads.insert(member.id, (occasion, reads));
            }
        }
        let reads = self.reads.iter().map(|(id, (_, reads))| (*id, *reads));
        let reads = reads.collect();
        self.decide_with(field, &reads)
    }

    fn decide_with(&mut self, field: &Field, reads: &BTreeMap<u32, Reads>) -> BTreeMap<u32, Duty> {
        let &Field {
            members,
            hostiles,
            now,
            ..
        } = field;
        for hostile in hostiles {
            let share = f64::from(hostile.health) / f64::from(hostile.max_health.max(1));
            self.seen.insert(hostile.id, (now, hostile.position, share));
        }
        self.seen
            .retain(|id, (at, ..)| field.living.contains(id) && now - *at <= CONTACT_TTL);
        self.hits.retain(|member, (attacker, at)| {
            field.living.contains(attacker)
                && now - *at <= RECENT_HIT
                && members.iter().any(|known| known.id == *member)
        });
        if let Some(base) = field.base {
            self.defend(members, hostiles, base, now);
        }
        self.rebalance(members, hostiles, now);
        if let Some(point) = field.enemy_base {
            self.capture(members, point);
        }
        let (mut focus, shooting) = self.assign(members, hostiles, now, reads);
        self.prefer_invaders(members, hostiles, &mut focus);
        let flanks = flanks(members, hostiles, &focus, &shooting);
        let unopposed = self.seen.is_empty();
        members
            .iter()
            .map(|member| {
                let reads = reads.get(&member.id).copied().unwrap_or_default();
                let chosen = focus.get(&member.id).copied();
                let seen = |id: u32| hostiles.iter().find(|hostile| hostile.id == id);
                let support = |id| seen(id).map_or(0., |target| support(member, members, target));
                let covered = chosen.map_or(0., support);
                let threat = self.hits.get(&member.id).and_then(|&(id, _)| {
                    let &(_, position, _) = self.seen.get(&id)?;
                    Some(Threat {
                        id,
                        position,
                        shootable: seen(id).is_some_and(|v| v.shooters.contains(&member.id)),
                        support: support(id),
                    })
                });
                let duty = Duty {
                    focus: chosen,
                    threat,
                    defends: self.alarm.responders.contains(&member.id),
                    unopposed,
                    captures: unopposed && self.capturers.contains(&member.id),
                    support: covered,
                    exposed: reads.crossfire
                        && covered < SUPPORTED
                        && crossfire(member, hostiles) >= CROSSFIRE_RISK,
                    flank: flanks.get(&member.id).copied().filter(|_| reads.flank),
                    lane: self.lent.get(&member.id).map(|&(lane, _)| lane),
                };
                (member.id, duty)
            })
            .collect()
    }

    fn defend(&mut self, members: &[Member], hostiles: &[Hostile], base: Base, now: f64) {
        let Base {
            place: point,
            invaders,
            time_left,
        } = base;
        let alarm = &mut self.alarm;
        let live: BTreeMap<u32, &Member> = members
            .iter()
            .filter(|member| member.mobile)
            .map(|member| (member.id, member))
            .collect();
        alarm.responders.retain(|id| live.contains_key(id));
        let reserve = if live.len() == 1 {
            1
        } else {
            live.len().saturating_sub(1)
        };
        // An arrived responder which can stop the capture stays first.
        let retain = |responders: &mut BTreeSet<u32>, limit: usize| {
            if responders.len() <= limit {
                return;
            }
            let rank = |id: &u32| {
                let member = live[id];
                let engages = distance(point, member.position) <= ARRIVAL
                    && member.ready
                    && hostiles
                        .iter()
                        .any(|hostile| hostile.invades && hostile.shooters.contains(id));
                (!engages, member.eta(point))
            };
            let mut ranked: Vec<u32> = responders.iter().copied().collect();
            ranked.sort_by(|a, b| {
                let (a, b) = (rank(a), rank(b));
                a.0.cmp(&b.0).then(a.1.total_cmp(&b.1))
            });
            *responders = ranked.into_iter().take(limit).collect();
        };
        retain(&mut alarm.responders, reserve);
        if invaders == 0 {
            alarm.release_since = None;
            if alarm.responders.is_empty() {
                (alarm.clear_since, alarm.need) = (None, 0);
            } else if now - *alarm.clear_since.get_or_insert(now) >= RELEASE_SECONDS {
                *alarm = Alarm::default();
            }
            return;
        }
        alarm.clear_since = None;
        let desired = invaders.min(MAX_DEFENDERS).min(reserve);
        if desired >= alarm.need {
            (alarm.need, alarm.release_since) = (desired, None);
        } else if now - *alarm.release_since.get_or_insert(now) >= RELEASE_SECONDS {
            alarm.need = desired.max(alarm.need - 1);
            alarm.release_since = Some(now);
        }
        let limit = alarm.need.min(reserve);
        retain(&mut alarm.responders, limit);
        let deadline = (time_left - 2.).max(0.);
        let key = |member: &Member| {
            let eta = member.eta(point);
            let mut diversion: f64 = 0.;
            for hostile in hostiles.iter().filter(|v| v.shooters.contains(&member.id)) {
                let range = distance(hostile.position, member.position);
                diversion = diversion.max(if range <= 50. {
                    12.
                } else if range <= 150. {
                    4.
                } else {
                    0.
                });
            }
            diversion += 6. * (1. - member.health.min(1.));
            diversion += match member.class {
                Class::Artillery => 8.,
                Class::Destroyer => 3.,
                _ => 0.,
            };
            if eta <= deadline {
                (0, eta + diversion, eta)
            } else {
                (1, eta - deadline, eta + diversion)
            }
        };
        let mut candidates: Vec<_> = live
            .values()
            .filter(|member| !alarm.responders.contains(&member.id))
            .map(|member| (key(member), member.id))
            .collect();
        candidates.sort_by(|(a, first), (b, second)| {
            a.0.cmp(&b.0)
                .then(a.1.total_cmp(&b.1))
                .then(a.2.total_cmp(&b.2))
                .then(first.cmp(second))
        });
        let missing = limit.saturating_sub(alarm.responders.len());
        let called = candidates.into_iter().take(missing).map(|(_, id)| id);
        alarm.responders.extend(called);
    }

    fn capture(&mut self, members: &[Member], point: Vec3) {
        let free: Vec<&Member> = members
            .iter()
            .filter(|member| member.mobile && !self.alarm.responders.contains(&member.id))
            .collect();
        let regular: Vec<&Member> = free
            .iter()
            .copied()
            .filter(|member| member.class != Class::Artillery)
            .collect();
        let eligible = if regular.is_empty() { free } else { regular };
        self.capturers
            .retain(|id| eligible.iter().any(|member| member.id == *id));
        self.capturers.truncate(MAX_CAPTURERS);
        let mut others: Vec<&Member> = eligible
            .iter()
            .copied()
            .filter(|member| !self.capturers.contains(&member.id))
            .collect();
        let key = |member: &Member| distance(point, member.position) / member.speed.clamp(4., 30.);
        others.sort_by(|a, b| {
            key(a)
                .total_cmp(&key(b))
                .then(b.health.total_cmp(&a.health))
                .then(a.id.cmp(&b.id))
        });
        let missing = MAX_CAPTURERS - self.capturers.len();
        let called = others.into_iter().take(missing).map(|member| member.id);
        self.capturers.extend(called);
    }

    fn candidates(
        &self,
        members: &[Member],
        hostiles: &[Hostile],
        reads: &BTreeMap<u32, Reads>,
    ) -> Vec<Candidate> {
        let mut result = Vec::new();
        for (index, member) in members.iter().enumerate() {
            let reads = reads.get(&member.id).copied().unwrap_or_default();
            let attacker = self.hits.get(&member.id).map(|(attacker, _)| *attacker);
            for (place, hostile) in hostiles.iter().enumerate() {
                let range = distance(hostile.position, member.position);
                if !hostile.shooters.contains(&member.id) || range > member.engagement {
                    continue;
                }
                let mut score = range * REACH_SCORE;
                if reads.priority {
                    score += f64::from(hostile.health) / f64::from(hostile.max_health.max(1))
                        * HEALTH_SCORE;
                }
                if reads.nearest {
                    score += range * NEAREST_SCORE;
                }
                if reads.retaliation && attacker == Some(hostile.id) {
                    score -= ATTACKER_SCORE;
                }
                if reads.human && hostile.human {
                    score -= HUMAN_SCORE;
                }
                if range <= CLOSE_THREAT {
                    score -= CLOSE_THREAT_SCORE;
                }
                result.push(Candidate {
                    score,
                    member: index,
                    hostile: place,
                    range,
                });
            }
        }
        result.sort_by(|a, b| {
            let kind = |v: &Candidate| (hostiles[v.hostile].human, hostiles[v.hostile].id);
            a.score
                .total_cmp(&b.score)
                .then(members[a.member].id.cmp(&members[b.member].id))
                .then(kind(a).cmp(&kind(b)))
        });
        result
    }

    fn assign(
        &mut self,
        members: &[Member],
        hostiles: &[Hostile],
        now: f64,
        reads: &BTreeMap<u32, Reads>,
    ) -> (BTreeMap<u32, u32>, BTreeSet<u32>) {
        let candidates = self.candidates(members, hostiles, reads);
        let mut shooting = BTreeSet::new();
        let mut reservations: BTreeMap<u32, Reservation> = BTreeMap::new();
        let mut assigned = BTreeMap::new();
        let renewed = now + TARGET_LEASE;
        for (index, member) in members.iter().enumerate() {
            let own: Vec<&Candidate> = candidates.iter().filter(|v| v.member == index).collect();
            let Some(&previous) = self.leases.get(&member.id) else {
                continue;
            };
            let Some(best) = own.first() else {
                // The lane to a visible enemy closed a moment ago.
                let covers = member.cover == Some(previous.target);
                let held = hostiles.iter().find(|hostile| {
                    (covers || now < previous.until)
                        && hostile.id == previous.target
                        && distance(hostile.position, member.position) <= member.engagement
                });
                match held.filter(|_| member.armed) {
                    Some(hostile) => {
                        if covers {
                            self.leases.get_mut(&member.id).unwrap().until = renewed;
                        }
                        assigned.insert(member.id, hostile.id);
                    }
                    None => {
                        self.leases.remove(&member.id);
                    }
                }
                continue;
            };
            let held = own
                .iter()
                .find(|v| hostiles[v.hostile].id == previous.target);
            let Some(held) = held else {
                self.leases.remove(&member.id);
                continue;
            };
            let hostile = &hostiles[held.hostile];
            if !member.ready {
                if member.armed {
                    assigned.insert(member.id, hostile.id);
                    self.leases.insert(
                        member.id,
                        Lease {
                            target: hostile.id,
                            until: renewed,
                        },
                    );
                } else {
                    self.leases.remove(&member.id);
                }
                continue;
            }
            let expired = now >= previous.until;
            let first = hostiles[best.hostile].id;
            let changes = first != previous.target;
            let closer = changes && best.range <= CLOSE_THREAT && held.range > CLOSE_THREAT;
            let answers = changes
                && reads.get(&member.id).is_some_and(|reads| reads.retaliation)
                && self
                    .hits
                    .get(&member.id)
                    .is_some_and(|(id, _)| *id == first);
            let reserved = reservations.entry(hostile.id).or_default();
            if closer
                || answers
                || (expired && held.score > best.score + SWITCH_MARGIN)
                || reserved.saturated(hostile, held.range)
            {
                continue;
            }
            reserved.reserve(member.damage);
            shooting.insert(member.id);
            assigned.insert(member.id, hostile.id);
            if expired {
                self.leases.get_mut(&member.id).unwrap().until = renewed;
            }
        }
        // First every gun which can fire, then movement for the reloading ones.
        for ready in [true, false] {
            for candidate in &candidates {
                let member = &members[candidate.member];
                let hostile = &hostiles[candidate.hostile];
                if member.ready != ready || !member.armed || assigned.contains_key(&member.id) {
                    continue;
                }
                if ready {
                    let reserved = reservations.entry(hostile.id).or_default();
                    if reserved.saturated(hostile, candidate.range) {
                        continue;
                    }
                    reserved.reserve(member.damage);
                    shooting.insert(member.id);
                }
                assigned.insert(member.id, hostile.id);
                let lease = Lease {
                    target: hostile.id,
                    until: renewed,
                };
                self.leases.insert(member.id, lease);
            }
        }
        self.leases.retain(|id, _| assigned.contains_key(id));
        (assigned, shooting)
    }

    /// Move at most one adaptable crew toward a pressed lane every four seconds.
    fn rebalance(&mut self, members: &[Member], hostiles: &[Hostile], now: f64) {
        self.lent
            .retain(|id, (_, until)| *until > now && members.iter().any(|v| v.id == *id));
        let lane = |lent: &BTreeMap<u32, (usize, f64)>, member: &Member| {
            lent.get(&member.id).map(|&(lane, _)| lane).or(member.lane)
        };
        let used: BTreeSet<usize> = members.iter().filter_map(|member| member.lane).collect();
        if used.len() < 2 || now < self.rebalance_at {
            return;
        }
        self.rebalance_at = now + REBALANCE_SECONDS;
        let named = |a: &usize, b: &usize| self.lanes[*a].id.cmp(&self.lanes[*b].id);
        let mut pressure = vec![0.; self.lanes.len()];
        for (_, position, share) in self.seen.values() {
            let away = |lane: &usize| {
                let gates = self.lanes[*lane].gates.iter();
                let squares =
                    gates.map(|[x, z]| (x - position.0[0]).powi(2) + (z - position.0[2]).powi(2));
                squares.fold(f64::INFINITY, f64::min)
            };
            let nearest = used
                .iter()
                .min_by(|a, b| away(a).total_cmp(&away(b)).then(named(a, b)));
            pressure[*nearest.unwrap()] += share.max(0.3);
        }
        let mut counts = vec![0_usize; self.lanes.len()];
        for member in members.iter().filter(|v| v.class != Class::Artillery) {
            let fires = member.ready && hostiles.iter().any(|v| v.shooters.contains(&member.id));
            if member.mobile || fires {
                if let Some(lane) = lane(&self.lent, member) {
                    counts[lane] += 1;
                }
            }
        }
        let need = |lane: &usize| pressure[*lane] - counts[*lane] as f64 * 0.45;
        // The first name wins a draw.
        let pressed = used
            .iter()
            .max_by(|a, b| need(a).total_cmp(&need(b)).then(named(b, a)));
        let &pressed = pressed.unwrap();
        if need(&pressed) <= 0. {
            return;
        }
        for (lane, until) in self.lent.values_mut() {
            if *lane == pressed {
                *until = now + LANE_LEASE;
            }
        }
        let wanted = &self.lanes[pressed];
        if counts[pressed] >= wanted.capacity.max(1) {
            return;
        }
        let score = |member: &Member| {
            let current = lane(&self.lent, member)?;
            if self.alarm.responders.contains(&member.id)
                || member.class == Class::Artillery
                || !member.mobile
                || current == pressed
                || counts[current] <= 1
            {
                return None;
            }
            let weight = wanted
                .classes
                .as_ref()
                .and_then(|classes| classes.get(&member.class_tag));
            let affinity = weight.map_or(0.5, |weight| weight.clamp(0., 1.));
            if affinity < MIN_CLASS_AFFINITY {
                return None;
            }
            let role = |name: &str| member.roles.get(name).copied().unwrap_or(0.);
            let suits: f64 = member
                .roles
                .iter()
                .map(|(name, value)| value * wanted.roles.get(name).unwrap_or(&0.))
                .sum();
            let mobility = role("support").max(role("flanker")).max(role("scout"));
            Some(
                mobility * 2. + Personality::of(member.id).adaptability
                    - role("brawler") * 0.65
                    - pressure[current] * 0.7
                    + affinity * 1.8
                    + suits * 1.2,
            )
        };
        let donor = members
            .iter()
            .filter_map(|member| Some((score(member)?, member.id)))
            .max_by(|a, b| a.0.total_cmp(&b.0).then(b.1.cmp(&a.1)));
        if let Some((_, id)) = donor {
            self.lent.insert(id, (pressed, now + LANE_LEASE));
        }
    }

    /// Defenders share the invaders which they can hit, the weakest first.
    fn prefer_invaders(
        &mut self,
        members: &[Member],
        hostiles: &[Hostile],
        focus: &mut BTreeMap<u32, u32>,
    ) {
        let mut taken: BTreeMap<u32, usize> = BTreeMap::new();
        for id in &self.alarm.responders {
            let Some(member) = members.iter().find(|member| member.id == *id) else {
                continue;
            };
            let key = |hostile: &Hostile| {
                (
                    taken.get(&hostile.id).copied().unwrap_or(0),
                    f64::from(hostile.health) / f64::from(hostile.max_health.max(1)),
                    distance(hostile.position, member.position),
                )
            };
            let chosen = hostiles
                .iter()
                .filter(|hostile| hostile.invades && hostile.shooters.contains(id))
                .min_by(|a, b| {
                    let (x, y) = (key(a), key(b));
                    x.0.cmp(&y.0)
                        .then(x.1.total_cmp(&y.1))
                        .then(x.2.total_cmp(&y.2))
                        .then(a.human.cmp(&b.human))
                        .then(a.id.cmp(&b.id))
                });
            if let Some(hostile) = chosen {
                *taken.entry(hostile.id).or_default() += 1;
                focus.insert(*id, hostile.id);
                let lease = Lease {
                    target: hostile.id,
                    until: 0.,
                };
                self.leases.insert(*id, lease);
            }
        }
    }
}

/// Nearby allies which can fire at the same enemy now.
fn support(member: &Member, members: &[Member], target: &Hostile) -> f64 {
    let score: f64 = members
        .iter()
        .filter(|ally| ally.id != member.id && ally.ready && target.shooters.contains(&ally.id))
        .map(|ally| {
            let near = (1. - distance(ally.position, member.position) / 130.).max(0.);
            let reach = (1. - distance(ally.position, target.position) / 220.).max(0.);
            ally.health * (near * 0.55 + reach * 0.35)
        })
        .sum();
    (score.clamp(0., 1.) * 1000.).round() / 1000.
}

/// Share of danger from enemies which fire from far apart directions.
fn crossfire(member: &Member, hostiles: &[Hostile]) -> f64 {
    let bearings: Vec<f64> = hostiles
        .iter()
        .filter(|hostile| hostile.threatens.contains(&member.id))
        .filter_map(|hostile| {
            let range = distance(hostile.position, member.position);
            let offset = hostile.position - member.position;
            (range > 1. && range <= CROSSFIRE_METRES).then(|| offset.0[0].atan2(offset.0[2]))
        })
        .collect();
    let mut worst: f64 = 0.;
    for (index, first) in bearings.iter().enumerate() {
        for second in &bearings[index + 1..] {
            let apart = wrap(first - second).abs().to_degrees();
            worst = worst.max(((apart - CROSSFIRE_ANGLE) / 90.).clamp(0., 1.));
        }
    }
    (worst * 1000.).round() / 1000.
}

/// `_mark_flank_suppressors`, `_should_flank` and `_flank_point`: one gun holds
/// its enemy while up to half of the others go around it.
fn flanks(
    members: &[Member],
    hostiles: &[Hostile],
    focus: &BTreeMap<u32, u32>,
    shooting: &BTreeSet<u32>,
) -> BTreeMap<u32, Vec3> {
    let mut result = BTreeMap::new();
    let flanker = |member: &Member| member.roles.get("flanker").copied().unwrap_or(0.);
    for hostile in hostiles {
        let group: Vec<&Member> = members
            .iter()
            .filter(|v| v.ready && shooting.contains(&v.id))
            .filter(|v| focus.get(&v.id) == Some(&hostile.id))
            .collect();
        let Some(hold) = group.iter().min_by(|a, b| {
            let away = |v: &Member| distance(v.position, hostile.position);
            flanker(a)
                .total_cmp(&flanker(b))
                .then(away(a).total_cmp(&away(b)))
                .then(a.id.cmp(&b.id))
        }) else {
            continue;
        };
        let hold = hold.id;
        // A lone attacker relies on every other gun with a lane to its enemy,
        // and none of them was told to hold.
        let alone = group.len() < 2;
        let guns: Vec<&Member> = members
            .iter()
            .filter(|v| v.ready && hostile.shooters.contains(&v.id))
            .filter(|v| alone || group.iter().any(|member| member.id == v.id))
            .collect();
        let eager = |v: &Member| Personality::of(v.id).initiative;
        let mut able: Vec<&Member> = guns
            .iter()
            .copied()
            .filter(|v| flanker(v) >= 0.68 && eager(v) > 0.42)
            .collect();
        able.sort_by(|a, b| {
            flanker(b)
                .total_cmp(&flanker(a))
                .then(eager(b).total_cmp(&eager(a)))
                .then(a.id.cmp(&b.id))
        });
        able.truncate((guns.len() / 2).max(1));
        if guns.len() < 2 || able.len() >= guns.len() {
            continue;
        }
        let goes = |v: &&Member| if alone { v.id == hold } else { v.id != hold };
        for member in able.into_iter().filter(goes) {
            result.insert(member.id, flank_point(member, &guns, hostile.position));
        }
    }
    result
}

/// The side which opens the widest angle from the other guns.
fn flank_point(member: &Member, guns: &[&Member], target: Vec3) -> Vec3 {
    let offset = member.position - target;
    let length = offset.0[0].hypot(offset.0[2]);
    let length = if length > 0. { length } else { 1. };
    let (dx, dz) = (offset.0[0] / length, offset.0[2] / length);
    let aside = (member.desired * 0.38).min(95.);
    let place = |side: f64| {
        let point = target
            + Vec3([
                dx * member.desired * 0.72 + dz * aside * side,
                0.,
                dz * member.desired * 0.72 - dx * aside * side,
            ]);
        let bearing = |of: Vec3| (of.0[0] - target.0[0]).atan2(of.0[2] - target.0[2]);
        let angle = guns
            .iter()
            .filter(|v| v.id != member.id && distance(v.position, target) > 1.)
            .map(|v| wrap(bearing(point) - bearing(v.position)).abs())
            .fold(f64::INFINITY, f64::min);
        (if angle.is_finite() { angle } else { 0. }, point)
    };
    let (left, right) = (place(-1.), place(1.));
    if right.0 > left.0 { right.1 } else { left.1 }
}

/// Lanes for a new line-up, in its order: `BotPlanner._assign_route` of the
/// working client planner, without that planner's random jitter.
pub fn distribute(lanes: &[Lane], members: &[Member]) -> Vec<Option<usize>> {
    let (mut front, mut batteries) = (vec![0_usize; lanes.len()], vec![0_usize; lanes.len()]);
    members
        .iter()
        .map(|member| {
            let artillery = member.class == Class::Artillery;
            let open = |index: &usize| front[*index] < lanes[*index].capacity.max(1);
            let crowded = artillery || !(0..lanes.len()).any(|index| open(&index));
            let traits = Personality::of(member.id);
            let score = |index: usize| {
                let lane = &lanes[index];
                if artillery {
                    return lane.roles.get("artillery").unwrap_or(&0.) * 100.
                        - lane.risk * 24.
                        - batteries[index] as f64 * BATTERY_REPEAT;
                }
                let roles: f64 = member
                    .roles
                    .iter()
                    .map(|(name, value)| value * lane.roles.get(name).unwrap_or(&0.) * 18.)
                    .sum();
                let class = lane.classes.as_ref();
                let class = class.and_then(|classes| classes.get(&member.class_tag));
                let capacity = lane.capacity.max(1);
                roles
                    + class.unwrap_or(&0.) * CLASS_AFFINITY
                    + lane.risk
                        * (traits.aggression * 16. - traits.caution * 13. + traits.initiative * 5.)
                    - front[index] as f64 / capacity as f64 * 28.
                    - if front[index] >= capacity { 34. } else { 0. }
            };
            let mut best: Option<(f64, usize)> = None;
            for index in (0..lanes.len()).filter(|index| crowded || open(index)) {
                let score = score(index);
                if best.is_none_or(|(known, _)| score > known) {
                    best = Some((score, index));
                }
            }
            let (_, index) = best?;
            let used = if artillery {
                &mut batteries
            } else {
                &mut front
            };
            used[index] += 1;
            Some(index)
        })
        .collect()
}

#[cfg(test)]
#[path = "squad_tests.rs"]
mod tests;
