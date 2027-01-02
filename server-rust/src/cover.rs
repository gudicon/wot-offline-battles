//! Hard cover for a fighting crew: a port of the cover manoeuvres of
//! server_bot_ai.BotPlanner, ai/cover.py and ai/tactical_geometry.py.
//!
//! `survey` finds places near a vehicle which its known enemies cannot hit, each
//! with a place beside it from which its gun can. `Cover` ranks them and runs one
//! manoeuvre: drive there, wait, come out, fire and go back.
use crate::{
    collision::{CollisionScene, Trace},
    dispersion::Random,
    geometry::Vec3,
    navigation::{Graph, distance},
    opponent,
    shot_geometry::Pose,
    tactics::{Mode, Personality},
    target::Target,
};
use std::collections::{BTreeMap, BTreeSet};

const REPORT_TTL: f64 = 12.;
const PROGRESS_TIMEOUT: f64 = 8.;
const PROGRESS: f64 = 1.5;
const RETRY: f64 = 12.;
const ARRIVAL: f64 = 4.5;
const MAX_SLOPE: f64 = 24.;
const MIN_OCCLUSION: f64 = 0.45;
/// Places which one survey measures, beside the one already in use.
const PLACES: usize = 8;
const ALLY_METRES: f64 = 13.;
/// The crew's choices, each made once for one enemy or place.
const URGENT: u64 = 1;
const TACTICAL: u64 = 2;
const PEEK: u64 = 3;

/// One place behind something, and where the gun sees past it.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Candidate {
    pub id: i64,
    pub place: Vec3,
    pub peek: Vec3,
    pub travel: f64,
    /// 1 on the way to where the crew was going, 0 away from it.
    pub alignment: f64,
    /// Share of the hull which the worst known gun cannot hit.
    pub occlusion: f64,
    pub exposure: f64,
    /// Degrees.
    pub slope: f64,
    pub congestion: f64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Phase {
    Approach,
    Hold,
    Peek,
    Return,
}

/// Why a crew goes behind something.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Need {
    /// For a better fight.
    Tactical,
    /// It was hit, or enemies fire from two sides.
    Urgent,
    /// It has too little health left to come out again.
    Shelter,
}

/// The gun of this crew, as far as coming out depends on it.
#[derive(Clone, Copy, Debug, Default)]
pub struct Gun {
    /// Rounds which the crew fired so far.
    pub shots: u64,
    pub ready: bool,
    pub bursting: bool,
    /// The magazine or a running burst still owes a round after the last one.
    pub follows: bool,
    /// Seconds until the next round.
    pub reload: f64,
    /// The hull still rolls to its exact place, which the source does not ask.
    pub rolling: bool,
}

/// What a manoeuvre asks the crew to do now.
#[derive(Clone, Copy, Debug)]
pub struct Step {
    pub mode: Mode,
    pub goal: Vec3,
    pub face: Option<Vec3>,
    pub hold: bool,
}

struct Report {
    target: u32,
    at: f64,
    candidates: Vec<Candidate>,
}

struct Manoeuvre {
    target: u32,
    candidate: Candidate,
    phase: Phase,
    until: Option<f64>,
    best: f64,
    progress_at: f64,
    /// Choose again after one sortie.
    refresh: bool,
    face: Vec3,
    shots: u64,
}

impl Manoeuvre {
    fn begin(&mut self, phase: Phase, now: f64, distance: f64) {
        (self.phase, self.until) = (phase, None);
        (self.best, self.progress_at) = (distance, now);
    }

    fn stuck(&mut self, distance: f64, now: f64) -> bool {
        if distance + PROGRESS < self.best {
            (self.best, self.progress_at) = (distance, now);
        }
        now - self.progress_at >= PROGRESS_TIMEOUT
    }
}

pub struct Cover {
    /// How often this crew does the right thing.
    pub(crate) chance: f64,
    habit: u64,
    report: Option<Report>,
    manoeuvre: Option<Manoeuvre>,
    failures: BTreeMap<i64, f64>,
}

/// Two crews do not share one place of this size.
fn cell(place: Vec3) -> (i32, i32) {
    let of = |value: f64| (value / 8.).round() as i32;
    (of(place.0[0]), of(place.0[2]))
}

impl Cover {
    pub fn new(chance: f64, random: &mut Random) -> Self {
        Self {
            chance,
            habit: (random.uniform() * 2f64.powi(53)) as u64,
            report: None,
            manoeuvre: None,
            failures: BTreeMap::new(),
        }
    }

