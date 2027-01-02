//! Local steering of a server crew: a port of ai/driver.py's LocalDriver.
//!
//! Every other vehicle is only an obstacle here, so formation slots,
//! traffic waits and wreck avoidance are not joined. Nor is the terminal braking
//! distance: the native drive brakes by itself once its signals are released.
use crate::{geometry::Vec3, gunnery::wrap, navigation::distance};
use std::f64::consts::{FRAC_PI_2, PI, TAU};

pub const ARRIVAL_RADIUS: f64 = 1.5;
const OFFSETS: [f64; 9] = [0., 0.42, -0.42, 0.78, -0.78, 1.18, -1.18, 1.55, -1.55];
const BUCKETS: usize = 24;
const RECOVERY_YAW: f64 = 0.85;
const RECOVERY_SWEEP: [f64; 4] = [0.25, 0.5, 0.75, 1.];
const STUCK_SECONDS: f64 = 1.8;
const RECOVERY_SECONDS: f64 = 0.85;
const FAILURE_TTL: f64 = 2.;
/// `_recovery_timing_phase` of the first formation slot.
const TIMING_PHASE: f64 = 0.5 / 15.;
/// Turn which commands the full traverse.
pub const FULL_TURN: f64 = 0.58;

/// Another hull as the source's flat rectangle.
#[derive(Clone, Copy, Debug)]
pub struct Obstacle {
    pub position: Vec3,
    pub yaw: f64,
    /// Half length and half width.
    pub half: [f64; 2],
}

impl Obstacle {
    pub(crate) fn of(body: &crate::hull_contact::Body) -> Self {
        Self {
            position: Vec3(body.position),
            yaw: body.yaw,
            half: [body.shape.half_length, body.shape.half_width],
        }
    }

    /// 2D separating axes of two rectangles, yaw measured from +Z.
    pub(crate) fn overlaps(&self, other: &Self) -> bool {
        let axes = |yaw: f64| {
            let (sine, cosine) = yaw.sin_cos();
            [[sine, cosine], [cosine, -sine]]
        };
        let (first, second) = (axes(self.yaw), axes(other.yaw));
        let delta = other.position - self.position;
        first.iter().chain(&second).all(|axis| {
            let along = |vector: [f64; 2]| (vector[0] * axis[0] + vector[1] * axis[1]).abs();
            let radius = |axes: [[f64; 2]; 2], half: [f64; 2]| {
                along(axes[0]) * half[0] + along(axes[1]) * half[1]
            };
            along([delta.0[0], delta.0[2]]) <= radius(first, self.half) + radius(second, other.half)
        })
    }

    fn level_with(&self, position: Vec3) -> bool {
        (self.position.0[1] - position.0[1]).abs() <= 5.
    }
}

/// What the driver can ask about the ground around it.
pub trait Surroundings {
    /// Is one heading drivable, over a bounded distance if given?
    fn clear(&self, yaw: f64, distance: Option<f64>) -> bool;
    /// Does the standing hull fit at this heading?
    fn fits(&self, yaw: f64) -> bool;
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Action {
    #[default]
    Arrived,
    Drive,
    Avoid,
    Reverse,
    Pivot,
    Blocked,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Steering {
    pub throttle: f64,
    /// Positive turns right; a reversing hull turns the other way.
    pub turn: f64,
    pub yaw: f64,
    pub action: Action,
}

pub struct Situation<'a> {
    pub hull: Obstacle,
    pub target: Vec3,
    /// Nearby vehicles and wrecks.
    pub neighbours: &'a [Obstacle],
    pub surroundings: &'a dyn Surroundings,
    /// False for a commanded hold, which is never a stuck tank.
    pub moving: bool,
    /// Radius of the tightest turn at the present pace; zero when unknown.
    pub turning: f64,
    pub seconds: f64,
}

#[derive(Default)]
pub struct Driver {
    last_position: Option<Vec3>,
    clock: f64,
    stuck: f64,
    recovery: f64,
    recoveries: u32,
    recovery_side: f64,
    steering: Option<f64>,
    avoiding: bool,
    plan_age: f64,
    last_clear: Option<f64>,
    failed: [f64; BUCKETS],
    /// Fixed heading anchor and the best alignment reached with it.
    progress: Option<(f64, f64)>,
}

fn bucket(yaw: f64) -> usize {
    let anchored = (yaw + PI).rem_euclid(TAU);
    (anchored * BUCKETS as f64 / TAU + 0.5).floor() as usize % BUCKETS
}

impl Driver {
    fn failure(&self, yaw: f64) -> f64 {
        let expires = self.failed[bucket(yaw)];
        if expires <= self.clock {
            0.
        } else {
            3. + (expires - self.clock) / FAILURE_TTL
        }
    }

