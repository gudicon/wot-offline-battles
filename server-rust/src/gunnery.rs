//! Gun-laying laws ported from the working adapter's Bot gunner: the ballistic
//! intercept of ballistics.py, turret and gun slew limits, the dispersion clock
//! of _BotGunState and the skill ratings of bot_gunnery.py. Their numbers are
//! that project's product choice, not retail data. The client sends the values
//! of the default full crew; module damage and crew losses come from critical.rs.
use crate::critical::Factors;
use crate::driver::FULL_TURN;
use crate::geometry::Vec3;
use serde::{Deserialize, Serialize};
use std::f64::consts::{PI, TAU};

/// Slack of a full traverse, and how far inside its arc a gun counts as bearing.
const FULL_ARC_SLACK: f64 = 0.1;
const ARC_MARGIN: f64 = 0.04;
const MAX_FLIGHT_SECONDS: f64 = 20.;
const AIM_BIAS_SECONDS: f64 = 1.5;
const VERTICAL_BIAS_SHARE: f64 = 0.45;
const MAX_AIM_OFFSET_METRES: f64 = 8.;
/// The rookie, regular, veteran and elite tiers on the rating axis.
const RATINGS: [f64; 4] = [0., 0.34, 0.67, 1.];
pub const REGULAR: f64 = RATINGS[1];
/// Crew levels which the exact client has been seen to train.
const CREW_LEVELS: [u32; 3] = [75, 90, 100];

/// How good one crew is: its gunner's habits and the chance that it does the
/// tactically right thing on one occasion.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Skill {
    rating: f64,
    reaction_seconds: f64,
    patience_seconds: f64,
    /// Multiple of the fully aimed circle which counts as aimed.
    converged_factor: f64,
    aim_bias_factor: f64,
    pub lead_error: f64,
}

impl Default for Skill {
    fn default() -> Self {
        Self::of(REGULAR)
    }
}

impl Skill {
    /// `rating_parameters`: the tiers are the nodes, each of them exact.
    pub fn of(rating: f64) -> Self {
        let rating = if rating.is_finite() {
            rating.clamp(0., 1.)
        } else {
            REGULAR
        };
        let value = |row| along(row, rating);
        Self {
            rating,
            reaction_seconds: value([1.2, 0.75, 0.45, 0.25]),
            patience_seconds: value([0.6, 1.1, 1.7, 2.4]),
            converged_factor: value([2.6, 1.8, 1.35, 1.12]),
            aim_bias_factor: value([1.8, 0.85, 0.35, 0.1]),
            lead_error: value([0.45, 0.22, 0.09, 0.02]),
        }
    }

    /// The level to which the client trains this crew.
    pub fn crew_level(&self) -> u32 {
        let level = along([75., 90., 100., 100.], self.rating);
        let away = |proven: &u32| (f64::from(*proven) - level).abs();
        let nearest = CREW_LEVELS
            .into_iter()
            .min_by(|a, b| away(a).total_cmp(&away(b)));
        nearest.unwrap()
    }

    /// The chance of one competence, which a rating up to `onset` never shows.
    pub fn chance(&self, onset: f64) -> f64 {
        ((self.rating - onset) / (1. - onset)).clamp(0., 1.)
    }

    /// Lateral and vertical aim-point offset in metres.
    pub fn offset(&self, error: &AimError, dispersion_angle: f64, distance: f64) -> [f64; 2] {
        let magnitude = (self.aim_bias_factor * dispersion_angle * distance * error.radius)
            .min(MAX_AIM_OFFSET_METRES);
        [
            magnitude * error.azimuth.cos(),
            magnitude * error.azimuth.sin() * VERTICAL_BIAS_SHARE,
        ]
    }

    /// Whether the gunner has reacted and, for an opening shot, finished laying.
    pub fn may_fire(&self, held: f64, laying: f64, factor: f64, opening: bool) -> bool {
        held >= self.reaction_seconds
            && (!opening || factor <= self.converged_factor || laying >= self.patience_seconds)
    }
}

