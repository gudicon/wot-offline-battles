//! Standard-battle base capture: a port of the working server's `_update_capture`.
//!
//! Each vehicle inside the circle of a hostile base earns points of its own.
//! Leaving, dying or taking damage loses those of that vehicle alone.
use crate::geometry::Vec3;
use serde::Serialize;
use std::collections::{BTreeMap, BTreeSet};

pub const RADIUS: f64 = 50.;
pub const FULL: u32 = 100;
/// At most this many vehicles earn a point in one second.
const WORKING: usize = 3;

/// One living vehicle; its identity orders the turns of a crowded circle.
#[derive(Clone, Copy, Debug)]
pub struct Vehicle {
    pub id: u32,
    pub team: u8,
    pub position: Vec3,
}

/// What the stock team base panel shows.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize)]
pub struct Status {
    pub points: u32,
    pub time_left: f64,
    pub invaders: usize,
    /// An owner inside its own circle does not stop a standard capture.
    pub stopped: bool,
}

#[derive(Default)]
struct Circle {
    invaders: Vec<u32>,
    points: BTreeMap<u32, u32>,
    /// Every point a vehicle ever earned here, also the lost ones.
    earned: BTreeMap<u32, u32>,
    /// Everybody who joined the present capture since its points were zero.
    attempt: BTreeSet<u32>,
    /// Whose turn it is among more invaders than can work at once.
    cursor: usize,
    status: Status,
}

impl Circle {
    fn publish(&mut self, invaders: usize) {
        let points = self.points.values().sum::<u32>().min(FULL);
        let rate = invaders.min(WORKING);
        self.status = Status {
            points,
            time_left: if rate > 0 {
                f64::from(FULL - points) / rate as f64
            } else {
                0.
            },
            invaders,
            stopped: false,
        };
    }

    fn second(&mut self, invaders: &[u32]) {
        self.invaders = invaders.to_vec();
        self.points.retain(|id, _| invaders.contains(id));
        for &id in invaders {
            self.points.entry(id).or_default();
        }
        let points = self.points.values().sum::<u32>().min(FULL);
        if points == 0 {
            self.attempt.clear();
        }
        if invaders.is_empty() {
            self.cursor = 0;
        } else if points < FULL {
            self.attempt.extend(invaders);
            let first = self.cursor % invaders.len();
            let budget = invaders.len().min(WORKING).min((FULL - points) as usize);
            for turn in first..first + budget {
                let id = invaders[turn % invaders.len()];
                *self.points.get_mut(&id).unwrap() += 1;
                *self.earned.entry(id).or_default() += 1;
            }
            self.cursor = (first + budget) % invaders.len();
        }
        self.publish(invaders.len());
    }
}

/// The bases of both teams over one battle.
pub struct Bases {
    places: [Vec3; 2],
    circles: [Circle; 2],
}

impl Bases {
    /// The circles of teams 1 and 2; only X and Z count.
    pub fn new(places: [Vec3; 2]) -> Self {
        Self {
            places,
            circles: Default::default(),
        }
    }

    pub fn reset(&mut self) {
        self.circles = Default::default();
    }

    pub fn status(&self) -> [Status; 2] {
        [self.circles[0].status, self.circles[1].status]
    }

    /// Hostile vehicles which stood in this team's circle at the last second.
    pub fn invaders(&self, team: u8) -> Vec<u32> {
        self.circles[usize::from(team - 1)].invaders.clone()
    }

    /// One whole second. Returns the team whose base has just been captured.
    pub fn second(&mut self, vehicles: &[Vehicle]) -> Option<u8> {
        for (team, (place, circle)) in (1..).zip(self.places.iter().zip(&mut self.circles)) {
            let mut invaders: Vec<u32> = vehicles
                .iter()
                .filter(|vehicle| vehicle.team != team)
                .filter(|vehicle| {
                    let offset = vehicle.position - *place;
                    offset.0[0].powi(2) + offset.0[2].powi(2) <= RADIUS * RADIUS
                })
                .map(|vehicle| vehicle.id)
                .collect();
            invaders.sort_unstable();
            circle.second(&invaders);
            if circle.status.points >= FULL {
                return Some(team);
            }
        }
        None
    }

    /// Who took part in the present capture of each base.
    pub fn attempts(&self) -> [&BTreeSet<u32>; 2] {
        [&self.circles[0].attempt, &self.circles[1].attempt]
    }

    /// Points which each vehicle has earned, whether or not it kept them.
    pub fn earned(&self) -> impl Iterator<Item = (u32, u32)> + '_ {
        let circles = self.circles.iter();
        circles.flat_map(|circle| circle.earned.iter().map(|(&id, &points)| (id, points)))
    }

    /// A hit took health, a module or a crewman of this vehicle. Returns what it lost.
    pub fn hurt(&mut self, id: u32) -> u32 {
        let mut lost = 0;
        for circle in &mut self.circles {
            lost += circle.points.remove(&id).unwrap_or(0);
            if circle.points.is_empty() {
                circle.cursor = 0;
            }
            circle.publish(circle.status.invaders);
            if circle.status.points == 0 {
                circle.attempt.clear();
            }
        }
        lost
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_capture_is_lonely_until_somebody_joins_and_again_after_its_end() {
        let mut bases = Bases::new(Default::default());
        let invader = |id| Vehicle {
            id,
            team: 2,
            position: Vec3::default(),
        };
        let attempt = |bases: &Bases| Vec::from_iter(bases.attempts()[0].iter().copied());
        bases.second(&[invader(5)]);
        assert_eq!(attempt(&bases), [5]);
        bases.second(&[invader(5), invader(6)]);
        bases.second(&[invader(5)]);
        assert_eq!(attempt(&bases), [5, 6]);
        bases.hurt(5);
        assert!(attempt(&bases).is_empty());
        bases.second(&[invader(5)]);
        assert_eq!(attempt(&bases), [5]);
    }
}
