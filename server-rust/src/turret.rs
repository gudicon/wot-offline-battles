//! The turret which a detonated ammunition rack throws off its hull.
//!
//! Ported from turret_detachment.py and the landing of turret_obstacles.py. Its
//! throw is invented there too: the client package has no cell-side launch law.
//! The whole flight is frozen once, so every client shows the same arc.
use crate::{dispersion::Random, geometry::Vec3, hull_contact::Body};
use serde::Serialize;
use std::f64::consts::PI;

const GRAVITY: f64 = 9.81;
const VERTICAL_SPEED: f64 = 10.5;
const DRIFT: [f64; 2] = [1.5, 4.5];
const SPIN: [f64; 2] = [1.1, 2.6];
const STEP_SECONDS: f64 = 0.04;
const MAX_SECONDS: f64 = 8.;
/// A contact while it falls slower than this is a wall, not the ground.
const WALL_DESCENT: f64 = 0.5;
const MAX_DEFLECTIONS: usize = 3;
/// Each one is an entity of its own in the 32-bit client.
pub const MAX_THROWN: usize = 12;

#[derive(Clone, Debug, Serialize)]
pub struct Segment {
    origin: Vec3,
    velocity: Vec3,
    start: f64,
    duration: f64,
}

/// One complete free fall in the client's own record format.
#[derive(Clone, Debug, Serialize)]
pub struct Flight {
    pub origin: Vec3,
    velocity: Vec3,
    segments: Vec<Segment>,
    pub duration: f64,
    pub contact: Option<Vec3>,
    /// Where the turret's own origin comes to rest.
    pub rest: Vec3,
    impact_velocity: Vec3,
    energy: f64,
    landed: bool,
}

/// What clients need to show one thrown turret.
#[derive(Clone, Debug, Serialize)]
pub struct Throw {
    pub vehicle_id: u32,
    pub flight: Flight,
    /// Yaw, pitch and roll at the launch.
    pub attitude: [f64; 3],
    pub spin: [f64; 3],
}

/// One component box below the turret's origin.
#[derive(Clone, Copy, Debug)]
pub struct Part {
    pub center: Vec3,
    pub half: Vec3,
}

impl Part {
    /// A box without a volume belongs to a turret which cannot be thrown.
    pub fn new([low, high]: [Vec3; 2], mount: Vec3) -> Option<Self> {
        (0..3).all(|axis| low.0[axis] < high.0[axis]).then(|| Self {
            center: mount + (low + high) * 0.5,
            half: (high - low) * 0.5,
        })
    }
}

fn between(random: &mut Random, [low, high]: [f64; 2]) -> f64 {
    low + (high - low) * random.uniform()
}

/// `launch_impulse`: velocity and the yaw, pitch and roll rates of the tumble.
pub fn impulse(random: &mut Random) -> (Vec3, [f64; 3]) {
    let heading = between(random, [-PI, PI]);
    let drift = between(random, DRIFT);
    let mut tumble = || {
        let rate = between(random, SPIN);
        if random.uniform() < 0.5 { rate } else { -rate }
    };
    let (pitch, roll) = (tumble(), tumble());
    let yaw = between(random, [-SPIN[1], SPIN[1]]);
    let velocity = Vec3([drift * heading.sin(), VERTICAL_SPEED, drift * heading.cos()]);
    (velocity, [yaw, pitch, roll])
}

fn speed_at(velocity: Vec3, elapsed: f64) -> Vec3 {
    velocity - Vec3([0., GRAVITY * elapsed, 0.])
}

fn place_at(origin: Vec3, velocity: Vec3, elapsed: f64) -> Vec3 {
    origin + velocity * elapsed - Vec3([0., 0.5 * GRAVITY * elapsed * elapsed, 0.])
}

/// `resolve_flight`: walk the arc of the turret's underside, `clearance` below
/// its origin, until the ground stops it. A wall only takes its drift.
pub fn resolve(
    origin: Vec3,
    velocity: Vec3,
    clearance: f64,
    collide: impl Fn(Vec3, Vec3) -> Option<Vec3>,
) -> Flight {
    let below = Vec3([0., clearance, 0.]);
    let mut segments = Vec::new();
    let (mut start, mut push) = (origin, velocity);
    let (mut before, mut time, mut current) = (0., 0., origin);
    let mut landing = None;
    while before + time < MAX_SECONDS {
        let following = (MAX_SECONDS - before).min(time + STEP_SECONDS);
        let next = place_at(start, push, following);
        let Some(point) = collide(current - below, next - below) else {
            (current, time) = (next, following);
            continue;
        };
        let way = next - current;
        let share = (point + below - current).dot(way) / way.dot(way);
        let hit = time + (following - time) * share.clamp(0., 1.);
        if speed_at(push, hit).0[1] > -WALL_DESCENT && segments.len() < MAX_DEFLECTIONS {
            segments.push(Segment {
                origin: start,
                velocity: push,
                start: before,
                duration: time,
            });
            before += time;
            (start, push) = (current, Vec3([0., speed_at(push, time).0[1], 0.]));
            time = 0.;
            continue;
        }
        (landing, time) = (Some(point), hit);
        break;
    }
    segments.push(Segment {
        origin: start,
        velocity: push,
        start: before,
        duration: time,
    });
    let impact_velocity = speed_at(push, time);
    Flight {
        origin,
        velocity,
        segments,
        duration: before + time,
        contact: landing,
        rest: landing.map_or_else(|| place_at(start, push, time), |point| point + below),
        impact_velocity,
        energy: 0.5 * impact_velocity.dot(impact_velocity),
        landed: landing.is_some(),
    }
}