fn along(row: [f64; 4], rating: f64) -> f64 {
    let index = RATINGS[1..3]
        .iter()
        .take_while(|upper| rating > **upper)
        .count();
    let (low, high) = (RATINGS[index], RATINGS[index + 1]);
    let fraction = (rating - low) / (high - low);
    if fraction >= 1. {
        row[index + 1]
    } else {
        row[index] + (row[index + 1] - row[index]) * fraction
    }
}

/// Live descriptor fields of the mounted turret, gun and chassis.
#[derive(Clone, Debug, Deserialize, Serialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Gunnery {
    pub turret_speed: f64,
    pub gun_speed: f64,
    pub yaw_limits: Option<[f64; 2]>,
    /// Yaw/pitch nodes of the #1513 `minPitch` and `maxPitch` curves.
    pub minimum_pitch: Vec<[f64; 2]>,
    pub maximum_pitch: Vec<[f64; 2]>,
    pub static_pitch: Option<f64>,
    pub dispersion_angle: f64,
    pub after_shot: f64,
    /// Bloom of a burst round which is not the last one.
    pub after_shot_in_burst: f64,
    pub turret_factor: f64,
    pub movement_factor: f64,
    pub rotation_factor: f64,
    pub aiming_time: f64,
    /// The same gun in siege mode.
    #[serde(default)]
    pub siege: Option<SiegeGunnery>,
}

/// What siege mode changes in the laying of a gun.
#[derive(Clone, Debug, Deserialize, Serialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct SiegeGunnery {
    pub minimum_pitch: Vec<[f64; 2]>,
    pub maximum_pitch: Vec<[f64; 2]>,
    pub dispersion_angle: f64,
    pub aiming_time: f64,
}

