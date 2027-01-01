//! Frozen point-projectile flights with one owner for scenery and vehicle contact.
use crate::armor::{Power, Shell, Verdict};
use crate::collision::{CollisionHit, CollisionScene, Trace};
use crate::destructibles::Obstacle;
use crate::dispersion::Random;
use crate::geometry::Vec3;
use crate::target::{Chord, Impact, OCCLUSION_EPSILON, Target};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

pub const MAX_ACTIVE_PROJECTILES: usize = 1024;

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Launch {
    pub position: Vec3,
    pub velocity: Vec3,
    pub acceleration: Vec3,
    pub lifetime_us: u64,
}

impl Launch {
    /// Freeze a gun-pivot launch from explicit current model pose and selected
    /// shot data. Ammunition, dispersion and fire admission belong to callers.
    pub fn from_gun(
        mounts: &crate::shot_geometry::Mounts,
        pose: crate::shot_geometry::Pose,
        speed: f64,
        gravity: f64,
        lifetime_us: u64,
    ) -> Result<Self, &'static str> {
        if !speed.is_finite() || speed <= 0. || !gravity.is_finite() || gravity < 0. {
            return Err("invalid selected shot speed or gravity");
        }
        let (position, direction) = mounts.shot(pose)?;
        let launch = Self {
            position,
            velocity: direction * speed,
            acceleration: Vec3([0., -gravity, 0.]),
            lifetime_us,
        };
        launch.validate()?;
        Ok(launch)
    }

    /// End the flight after a travelled path length, like the working
    /// adapter's ProjectileManager. Solving it once from the frozen launch
    /// keeps the endpoint independent of tick cadence and catch-up.
    pub fn limit_distance(mut self, distance: f64) -> Result<Self, &'static str> {
        self.validate()?;
        if !distance.is_finite() || distance <= 0. {
            return Err("invalid projectile range");
        }
        let length = |seconds| path_length(self.velocity, self.acceleration, seconds);
        let (mut low, mut high) = (0, self.lifetime_us);
        if length(high as f64 / 1e6) <= distance {
            return Ok(self);
        }
        while high - low > 1 {
            let middle = low + (high - low) / 2;
            if length(middle as f64 / 1e6) < distance {
                low = middle;
            } else {
                high = middle;
            }
        }
        self.lifetime_us = high;
        Ok(self)
    }

    pub fn validate(&self) -> Result<(), &'static str> {
        if !self.position.finite() || !self.velocity.finite() || !self.acceleration.finite() {
            return Err("non-finite launch vector");
        }
        if self.position.0.iter().any(|v| v.abs() > 1_000_000.0)
            || self.velocity.length() > 10_000.0
            || self.velocity.length() == 0.0
            || self.acceleration.length() > 1_000.0
        {
            return Err("launch vector outside query bounds");
        }
        if self.lifetime_us == 0 || self.lifetime_us > 120_000_000 {
            return Err("lifetime_us must be in 1..120000000");
        }
        Ok(())
    }
}

#[derive(Clone, Copy, Debug, Serialize, PartialEq)]
pub struct RoundIdentity {
    pub generation: u64,
    pub shell_id: u32,
}

/// Damage state frozen at admission. Every plate and victim reuses its rolls.
#[derive(Clone, Copy, Debug)]
pub struct Warhead {
    pub shell: Shell,
    pub max_distance: f64,
    /// Time limit before its reduction to the shell range.
    pub max_lifetime_us: u64,
    /// Source vehicle position: penetration falls with straight range from it.
    pub range_origin: Vec3,
    pub penetration_factor: f64,
    pub rolled_damage: f64,
    /// Starts the stream of module and crew rolls.
    pub critical_seed: u64,
}

#[derive(Clone, Debug, Serialize)]
pub struct Flight {
    pub id: u64,
    pub owner_id: u64,
    pub request_id: u64,
    pub position: Vec3,
    pub velocity: Vec3,
    pub acceleration: Vec3,
    pub age_us: u64,
    pub lifetime_us: u64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub round: Option<RoundIdentity>,
    #[serde(skip)]
    origin: Vec3,
    #[serde(skip)]
    initial_velocity: Vec3,
    /// Age at the start of the current segment; nonzero after a ricochet.
    #[serde(skip)]
    segment_us: u64,
    /// Path length before the current segment.
    #[serde(skip)]
    travelled: f64,
    #[serde(skip)]
    ricochets: u32,
    #[serde(skip)]
    piercing_loss: f64,
    #[serde(skip)]
    warhead: Option<Warhead>,
    /// Module and crew rolls, continued after a ricochet.
    #[serde(skip)]
    random: Random,
}