    fn rest(&mut self, position: Option<Vec3>, yaw: f64) -> Steering {
        (self.stuck, self.recovery, self.recovery_side) = (0., 0., 0.);
        (self.steering, self.progress) = (None, None);
        if position.is_some() {
            self.last_position = position;
        }
        halt(yaw, Action::Arrived)
    }

    /// Prefer the less occupied pivot arc, then alternate.
    fn side(&self, situation: &Situation) -> f64 {
        let hull = situation.hull;
        let occupied = |side: f64| {
            RECOVERY_SWEEP
                .iter()
                .filter(|&part| {
                    let turned = Obstacle {
                        yaw: hull.yaw + side * RECOVERY_YAW * part,
                        ..hull
                    };
                    situation
                        .neighbours
                        .iter()
                        .any(|other| other.level_with(hull.position) && turned.overlaps(other))
                })
                .count()
        };
        match occupied(-1.).cmp(&occupied(1.)) {
            std::cmp::Ordering::Less => -1.,
            std::cmp::Ordering::Greater => 1.,
            _ if self.recoveries % 2 == 1 => 1.,
            _ => -1.,
        }
    }

    fn recover(&mut self, situation: &Situation) -> Steering {
        let (hull, around) = (situation.hull, situation.surroundings);
        let yaw = hull.yaw;
        if self.recovery_side == 0. {
            self.recovery_side = self.side(situation);
        }
        // The escape backs over a hull length, not over a travel horizon.
        let escape = hull.half[0] * 1.6;
        let (sine, cosine) = yaw.sin_cos();
        let sweep = Obstacle {
            position: hull.position - Vec3([sine, 0., cosine]) * (escape * 0.5),
            half: [hull.half[0] + escape * 0.5, hull.half[1]],
            ..hull
        };
        let occupied = situation
            .neighbours
            .iter()
            .any(|other| other.level_with(hull.position) && sweep.overlaps(other));
        if !around.clear(yaw + PI, Some(escape)) || occupied {
            let fits = |side: f64| {
                RECOVERY_SWEEP
                    .iter()
                    .all(|part| around.fits(yaw + side * RECOVERY_YAW * part))
            };
            if !fits(self.recovery_side) {
                if !fits(-self.recovery_side) {
                    return halt(yaw, Action::Blocked);
                }
                self.recovery_side = -self.recovery_side;
            }
            return Steering {
                throttle: 0.,
                turn: self.recovery_side,
                yaw: yaw + self.recovery_side * RECOVERY_YAW,
                action: Action::Pivot,
            };
        }
        // Drop the turn where the swinging rear would park across a passage.
        let side = self.recovery_side;
        let swings = RECOVERY_SWEEP
            .iter()
            .all(|part| around.clear(yaw + PI + side * RECOVERY_YAW * part, Some(escape)));
        Steering {
            throttle: -0.72,
            turn: if swings { -side } else { 0. },
            yaw: if swings {
                yaw + side * RECOVERY_YAW
            } else {
                yaw
            },
            action: Action::Reverse,
        }
    }