impl Gunnery {
    pub fn validate(&self) -> Result<(), &'static str> {
        let factors = [
            self.turret_speed,
            self.gun_speed,
            self.after_shot,
            self.after_shot_in_burst,
            self.turret_factor,
            self.movement_factor,
            self.rotation_factor,
        ];
        let positive = |value: f64| value.is_finite() && value > 0.;
        let curve = |nodes: &[[f64; 2]]| {
            nodes.len() >= 2
                && nodes.iter().flatten().all(|value| value.is_finite())
                && nodes.windows(2).all(|pair| pair[0][0] < pair[1][0])
        };
        if factors.iter().any(|v| !v.is_finite() || *v < 0.)
            || !positive(self.dispersion_angle)
            || !positive(self.aiming_time)
            || !curve(&self.minimum_pitch)
            || !curve(&self.maximum_pitch)
            || self
                .yaw_limits
                .is_some_and(|[low, high]| !low.is_finite() || !high.is_finite() || low > high)
            || self.static_pitch.is_some_and(|value| !value.is_finite())
        {
            return Err("invalid_gunnery_definition");
        }
        if self.siege.is_some() {
            self.sieged().validate()?;
        }
        Ok(())
    }

    /// The same mount with its damaged turret drive and its hurt or stunned crew.
    pub fn impaired(&self, factors: &Factors) -> Self {
        Self {
            turret_speed: self.turret_speed * factors.turret_speed,
            gun_speed: self.gun_speed * factors.gun_speed,
            movement_factor: self.movement_factor * factors.bloom_movement,
            rotation_factor: self.rotation_factor * factors.bloom_rotation,
            turret_factor: self.turret_factor * factors.bloom_turret,
            aiming_time: self.aiming_time * factors.aiming_time,
            ..self.clone()
        }
    }

    /// This gun while its vehicle is in siege mode.
    pub fn sieged(&self) -> Self {
        let Some(siege) = self.siege.clone() else {
            return self.clone();
        };
        Self {
            minimum_pitch: siege.minimum_pitch,
            maximum_pitch: siege.maximum_pitch,
            dispersion_angle: siege.dispersion_angle,
            aiming_time: siege.aiming_time,
            siege: None,
            ..self.clone()
        }
    }

    /// `wg_calcGunPitchLimits`: float32 interpolation at one local turret yaw.
    pub fn pitch_limits(&self, turret_yaw: f64) -> [f64; 2] {
        let mut yaw = turret_yaw as f32;
        if yaw < 0. {
            yaw += TAU as f32;
        }
        [&self.minimum_pitch, &self.maximum_pitch].map(|nodes| {
            let (mut lower, mut upper) = (0, nodes.len() - 1);
            while upper - lower > 1 {
                let middle = (lower + upper) / 2;
                if yaw > nodes[middle][0] as f32 {
                    lower = middle;
                } else {
                    upper = middle;
                }
            }
            let [low, high] = [nodes[lower], nodes[upper]].map(|node| node.map(|v| v as f32));
            let fraction = (yaw - low[0]) / (high[0] - low[0]);
            f64::from(low[1] * (1. - fraction) + high[1] * fraction)
        })
    }

    /// `_world_solution_reachable`: the raised or lowered gun can take this pitch.
    pub fn reaches(&self, [yaw, pitch]: [f64; 2]) -> bool {
        let [low, high] = self.pitch_limits(yaw);
        (low - 0.0001..=high + 0.0001).contains(&pitch)
    }

    /// A gun which cannot follow a target all around its hull.
    pub fn limited(&self) -> bool {
        self.yaw_limits
            .is_some_and(|[low, high]| low > FULL_ARC_SLACK - PI || high < PI - FULL_ARC_SLACK)
    }

    /// `combat_hull_aim`: the turn of a standing hull whose gun cannot bear on
    /// this local yaw; None while the gun reaches it alone.
    pub fn hull_turn(&self, wanted: f64) -> Option<f64> {
        let [low, high] = self.yaw_limits.filter(|_| self.limited())?;
        let relative = wrap(wanted);
        (!(low + ARC_MARGIN..=high - ARC_MARGIN).contains(&relative))
            .then(|| (relative / FULL_TURN).clamp(-1., 1.))
    }

    /// Move the turret, then the gun, toward one raw local solution.
    pub fn slew(&self, current: [f64; 2], wanted: [f64; 2], seconds: f64) -> [f64; 2] {
        let step = self.turret_speed * seconds;
        let goal = self
            .yaw_limits
            .map_or(wanted[0], |[low, high]| wanted[0].max(low).min(high));
        let mut yaw = wrap(current[0] + wrap(goal - current[0]).clamp(-step, step));
        if let Some([low, high]) = self.yaw_limits {
            yaw = yaw.max(low).min(high);
        }
        let turning = if self.turret_speed > 0. {
            (yaw - wanted[0]).abs() / self.turret_speed
        } else {
            0.
        };
        [
            yaw,
            self.pitch_step(current[1], wanted[1], yaw, turning, seconds),
        ]
    }

    /// `hull_aiming.gun_pitch_step`: static-pitch crossing doubles the speed and
    /// a turning turret slows the gun, so both arrive together.
    fn pitch_step(&self, current: f64, wanted: f64, yaw: f64, turning: f64, seconds: f64) -> f64 {
        if self.gun_speed == 0. {
            return current;
        }
        let [low, high] = self.pitch_limits(yaw);
        let bounded = wanted.min(high).max(low);
        if (current - wanted).abs() < 1e-6 {
            return bounded;
        }
        let difference = bounded - current;
        let mut limit = self.gun_speed * seconds;
        if let Some(rest) = self.static_pitch {
            if difference * (current - rest) < 0. {
                limit *= 2.;
            }
            if turning > 0. {
                limit = limit.min(difference.abs() / turning * seconds);
            }
        }
        if difference.abs() > limit {
            current + limit.copysign(difference)
        } else {
            bounded
        }
    }
}

pub fn wrap(angle: f64) -> f64 {
    let value = angle.rem_euclid(TAU);
    if value > PI { value - TAU } else { value }
}

/// The two parabolas through one point; a gunner tries the low one first.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Arc {
    Low,
    High,
}