#[derive(Clone, Debug, Serialize)]
pub struct Terminal {
    pub id: u64,
    pub owner_id: u64,
    pub request_id: u64,
    pub outcome: &'static str,
    pub age_us: f64,
    pub position: Vec3,
    pub hit: Option<CollisionHit>,
    pub failure: Option<&'static str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub round: Option<RoundIdentity>,
    /// Effect on a vehicle, struck directly or caught by the burst.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub impact: Option<Impact>,
    /// What the same burst did to further vehicles.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub others: Vec<Impact>,
}

/// A shell left the vehicle and flies on under the same projectile identity.
#[derive(Clone, Debug, Serialize)]
pub struct Ricochet {
    pub projectile: Flight,
    pub impact: Impact,
}

#[derive(Clone, Debug)]
pub enum Event {
    Ricochet(Box<Ricochet>),
    Terminal(Box<Terminal>),
}

#[derive(Default)]
pub struct Projectiles {
    next_id: u64,
    active: BTreeMap<u64, Flight>,
}

impl Projectiles {
    pub fn launch(
        &mut self,
        owner_id: u64,
        request_id: u64,
        launch: Launch,
    ) -> Result<Flight, &'static str> {
        self.launch_owned(owner_id, request_id, launch, None)
    }

    pub fn launch_round(
        &mut self,
        owner_id: u64,
        request_id: u64,
        launch: Launch,
        round: RoundIdentity,
        warhead: Warhead,
    ) -> Result<Flight, &'static str> {
        if round.generation == 0 || round.shell_id == 0 {
            return Err("invalid_round_identity");
        }
        self.launch_owned(owner_id, request_id, launch, Some((round, warhead)))
    }

    fn launch_owned(
        &mut self,
        owner_id: u64,
        request_id: u64,
        launch: Launch,
        round: Option<(RoundIdentity, Warhead)>,
    ) -> Result<Flight, &'static str> {
        launch.validate()?;
        if self.active.len() >= MAX_ACTIVE_PROJECTILES {
            return Err("projectile capacity reached");
        }
        self.next_id = self
            .next_id
            .checked_add(1)
            .ok_or("projectile id exhausted")?;
        let flight = Flight {
            id: self.next_id,
            owner_id,
            request_id,
            position: launch.position,
            velocity: launch.velocity,
            acceleration: launch.acceleration,
            age_us: 0,
            lifetime_us: launch.lifetime_us,
            round: round.map(|(identity, _)| identity),
            origin: launch.position,
            initial_velocity: launch.velocity,
            segment_us: 0,
            travelled: 0.,
            ricochets: 0,
            piercing_loss: 0.,
            warhead: round.map(|(_, warhead)| warhead),
            random: Random::seeded(round.map_or(0, |(_, warhead)| warhead.critical_seed)),
        };
        self.active.insert(flight.id, flight.clone());
        Ok(flight)
    }

    pub fn snapshot(&self) -> Vec<&Flight> {
        self.active.values().collect()
    }

    /// End every flight where it is, as the end of a battle does.
    pub fn cancel(&mut self, outcome: &'static str) -> Vec<Terminal> {
        let flights = std::mem::take(&mut self.active).into_values();
        flights
            .map(|flight| {
                let age = flight.age_us as f64;
                *flight.terminal(outcome, age, flight.position, None, None, None)
            })
            .collect()
    }

    /// Advance every flight against the scenery and every other owner's vehicle.
    /// A shooter's own shells never strike its vehicle, even after a ricochet.
    /// A shell may ricochet once and continue inside the same interval.
    pub fn advance_against(
        &mut self,
        dt_us: u64,
        scene: &mut CollisionScene,
        vehicles: &mut [&mut Target],
    ) -> Vec<Event> {
        if dt_us == 0 {
            return Vec::new();
        }
        let mut events = Vec::new();
        self.active.retain(|_, flight| {
            let mut remaining = dt_us;
            loop {
                match flight.step(remaining, scene, vehicles) {
                    Step::Flying => return true,
                    Step::Ricochet(ricochet, unused_us) => {
                        events.push(Event::Ricochet(ricochet));
                        remaining = unused_us;
                        if remaining == 0 {
                            return true;
                        }
                    }
                    Step::Ended(terminal) => {
                        events.push(Event::Terminal(terminal));
                        return false;
                    }
                }
            }
        });
        events
    }

    pub fn advance(&mut self, dt_us: u64, scene: &mut CollisionScene) -> Vec<Terminal> {
        self.advance_against(dt_us, scene, &mut [])
            .into_iter()
            .filter_map(|event| match event {
                Event::Terminal(terminal) => Some(*terminal),
                Event::Ricochet(_) => None,
            })
            .collect()
    }
}