    /// The same question of one battle always gets the same answer.
    fn shows(&self, competence: u64, occasion: u64) -> bool {
        let mut stream = self.habit ^ (competence << 56);
        stream ^= occasion.wrapping_mul(0xff51_afd7_ed55_8ccd);
        Random::seeded(stream).uniform() < self.chance
    }

    /// Whether a survey against this enemy could be of any use.
    pub fn interested(&self, target: u32) -> bool {
        self.manoeuvre.is_some()
            || self.shows(URGENT, target.into())
            || self.shows(TACTICAL, target.into())
    }

    pub fn learn(&mut self, target: u32, candidates: Vec<Candidate>, now: f64) {
        if !candidates.is_empty() {
            self.report = Some(Report {
                target,
                at: now,
                candidates,
            });
        }
    }

    /// An enemy which the team lost makes what was measured against it useless.
    pub fn forget_unseen(&mut self, seen: &BTreeSet<u32>) {
        self.report = self.report.take().filter(|v| seen.contains(&v.target));
        let of = self.report.as_ref().map(|report| report.target);
        self.manoeuvre = self.manoeuvre.take().filter(|v| of == Some(v.target));
    }

    pub fn leave(&mut self) {
        self.manoeuvre = None;
    }

    /// The enemy against whom this crew uses cover now.
    pub fn target(&self) -> Option<u32> {
        self.manoeuvre.as_ref().map(|known| known.target)
    }

    /// The place in use, which is measured again by every survey.
    pub fn place(&self) -> Option<Candidate> {
        self.manoeuvre.as_ref().map(|known| known.candidate)
    }

    pub fn taken(&self) -> Option<(i32, i32)> {
        self.place().map(|candidate| cell(candidate.place))
    }

    /// Select or keep the place against this enemy.
    fn choose(
        &mut self,
        target: u32,
        need: Need,
        traits: &Personality,
        position: Vec3,
        taken: &BTreeSet<(i32, i32)>,
        now: f64,
    ) -> Option<&mut Manoeuvre> {
        let report = self
            .report
            .as_ref()
            .filter(|report| report.target == target && now - report.at <= REPORT_TTL);
        let urgent = need != Need::Tactical;
        let more = |value: f64| if urgent { value } else { 0. };
        let score = |v: &Candidate| {
            v.occlusion * (26. + traits.caution * 18. + more(22.))
                - v.travel * (0.035 + traits.caution * 0.035 + more(0.045))
                - v.exposure * (28. + more(20.))
                + v.alignment * 22.
                - v.slope * 1.4
                - v.congestion * 18.
        };
        let mut usable: Vec<Candidate> = report
            .map_or(&[][..], |report| &report.candidates)
            .iter()
            .copied()
            .filter(|v| v.slope <= MAX_SLOPE && v.occlusion >= MIN_OCCLUSION)
            .filter(|v| self.failures.get(&v.id).is_none_or(|until| *until <= now))
            .collect();
        usable.sort_by(|a, b| {
            score(b)
                .total_cmp(&score(a))
                .then(a.travel.total_cmp(&b.travel))
                .then(a.id.cmp(&b.id))
        });
        let free = |v: &&Candidate| !taken.contains(&cell(v.place));
        let Some(&first) = usable.iter().find(free).or(usable.first()) else {
            self.manoeuvre = None;
            return None;
        };
        let current = self
            .manoeuvre
            .take()
            .filter(|known| known.target == target && !known.refresh)
            .and_then(|known| {
                let candidate = *usable.iter().find(|v| v.id == known.candidate.id)?;
                Some(Manoeuvre { candidate, ..known })
            });
        Some(self.manoeuvre.insert(current.unwrap_or_else(|| Manoeuvre {
            target,
            candidate: first,
            phase: Phase::Approach,
            until: None,
            best: distance(first.place, position),
            progress_at: now,
            refresh: false,
            face: Vec3::default(),
            shots: 0,
        })))
    }

    /// `_apply_cover_order`: go on with the manoeuvre, or begin one.
    #[allow(clippy::too_many_arguments)]
    pub fn step(
        &mut self,
        (target, face): (u32, Vec3),
        need: Need,
        traits: &Personality,
        position: Vec3,
        gun: &Gun,
        taken: &BTreeSet<(i32, i32)>,
        now: f64,
    ) -> Option<Step> {
        let competence = if need == Need::Tactical {
            TACTICAL
        } else {
            URGENT
        };
        if !self.shows(competence, target.into()) {
            self.manoeuvre = None;
            return None;
        }
        let mut taken = taken.clone();
        for _ in 0..2 {
            let known = self.choose(target, need, traits, position, &taken, now)?;
            let goal = if known.phase == Phase::Peek {
                known.candidate.peek
            } else {
                known.candidate.place
            };
            let left = distance(goal, position);
            if known.phase == Phase::Hold || left <= ARRIVAL || !known.stuck(left, now) {
                let id = known.candidate.id as u64;
                let peeks = self.shows(PEEK, id);
                let known = self.manoeuvre.as_mut()?;
                return Some(known.advance(need, traits, position, face, gun, peeks, now));
            }
            let id = known.candidate.id;
            taken.extend(self.taken());
            self.failures.retain(|_, until| *until > now);
            self.failures.insert(id, now + RETRY);
            self.manoeuvre = None;
        }
        None
    }
}