/// `(pitch, flight seconds)` of one arc; negative pitch raises the barrel. When
/// only one of the two stays within the flight limit, it answers for both.
fn solve_arc(origin: Vec3, target: Vec3, speed: f64, gravity: f64, arc: Arc) -> Option<(f64, f64)> {
    let delta = target - origin;
    let distance = delta.0[0].hypot(delta.0[2]);
    if speed <= 1. || gravity <= 0.01 || distance <= 0.1 {
        return None;
    }
    let squared = speed * speed;
    let discriminant =
        squared * squared - gravity * (gravity * distance * distance + 2. * delta.0[1] * squared);
    if discriminant < 0. {
        return None;
    }
    let root = discriminant.sqrt();
    let solution = |numerator: f64| {
        let elevation = (numerator / (gravity * distance)).atan();
        let seconds = distance / (speed * elevation.cos());
        (seconds > 0. && seconds <= MAX_FLIGHT_SECONDS).then_some((-elevation, seconds))
    };
    let low = solution(squared - root);
    match arc {
        Arc::Low => low,
        Arc::High => solution(squared + root).or(low),
    }
}

/// Lead a constant-velocity target on the real parabola with the adapter's
/// four fixed-point iterations. Returns the aim point, pitch and flight time.
pub fn intercept(
    origin: Vec3,
    target: Vec3,
    velocity: Vec3,
    speed: f64,
    gravity: f64,
    arc: Arc,
) -> Option<(Vec3, f64, f64)> {
    let mut aim = target;
    for _ in 0..4 {
        let (_, seconds) = solve_arc(origin, aim, speed, gravity, arc)?;
        aim = target + velocity * seconds;
    }
    let (pitch, seconds) = solve_arc(origin, aim, speed, gravity, arc)?;
    Some((aim, pitch, seconds))
}

/// The dispersion clock, as a multiple of the fully aimed circle.
#[derive(Clone, Copy, Debug)]
pub struct Bloom {
    pub factor: f64,
    start: f64,
    elapsed: f64,
    motion: f64,
}

impl Default for Bloom {
    fn default() -> Self {
        Self {
            factor: 1.,
            start: 1.,
            elapsed: 0.,
            motion: 0.,
        }
    }
}

impl Bloom {
    fn open(&mut self, factor: f64) {
        self.factor = factor;
        self.start = factor;
        self.elapsed = 0.;
    }

    /// Hull speed, hull yaw rate and turret yaw rate open the circle.
    /// `dispersion` widens its fully aimed size.
    pub fn advance(&mut self, gunnery: &Gunnery, dispersion: f64, seconds: f64, rates: [f64; 3]) {
        let [hull, rotation, turret] = [
            rates[0] * gunnery.movement_factor,
            rates[1] * gunnery.rotation_factor,
            rates[2] * gunnery.turret_factor,
        ];
        self.motion = hull * hull + rotation * rotation + turret * turret;
        let ideal = dispersion * (1. + self.motion).sqrt();
        let elapsed = self.elapsed + seconds;
        let candidate = self.start * (-elapsed / gunnery.aiming_time.max(0.1)).exp();
        if candidate < ideal {
            self.open(ideal);
        } else {
            self.factor = candidate;
            self.elapsed = elapsed;
        }
    }

    /// `last` tells the final round of a trigger from an earlier burst round.
    pub fn shot(&mut self, gunnery: &Gunnery, dispersion: f64, last: bool) {
        let bloom = if last {
            gunnery.after_shot
        } else {
            gunnery.after_shot_in_burst
        };
        let ideal = dispersion * (1. + self.motion + bloom * bloom).sqrt();
        if self.factor < ideal {
            self.open(ideal);
        }
    }
}

/// One frozen gunner error for one aiming epoch.
#[derive(Clone, Copy, Debug, Default)]
pub struct AimError {
    /// Truncated half-normal in 0..=1 and its direction around the line of sight.
    pub radius: f64,
    pub azimuth: f64,
    pub lead_scale: f64,
}

pub fn bias_epoch(held: f64) -> u64 {
    (held.max(0.) / AIM_BIAS_SECONDS) as u64
}