/// The working adapter ends a shell with less than 1 mm of piercing left.
const MINIMUM_PIERCING: f64 = 1.;

enum Step {
    Flying,
    Ricochet(Box<Ricochet>, u64),
    Ended(Box<Terminal>),
}

/// Straight-chord length for vehicle queries. At 1/30 s a 9.81 m/s2 arc leaves
/// its chord by 1.4 mm, the same resolution as the working adapter's frame.
const CHORD_US: u64 = 33_334;

impl Flight {
    /// Point on the current segment, `us` microseconds after its launch.
    fn point(&self, us: f64) -> (Vec3, Vec3) {
        let t = us / 1e6;
        (
            self.origin + self.initial_velocity * t + self.acceleration * (0.5 * t * t),
            self.initial_velocity + self.acceleration * t,
        )
    }

    fn end(
        &self,
        outcome: &'static str,
        age_us: f64,
        position: Vec3,
        hit: Option<CollisionHit>,
        failure: Option<&'static str>,
        impact: Option<Impact>,
    ) -> Step {
        Step::Ended(self.terminal(outcome, age_us, position, hit, failure, impact))
    }

    fn terminal(
        &self,
        outcome: &'static str,
        age_us: f64,
        position: Vec3,
        hit: Option<CollisionHit>,
        failure: Option<&'static str>,
        impact: Option<Impact>,
    ) -> Box<Terminal> {
        Box::new(Terminal {
            id: self.id,
            owner_id: self.owner_id,
            request_id: self.request_id,
            outcome,
            age_us,
            position,
            hit,
            failure,
            round: self.round,
            impact,
            others: Vec::new(),
        })
    }

    /// First vehicle contact before `limit_us` of this interval, as its chord
    /// and time. Scenery wins only when it is nearer than the vehicle face.
    fn vehicle_contact(
        &self,
        target: &Target,
        interval_us: u64,
        scenery_us: Option<f64>,
    ) -> Option<(Chord, f64, f64)> {
        let base = (self.age_us - self.segment_us) as f64;
        let mut from = 0;
        while from < interval_us && scenery_us.is_none_or(|limit| from as f64 <= limit) {
            let to = (from + CHORD_US).min(interval_us);
            let (start, _) = self.point(base + from as f64);
            let (end, _) = self.point(base + to as f64);
            let delta = end - start;
            let length = delta.length();
            if length > 1e-6 {
                let chord = Chord {
                    start,
                    direction: delta * (1. / length),
                    length,
                };
                let blocked = scenery_us
                    .filter(|&limit| limit <= to as f64)
                    .map(|limit| (self.point(base + limit).0 - start).length());
                if let Some(distance) = target.first_contact(chord) {
                    if blocked.is_none_or(|limit| distance <= limit + OCCLUSION_EPSILON) {
                        let time = from as f64 + (to - from) as f64 * (distance / length);
                        return Some((chord, distance, time));
                    }
                }
            }
            from = to;
        }
        None
    }

    fn step(
        &mut self,
        dt_us: u64,
        scene: &mut CollisionScene,
        vehicles: &mut [&mut Target],
    ) -> Step {
        // Every retry has one intact object less on this shell's way.
        loop {
            if let Some(step) = self.attempt(dt_us, scene, vehicles) {
                return step;
            }
        }
    }