impl Manoeuvre {
    #[allow(clippy::too_many_arguments)]
    fn advance(
        &mut self,
        need: Need,
        traits: &Personality,
        position: Vec3,
        face: Vec3,
        gun: &Gun,
        peeks: bool,
        now: f64,
    ) -> Step {
        let Candidate { place, peek, .. } = self.candidate;
        let [home, out] = [place, peek].map(|goal| distance(goal, position));
        let exposed = 1. + traits.aggression * 1.8;
        if need != Need::Tactical && self.phase == Phase::Peek {
            self.begin(Phase::Return, now, home);
        }
        match self.phase {
            Phase::Approach | Phase::Return if home <= ARRIVAL => {
                self.refresh |= self.phase == Phase::Return;
                self.begin(Phase::Hold, now, 0.);
                self.until = Some(now + 0.65 + traits.patience * 1.35);
                self.face = face;
            }
            Phase::Hold
                if need == Need::Tactical
                    && self.until.is_none_or(|until| now >= until)
                    && gun.ready
                    && peeks =>
            {
                self.begin(Phase::Peek, now, out);
                self.shots = gun.shots;
            }
            Phase::Peek if out <= ARRIVAL && (!gun.rolling || gun.shots > self.shots) => {
                let until = *self.until.get_or_insert(now + exposed);
                let fired = gun.shots > self.shots;
                if fired && gun.follows {
                    self.shots = gun.shots;
                    self.until = Some(now + gun.reload.max(exposed));
                } else if fired || (!gun.bursting && now >= until) {
                    self.begin(Phase::Return, now, home);
                }
            }
            _ => {}
        }
        let (mode, goal) = match self.phase {
            Phase::Approach => (Mode::TakeCover, place),
            Phase::Hold => (Mode::CoverHold, place),
            Phase::Peek => (Mode::CoverPeek, peek),
            Phase::Return => (Mode::CoverReturn, place),
        };
        Step {
            mode,
            goal,
            face: (self.phase == Phase::Hold).then_some(self.face),
            hold: self.phase == Phase::Hold || self.phase == Phase::Peek && out <= ARRIVAL,
        }
    }
}

/// `search_offsets`: back from the enemy and to the side, in turns.
fn offsets([half_length, half_width]: [f64; 2], turn: usize) -> impl Iterator<Item = [f64; 2]> {
    let radius = half_length.max(half_width) * 4.;
    (0..PLACES).map(move |index| match (turn + index) % 17 {
        0 => [0., 0.],
        index => {
            let scale = if index > 8 { 2. } else { 1. };
            let angle = ((index - 1) % 8) as f64 * std::f64::consts::FRAC_PI_4;
            [angle.cos() * radius * scale, angle.sin() * radius * scale]
        }
    })
}

/// What one survey looks at. The first threat is the enemy to fight.
pub struct Survey<'a> {
    pub graph: &'a Graph,
    pub scene: &'a CollisionScene,
    pub own: &'a Target,
    pub half: [f64; 2],
    pub threats: &'a [&'a Target],
    pub wrecks: &'a [&'a Target],
    pub allies: &'a [Vec3],
    /// Where the crew goes now.
    pub route: Vec3,
    /// Counts the surveys of this crew.
    pub turn: usize,
}