    pub fn drive(&mut self, situation: &Situation) -> Steering {
        let &Situation {
            hull,
            target,
            seconds,
            ..
        } = situation;
        let (position, yaw) = (hull.position, hull.yaw);
        let known = *self.last_position.get_or_insert(position);
        self.clock += seconds;
        self.plan_age += seconds;
        if !situation.moving {
            return self.rest(None, yaw);
        }
        let remaining = distance(position, target);
        if remaining <= ARRIVAL_RADIUS {
            return self.rest(Some(position), yaw);
        }
        let delta = target - position;
        let desired = delta.0[0].atan2(delta.0[2]);
        let error = wrap(desired - yaw).abs();
        // Only a new best alignment is progress, so a wagging hull is stuck.
        let moved = distance(position, known) >= 0.08;
        let mut turning = false;
        match &mut self.progress {
            Some((anchor, best)) if !moved && wrap(desired - *anchor).abs() <= 0.12 => {
                let error = wrap(*anchor - yaw).abs();
                if error + 0.002 < *best {
                    (*best, turning) = (error, true);
                }
            }
            progress => *progress = Some((desired, error)),
        }
        if moved {
            (self.last_position, self.stuck) = (Some(position), 0.);
        } else if turning {
            self.stuck = (self.stuck - seconds).max(0.);
        } else {
            self.stuck += seconds;
        }
        let threshold = STUCK_SECONDS + TIMING_PHASE * 0.42;
        if self.recovery > 0. {
            self.recovery = (self.recovery - seconds).max(0.);
            if self.recovery == 0. {
                self.recoveries += 1;
                (self.recovery_side, self.stuck) = (0., 0.);
                self.progress = None;
            }
        } else if self.stuck >= threshold {
            if let Some(clear) = self.last_clear {
                self.failed[bucket(clear)] = self.clock + FAILURE_TTL;
            }
            self.recovery = RECOVERY_SECONDS + TIMING_PHASE * 0.28;
            self.recovery_side = self.side(situation);
        }
        if self.recovery > 0. {
            return self.recover(situation);
        }
        let clear = |yaw: f64| situation.surroundings.clear(yaw, None);
        // Keep an avoidance branch long enough to pass the obstacle.
        let hold = if self.avoiding { 1.2 } else { 0.35 };
        let kept = self.steering.filter(|&old| {
            self.plan_age < hold
                && wrap(desired - old).abs() < 2.15
                && self.failure(old) <= 0.
                && clear(old)
        });
        let chosen = kept.or_else(|| {
            let mut fan = OFFSETS.map(|offset| {
                let candidate = desired + offset;
                (offset.abs() + self.failure(candidate), candidate)
            });
            fan.sort_by(|a, b| a.0.total_cmp(&b.0));
            let choice = fan.iter().map(|&(_, yaw)| yaw).find(|&yaw| clear(yaw));
            if let Some(choice) = choice {
                self.avoiding = wrap(choice - desired).abs() > 0.05;
            }
            self.plan_age = 0.;
            choice
        });
        let Some(chosen) = chosen else {
            self.stuck = self.stuck.max(threshold);
            return halt(yaw, Action::Blocked);
        };
        self.last_clear = Some(chosen);
        if self
            .steering
            .is_none_or(|old| wrap(chosen - old).abs() > 0.04)
        {
            self.steering = Some(chosen);
        }
        let delta = wrap(chosen - yaw);
        let grade = (target.0[1] - position.0[1]) / remaining.max(0.1);
        // Enter a climb square to the slope and turn round on the spot.
        let pivots = (grade > 0.1 && delta.abs() > 0.3 && !self.avoiding)
            || delta.abs() > FRAC_PI_2
            || (!self.avoiding && error > FRAC_PI_2)
            || (!self.avoiding && circles(situation.turning, remaining, error));
        Steering {
            throttle: if pivots { 0. } else { 1. },
            turn: (delta / FULL_TURN).clamp(-1., 1.),
            yaw: chosen,
            action: if self.avoiding {
                Action::Avoid
            } else {
                Action::Drive
            },
        }
    }
}

/// Not a source law: the native machine keeps its pace through a turn, so a
/// point inside its turning circle is orbited forever unless it turns in place.
fn circles(turning: f64, remaining: f64, error: f64) -> bool {
    let (aside, ahead) = (remaining * error.sin(), remaining * error.cos());
    turning > ARRIVAL_RADIUS && (turning - aside).hypot(ahead) < turning - ARRIVAL_RADIUS
}

fn halt(yaw: f64, action: Action) -> Steering {
    Steering {
        throttle: 0.,
        turn: 0.,
        yaw,
        action,
    }
}

/// The adapter's facing turn while the hull itself stands.
pub fn face(yaw: f64, position: Vec3, point: Vec3) -> f64 {
    let delta = point - position;
    if delta.0[0].hypot(delta.0[2]) <= 0.1 {
        return 0.;
    }
    (wrap(delta.0[0].atan2(delta.0[2]) - yaw) / FULL_TURN).clamp(-1., 1.)
}

#[cfg(test)]
#[path = "driver_tests.rs"]
mod tests;