    /// The first intact destructible before `limit_us` of this interval, with
    /// its contact time and position.
    fn object_contact(
        &self,
        scene: &CollisionScene,
        interval_us: u64,
        result: &Result<Trace, &'static str>,
        limit_us: Option<f64>,
    ) -> Option<(f64, Vec3, usize)> {
        self.warhead?;
        let base = (self.age_us - self.segment_us) as f64;
        let limit = limit_us.unwrap_or(f64::INFINITY);
        let mut from = 0;
        while from < interval_us && from as f64 <= limit {
            let to = (from + CHORD_US).min(interval_us);
            let (start, _) = self.point(base + from as f64);
            let (end, _) = self.point(base + to as f64);
            if let Some((fraction, index)) = scene.first_object(start, end) {
                let time = from as f64 + (to - from) as f64 * fraction;
                if time <= limit {
                    return Some((time, start + (end - start) * fraction, index));
                }
            }
            from = to;
        }
        let Ok(Trace::Hit {
            hit: CollisionHit::AuthoredStatic { hit },
        }) = result
        else {
            return None;
        };
        Some((limit, hit.position, scene.object_of(hit.instance_id)?))
    }

    /// A damaging shell breaks the object it reaches. Penetrating kinds pay
    /// some armour piercing for a weak one and fly on.
    fn passes(&mut self, index: usize, time: f64, scene: &mut CollisionScene) -> bool {
        let Some(warhead) = self.warhead else {
            return false;
        };
        let (position, velocity) = self.point((self.age_us - self.segment_us) as f64 + time);
        let yaw = velocity.0[0].atan2(velocity.0[2]);
        let obstacle = scene.shoot(index, yaw, warhead.shell.is_kinetic());
        let Some(Obstacle::Passed { piercing_loss }) = obstacle else {
            return false;
        };
        self.piercing_loss += piercing_loss;
        let power = self.power(&warhead, (position - warhead.range_origin).length());
        power.base - power.loss >= MINIMUM_PIERCING
    }

    /// End on scenery, with the blast reaching every nearby vehicle.
    fn land(
        &mut self,
        time: f64,
        position: Vec3,
        hit: Option<CollisionHit>,
        vehicles: &mut [&mut Target],
        scene: &CollisionScene,
    ) -> Step {
        let mut impacts = self
            .burst(time, position, vehicles, None, scene)
            .into_iter();
        let age = self.age_us as f64 + time;
        let mut terminal = self.terminal("hit", age, position, hit, None, impacts.next());
        terminal.others = impacts.collect();
        Step::Ended(terminal)
    }

    /// The blast at one point, for everybody but the vehicle which it stopped on.
    fn burst(
        &mut self,
        time: f64,
        position: Vec3,
        vehicles: &mut [&mut Target],
        struck: Option<u32>,
        scene: &CollisionScene,
    ) -> Vec<Impact> {
        let Some(warhead) = self.warhead else {
            return Vec::new();
        };
        let (_, velocity) = self.point((self.age_us - self.segment_us) as f64 + time);
        let owner = self.owner_id;
        let reached = vehicles
            .iter_mut()
            .filter(|vehicle| vehicle.owner != owner && Some(vehicle.id) != struck);
        reached
            .filter_map(|vehicle| {
                vehicle.splash(
                    &warhead.shell,
                    position,
                    velocity * (1. / velocity.length()),
                    warhead.rolled_damage,
                    scene,
                    &mut self.random,
                )
            })
            .collect()
    }