impl Survey<'_> {
    /// The vehicle standing at a place with its present heading.
    fn stand(&self, place: Vec3) -> Option<Target> {
        let height = self.graph.ground(place)?;
        let yaw = self.own.pose().yaw;
        let (sine, cosine) = yaw.sin_cos();
        let ground = |along: f64, across: f64| {
            let point =
                place + Vec3([sine, 0., cosine]) * along + Vec3([cosine, 0., -sine]) * across;
            let at = |offset: f64| Vec3([point.0[0], height + offset, point.0[2]]);
            match self.scene.vehicle_raycast(at(3.), at(-3.)) {
                Ok(Trace::Hit { hit }) => Some(hit.position().0[1]),
                _ => None,
            }
        };
        let [length, width] = self.half;
        let (front, back) = (ground(length, 0.)?, ground(-length, 0.)?);
        let (right, left) = (ground(0., width)?, ground(0., -width)?);
        let mut own = self.own.clone();
        own.place(Pose {
            position: Vec3([place.0[0], (front + back + right + left) / 4., place.0[2]]),
            pitch: (back - front).atan2(2. * length),
            roll: (right - left).atan2(2. * width),
            yaw,
            ..Pose::default()
        });
        let pose = own.pose();
        let slope = pose.pitch.tan().hypot(pose.roll.tan()).atan().to_degrees();
        (slope <= MAX_SLOPE).then_some(own)
    }

    /// Share of these points which the worst known gun can hit.
    fn exposure(&self, points: &[Vec3]) -> f64 {
        let seen = |threat: &&Target| {
            let Ok((origin, _)) = threat.muzzle_ray() else {
                return 1.;
            };
            let open =
                |point: &&Vec3| opponent::line_open(origin, **point, self.scene, self.wrecks);
            points.iter().filter(open).count() as f64 / points.len() as f64
        };
        self.threats.iter().map(seen).fold(0., f64::max)
    }

    fn measure(
        &self,
        id: i64,
        place: Vec3,
        peek: Vec3,
        shoots: &impl Fn(&Target) -> bool,
    ) -> Option<Candidate> {
        let (graph, current) = (self.graph, self.own.pose().position);
        let dry = |point: Vec3| graph.supports(point) && !graph.wades(point);
        if !dry(place)
            || !dry(peek)
            || !graph.segment_clear(current, place)
            || !graph.segment_clear(place, peek)
            || !graph.segment_clear(peek, place)
        {
            return None;
        }
        let hull = self.stand(place)?;
        let hidden = self.exposure(&hull.body_points());
        if hidden > 0.5 {
            return None;
        }
        let out = self.stand(peek).filter(shoots)?;
        let seen = self.exposure(&out.body_points());
        let mut halfway = hull.clone();
        halfway.place(Pose {
            position: (current + hull.pose().position) * 0.5,
            ..hull.pose()
        });
        let approach = self.exposure(&halfway.body_points()[..2]);
        let (way, route) = (place - current, self.route - current);
        let travel = way.0[0].hypot(way.0[2]);
        let length = route.0[0].hypot(route.0[2]);
        let along = way.0[0] * route.0[0] + way.0[2] * route.0[2];
        let near = |ally: &&Vec3| (0.5..ALLY_METRES).contains(&distance(place, **ally));
        Some(Candidate {
            id,
            place: hull.pose().position,
            peek: out.pose().position,
            travel,
            alignment: if travel > 0.1 && length > 0.1 {
                (0.5 + 0.5 * along / (travel * length)).clamp(0., 1.)
            } else {
                0.5
            },
            occlusion: 1. - hidden,
            exposure: (hidden + seen + approach) / 3.,
            slope: hull
                .pose()
                .pitch
                .abs()
                .max(hull.pose().roll.abs())
                .to_degrees(),
            congestion: (self.allies.iter().filter(near).count() as f64 / 3.).min(1.),
        })
    }

    /// Measure the place in use and a few new ones. `shoots` says whether the
    /// gun of a vehicle standing there reaches the enemy.
    pub fn run(&self, used: Option<Candidate>, shoots: impl Fn(&Target) -> bool) -> Vec<Candidate> {
        let current = self.own.pose().position;
        let Some(enemy) = self.threats.first().map(|enemy| enemy.pose().position) else {
            return Vec::new();
        };
        let range = distance(enemy, current);
        if range < 2. {
            return Vec::new();
        }
        let away = Vec3([
            (current.0[0] - enemy.0[0]) / range,
            0.,
            (current.0[2] - enemy.0[2]) / range,
        ]);
        let right = Vec3([away.0[2], 0., -away.0[0]]);
        let side = if self.turn % 2 == 1 { -1. } else { 1. };
        let used = used.and_then(|v| self.measure(v.id, v.place, v.peek, &shoots));
        let places = offsets(self.half, self.turn).filter_map(|[back, lateral]| {
            let place = current + away * back + right * lateral;
            let part = |value: f64| (value / 4.).round() as i64;
            let id = (part(place.0[0]) << 24) ^ (part(place.0[2]) << 1) ^ i64::from(side > 0.);
            if used.is_some_and(|used| used.id == id) {
                return None;
            }
            let peek = place + right * (self.half[1] * 3. * side);
            self.measure(id, place, peek, &shoots)
        });
        used.into_iter().chain(places).collect()
    }
}

#[cfg(test)]
#[path = "cover_tests.rs"]
mod tests;