/// `rest_attitude`: it ends up flat on its ring or on its roof.
pub fn rest_attitude(attitude: [f64; 3], spin: [f64; 3], duration: f64) -> [f64; 3] {
    let turned = |axis: usize| attitude[axis] + spin[axis] * duration;
    let flat = |angle: f64| (angle / PI).round() * PI;
    [turned(0), flat(turned(1)), flat(turned(2))]
}

/// A landed box as an obstacle which nobody moves. Its turret lies flat, so the
/// horizontal rectangle is exact.
pub fn obstacle(part: &Part, center: Vec3, yaw: f64) -> Body {
    Body {
        position: center.0,
        yaw,
        velocity: [0.; 2],
        mass: f64::INFINITY,
        shape: crate::hull_contact::Shape {
            half_width: part.half.0[0],
            half_length: part.half.0[2],
            lower: -part.half.0[1],
            upper: part.half.0[1],
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Drift, free falls, duration, rest and energy from turret_detachment.py.
    type Row = ([f64; 2], usize, f64, [f64; 3], f64);
    const EXPECTED: [Row; 3] = [
        (
            [0.0, 3.0],
            1,
            2.2959038381828734,
            [0.0, 0.25, 6.88771151454862],
            76.77406013070522,
        ),
        (
            [3.0, 1.0],
            2,
            2.295903838182873,
            [1.92, 0.25, 0.64],
            72.27406013070518,
        ),
        (
            [-2.0, -4.0],
            1,
            2.2959038381828734,
            [-4.591807676365747, 0.25, -9.183615352731493],
            82.27406013070522,
        ),
    ];

    /// Flat ground at zero and a wall at X = 2, as in the Python run.
    fn scene(start: Vec3, end: Vec3) -> Option<Vec3> {
        let way = end - start;
        let share = if start.0[0] < 2. && end.0[0] >= 2. {
            (2. - start.0[0]) / way.0[0]
        } else if start.0[1] > 0. && end.0[1] <= 0. {
            start.0[1] / -way.0[1]
        } else {
            return None;
        };
        Some(start + way * share)
    }

    fn near(a: f64, b: f64) {
        assert!((a - b).abs() < 1e-9, "{a} {b}");
    }

    #[test]
    fn flights_equal_the_python_source() {
        let origin = Vec3([0., 2., 0.]);
        for (drift, parts, duration, rest, energy) in EXPECTED {
            let flight = resolve(origin, Vec3([drift[0], 10.5, drift[1]]), 0.25, scene);
            assert_eq!(flight.segments.len(), parts);
            near(flight.duration, duration);
            near(flight.energy, energy);
            (0..3).for_each(|axis| near(flight.rest.0[axis], rest[axis]));
            assert!(flight.landed);
        }
        let lost = resolve(origin, Vec3([0., 10.5, 1.]), 0., |_, _| None);
        assert!(!lost.landed && lost.contact.is_none());
        near(lost.duration, MAX_SECONDS);
    }

    #[test]
    fn every_throw_is_inside_the_source_ranges_and_ends_flat() {
        let mut random = Random::seeded(7);
        for _ in 0..200 {
            let (velocity, spin) = impulse(&mut random);
            let drift = velocity.0[0].hypot(velocity.0[2]);
            assert!((DRIFT[0]..=DRIFT[1]).contains(&drift) && velocity.0[1] == VERTICAL_SPEED);
            assert!(spin[0].abs() <= SPIN[1]);
            assert!(
                spin[1..]
                    .iter()
                    .all(|v| (SPIN[0]..=SPIN[1]).contains(&v.abs()))
            );
            let [_, pitch, roll] = rest_attitude([1., 0.1, -0.1], spin, 2.2);
            assert!(pitch.sin().abs() < 1e-12 && roll.sin().abs() < 1e-12);
        }
    }
}