    /// One pass over the interval, or None after flying through an object.
    fn attempt(
        &mut self,
        dt_us: u64,
        scene: &mut CollisionScene,
        vehicles: &mut [&mut Target],
    ) -> Option<Step> {
        let interval_us = dt_us.min(self.lifetime_us - self.age_us);
        let result = scene.shell_ballistic(
            self.position,
            self.velocity,
            self.acceleration,
            interval_us as f64 / 1e6,
        );
        let scenery_us = match &result {
            Ok(Trace::Hit { hit }) => Some(hit.fraction() * interval_us as f64),
            Ok(Trace::UnknownTerrain { fraction, .. }) => Some(fraction * interval_us as f64),
            Ok(Trace::Clear) => None,
            Err(_) => Some(0.),
        };
        let object = self.object_contact(scene, interval_us, &result, scenery_us);
        let scenery_us = object.map(|(time, ..)| time).or(scenery_us);
        if self.warhead.is_some() {
            let owner = self.owner_id;
            let mut contacts: Vec<_> = vehicles
                .iter()
                .enumerate()
                .filter(|(_, vehicle)| vehicle.owner != owner)
                .filter_map(|(index, vehicle)| {
                    let contact = self.vehicle_contact(vehicle, interval_us, scenery_us)?;
                    Some((index, contact))
                })
                .collect();
            contacts.sort_by(|(_, a), (_, b)| a.2.total_cmp(&b.2));
            for (index, (chord, distance, time)) in contacts {
                let struck = self.strike(vehicles, index, [distance, time], chord, dt_us, scene);
                if let Some(step) = struck {
                    return Some(step);
                }
            }
        }
        if let Some((time, position, index)) = object {
            if self.passes(index, time, scene) {
                return None;
            }
            return Some(self.land(time, position, None, vehicles, scene));
        }
        Some(match result {
            Ok(Trace::Hit { hit }) => {
                let time = hit.fraction() * interval_us as f64;
                self.land(time, hit.position(), Some(hit), vehicles, scene)
            }
            Ok(Trace::Clear) => {
                self.age_us += interval_us;
                // Re-evaluate from the frozen launch; integration error must not accumulate.
                (self.position, self.velocity) = self.point((self.age_us - self.segment_us) as f64);
                if self.age_us < self.lifetime_us {
                    return Some(Step::Flying);
                }
                self.end(
                    "expired",
                    self.age_us as f64,
                    self.position,
                    None,
                    None,
                    None,
                )
            }
            Ok(Trace::UnknownTerrain { fraction, .. }) => {
                let time = interval_us as f64 * fraction;
                let (position, _) = self.point((self.age_us - self.segment_us) as f64 + time);
                self.end(
                    "query_failed",
                    self.age_us as f64 + time,
                    position,
                    None,
                    Some("missing_terrain"),
                    None,
                )
            }
            Err(reason) => self.end(
                "query_failed",
                self.age_us as f64,
                self.position,
                None,
                Some(reason),
                None,
            ),
        })
    }

    fn power(&self, warhead: &Warhead, range: f64) -> Power {
        let multiplier = if self.ricochets == 0 {
            1.
        } else {
            warhead.shell.ricochet_multiplier().unwrap_or(1.)
        };
        Power {
            base: warhead.shell.piercing_at(range, warhead.max_distance)
                * multiplier
                * warhead.penetration_factor,
            loss: self.piercing_loss,
        }
    }

    fn strike(
        &mut self,
        vehicles: &mut [&mut Target],
        index: usize,
        [distance, time]: [f64; 2],
        chord: Chord,
        dt_us: u64,
        scene: &CollisionScene,
    ) -> Option<Step> {
        let warhead = self.warhead?;
        let entry = chord.start + chord.direction * distance;
        let range = (entry - warhead.range_origin).length();
        let power = self.power(&warhead, range);
        let strike = vehicles[index].strike(
            &warhead.shell,
            chord,
            distance,
            power,
            warhead.rolled_damage,
            scene,
            &mut self.random,
        )?;
        let position = strike.impact.position;
        // The deciding plate can lie behind the first contact.
        let (_, velocity) = self.point((self.age_us - self.segment_us) as f64 + time);
        let deeper = (position - entry).length() / velocity.length() * 1e6;
        let contact_us = time + deeper;
        let reflected = strike
            .contact
            .filter(|contact| contact.verdict == Verdict::Ricochet)
            .filter(|_| !strike.impact.wreck && self.ricochets == 0)
            .filter(|_| warhead.shell.ricochet_multiplier().is_some())
            .and_then(|contact| {
                let normal = contact.hit.normal;
                let (_, incoming) = self.point((self.age_us - self.segment_us) as f64 + contact_us);
                let velocity = incoming - normal * (2. * incoming.dot(normal));
                let position = position + velocity * (0.002 / velocity.length());
                let travelled = self.travelled
                    + path_length(
                        self.initial_velocity,
                        self.acceleration,
                        ((self.age_us - self.segment_us) as f64 + contact_us) / 1e6,
                    );
                let age_us = self.age_us + contact_us.round() as u64;
                let lifetime_us = warhead.max_lifetime_us.checked_sub(age_us)?;
                let launch = Launch {
                    position,
                    velocity,
                    acceleration: self.acceleration,
                    lifetime_us,
                }
                .limit_distance(warhead.max_distance - travelled)
                .ok()?;
                Some((launch, age_us, travelled, contact.accumulated_loss))
            });
        let Some((launch, age_us, travelled, loss)) = reflected else {
            let struck = Some(strike.impact.vehicle_id);
            let others = self.burst(contact_us, position, vehicles, struck, scene);
            let (age, impact) = (self.age_us as f64 + contact_us, Some(strike.impact));
            let mut terminal = self.terminal("vehicle", age, position, None, None, impact);
            terminal.others = others;
            return Some(Step::Ended(terminal));
        };
        let unused = (self.age_us + dt_us).saturating_sub(age_us);
        self.age_us = age_us;
        self.segment_us = age_us;
        self.lifetime_us = age_us + launch.lifetime_us;
        self.position = launch.position;
        self.origin = launch.position;
        self.velocity = launch.velocity;
        self.initial_velocity = launch.velocity;
        self.piercing_loss = self.piercing_loss.max(loss);
        self.travelled = travelled;
        self.ricochets = 1;
        Some(Step::Ricochet(
            Box::new(Ricochet {
                projectile: self.clone(),
                impact: strike.impact,
            }),
            unused,
        ))
    }
}

/// Simpson integration of the smooth ballistic speed.
fn path_length(velocity: Vec3, acceleration: Vec3, seconds: f64) -> f64 {
    const PANELS: u32 = 128;
    let step = seconds / f64::from(PANELS);
    let speed = |i: u32| (velocity + acceleration * (step * f64::from(i))).length();
    let inner: f64 = (1..PANELS)
        .map(|i| speed(i) * if i % 2 == 1 { 4. } else { 2. })
        .sum();
    step / 3. * (speed(0) + inner + speed(PANELS))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::geometry::{Triangle, World};

    fn launch() -> Launch {
        Launch {
            position: Vec3([0.0; 3]),
            velocity: Vec3([0.0, 0.0, 100.0]),
            acceleration: Vec3([0.0; 3]),
            lifetime_us: 1_000_000,
        }
    }

    #[test]
    fn late_update_cannot_tunnel_through_a_wall_and_emits_terminal_once() {
        let world = World::new(vec![Triangle {
            vertices: [
                Vec3([-5.0, -5.0, 5.0]),
                Vec3([5.0, -5.0, 5.0]),
                Vec3([0.0, 5.0, 5.0]),
            ],
            instance_id: 3,
            material_flags: 0,
        }])
        .unwrap();
        let mut scene = CollisionScene::new(world, None).unwrap();
        let mut projectiles = Projectiles::default();
        let admitted = projectiles.launch(2, 19, launch()).unwrap();
        let results = projectiles.advance(1_000_000, &mut scene);
        assert_eq!(results.len(), 1);
        assert_eq!(results[0].id, admitted.id);
        assert_eq!(results[0].request_id, 19);
        assert_eq!(results[0].outcome, "hit");
        assert!((results[0].age_us - 50_000.0).abs() < 1e-6);
        assert!(projectiles.advance(1_000_000, &mut scene).is_empty());
    }

    #[test]
    fn range_ends_at_travelled_path_length_independently_of_ticks() {
        let mut shot = launch();
        shot.lifetime_us = 20_000_000;
        let straight = shot.clone().limit_distance(50.).unwrap();
        assert_eq!(straight.lifetime_us, 500_000);
        assert_eq!(
            shot.clone().limit_distance(1e6).unwrap().lifetime_us,
            20_000_000
        );
        assert!(shot.clone().limit_distance(0.).is_err());
        shot.velocity = Vec3([0., 60., 80.]);
        shot.acceleration = Vec3([0., -9.81, 0.]);
        let curved = shot.clone().limit_distance(720.).unwrap();
        // Independent fine polyline over the frozen trajectory.
        let point = |t: f64| shot.velocity * t + shot.acceleration * (0.5 * t * t);
        let steps = 100_000;
        let end = curved.lifetime_us as f64 / 1e6;
        let path: f64 = (0..steps)
            .map(|i| {
                let at = |i: i32| point(end * f64::from(i) / f64::from(steps));
                (at(i + 1) - at(i)).length()
            })
            .sum();
        assert!((path - 720.).abs() < 1e-3, "{path}");
        let mut scene = CollisionScene::new(World::new(vec![]).unwrap(), None).unwrap();
        let mut flights = Projectiles::default();
        flights.launch(1, 1, curved.clone()).unwrap();
        let mut terminals = Vec::new();
        while terminals.is_empty() {
            terminals = flights.advance(33_333, &mut scene);
        }
        assert_eq!(terminals[0].outcome, "expired");
        assert_eq!(terminals[0].age_us, curved.lifetime_us as f64);
    }

    #[test]
    fn catchup_preserves_frozen_trajectory_and_expiration() {
        let world = World::new(vec![]).unwrap();
        let mut scene = CollisionScene::new(world, None).unwrap();
        let mut slow = Projectiles::default();
        let mut fast = Projectiles::default();
        let mut launch = launch();
        launch.acceleration = Vec3([0.0, -12.0, 0.0]);
        slow.launch(1, 1, launch.clone()).unwrap();
        fast.launch(1, 1, launch).unwrap();
        for _ in 0..9 {
            assert!(fast.advance(100_000, &mut scene).is_empty());
        }
        assert!(slow.advance(900_000, &mut scene).is_empty());
        assert_eq!(slow.snapshot()[0].position, fast.snapshot()[0].position);
        let terminal = slow.advance(2_000_000, &mut scene);
        assert_eq!(terminal[0].outcome, "expired");
        assert_eq!(terminal[0].age_us, 1_000_000.0);
        assert_eq!(terminal[0].position, Vec3([0.0, -6.0, 100.0]));
    }

    #[test]
    fn terrain_hits_and_missing_coverage_settle_locally_without_cancelling_other_flights() {
        let mut scene = crate::collision::tests::flat_scene(-1000.);
        let mut projectiles = Projectiles::default();
        let admitted = |position, velocity| Launch {
            position: Vec3(position),
            velocity: Vec3(velocity),
            acceleration: Vec3::default(),
            lifetime_us: 2_000_000,
        };
        let bad = projectiles
            .launch(1, 1, admitted([95., 20., 25.], [20., 0., 0.]))
            .unwrap();
        let ground = projectiles
            .launch(2, 2, admitted([25., 10., 25.], [0., -100., 0.]))
            .unwrap();
        let flying = projectiles
            .launch(3, 3, admitted([25., 20., 25.], [0., 1., 0.]))
            .unwrap();
        let terminals = projectiles.advance(1_000_000, &mut scene);
        assert_eq!(terminals.len(), 2);
        let failure = terminals.iter().find(|t| t.id == bad.id).unwrap();
        assert_eq!(failure.outcome, "query_failed");
        assert_eq!(failure.failure, Some("missing_terrain"));
        assert_eq!(failure.age_us, 250_000.);
        assert_eq!(failure.position, Vec3([100., 20., 25.]));
        let contact = terminals.iter().find(|t| t.id == ground.id).unwrap();
        assert_eq!(contact.outcome, "hit");
        assert_eq!(contact.failure, None);
        assert!(matches!(contact.hit, Some(CollisionHit::Terrain { .. })));
        assert!((contact.age_us - 100_000.).abs() < 1e-8);
        assert_eq!(projectiles.snapshot().len(), 1);
        assert_eq!(projectiles.snapshot()[0].id, flying.id);
        let expiry = projectiles.advance(1_000_000, &mut scene);
        assert_eq!(expiry.len(), 1);
        assert_eq!(expiry[0].id, flying.id);
        assert_eq!(expiry[0].outcome, "expired");
        assert!(projectiles.advance(1_000_000, &mut scene).is_empty());
    }

    #[test]
    fn lifetime_ends_before_a_later_terrain_contact() {
        let mut scene = crate::collision::tests::flat_scene(-1000.);
        let mut projectiles = Projectiles::default();
        projectiles
            .launch(
                1,
                1,
                Launch {
                    position: Vec3([25., 10., 25.]),
                    velocity: Vec3([0., -100., 0.]),
                    acceleration: Vec3::default(),
                    lifetime_us: 50_000,
                },
            )
            .unwrap();
        let terminal = projectiles.advance(1_000_000, &mut scene);
        assert_eq!(terminal[0].outcome, "expired");
        assert_eq!(terminal[0].position, Vec3([25., 5., 25.]));
        assert!(terminal[0].hit.is_none());
    }
}
