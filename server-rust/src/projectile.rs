//! Frozen point-projectile flights. Damage, armour and ricochet are not implemented here.
use crate::collision::{CollisionHit, CollisionScene, Trace};
use crate::geometry::Vec3;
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
        // Simpson integration of the smooth ballistic speed.
        let length = |seconds: f64| {
            const PANELS: u32 = 128;
            let step = seconds / f64::from(PANELS);
            let speed =
                |i: u32| (self.velocity + self.acceleration * (step * f64::from(i))).length();
            let inner: f64 = (1..PANELS)
                .map(|i| speed(i) * if i % 2 == 1 { 4. } else { 2. })
                .sum();
            step / 3. * (speed(0) + inner + speed(PANELS))
        };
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
    ) -> Result<Flight, &'static str> {
        if round.generation == 0 || round.shell_id == 0 {
            return Err("invalid_round_identity");
        }
        self.launch_owned(owner_id, request_id, launch, Some(round))
    }

    fn launch_owned(
        &mut self,
        owner_id: u64,
        request_id: u64,
        launch: Launch,
        round: Option<RoundIdentity>,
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
            round,
            origin: launch.position,
            initial_velocity: launch.velocity,
        };
        self.active.insert(flight.id, flight.clone());
        Ok(flight)
    }

    pub fn snapshot(&self) -> Vec<&Flight> {
        self.active.values().collect()
    }

    pub fn advance(&mut self, dt_us: u64, scene: &CollisionScene) -> Vec<Terminal> {
        if dt_us == 0 {
            return Vec::new();
        }
        let mut terminals = Vec::new();
        self.active.retain(|_, flight| {
            let interval_us = dt_us.min(flight.lifetime_us - flight.age_us);
            let interval = interval_us as f64 / 1_000_000.0;
            let result = scene.ballistic(
                flight.position,
                flight.velocity,
                flight.acceleration,
                interval,
            );
            let (outcome, age_us, position, hit, failure) = match result {
                Ok(Trace::Hit { hit }) => (
                    "hit",
                    flight.age_us as f64 + hit.fraction() * interval_us as f64,
                    hit.position(),
                    Some(hit),
                    None,
                ),
                Ok(Trace::Clear) => {
                    flight.age_us += interval_us;
                    let seconds = flight.age_us as f64 / 1_000_000.0;
                    // Re-evaluate from the frozen launch; integration error must not accumulate.
                    flight.position = flight.origin
                        + flight.initial_velocity * seconds
                        + flight.acceleration * (0.5 * seconds * seconds);
                    flight.velocity = flight.initial_velocity + flight.acceleration * seconds;
                    if flight.age_us < flight.lifetime_us {
                        return true;
                    }
                    ("expired", flight.age_us as f64, flight.position, None, None)
                }
                Ok(Trace::UnknownTerrain { fraction, .. }) => {
                    let seconds = interval * fraction;
                    (
                        "query_failed",
                        flight.age_us as f64 + interval_us as f64 * fraction,
                        flight.position
                            + flight.velocity * seconds
                            + flight.acceleration * (0.5 * seconds * seconds),
                        None,
                        Some("missing_terrain"),
                    )
                }
                Err(reason) => (
                    "query_failed",
                    flight.age_us as f64,
                    flight.position,
                    None,
                    Some(reason),
                ),
            };
            terminals.push(Terminal {
                id: flight.id,
                owner_id: flight.owner_id,
                request_id: flight.request_id,
                outcome,
                age_us,
                position,
                hit,
                failure,
                round: flight.round,
            });
            false
        });
        terminals
    }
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
            material_index: 0,
        }])
        .unwrap();
        let scene = CollisionScene::new(world, None).unwrap();
        let mut projectiles = Projectiles::default();
        let admitted = projectiles.launch(2, 19, launch()).unwrap();
        let results = projectiles.advance(1_000_000, &scene);
        assert_eq!(results.len(), 1);
        assert_eq!(results[0].id, admitted.id);
        assert_eq!(results[0].request_id, 19);
        assert_eq!(results[0].outcome, "hit");
        assert!((results[0].age_us - 50_000.0).abs() < 1e-6);
        assert!(projectiles.advance(1_000_000, &scene).is_empty());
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
        let scene = CollisionScene::new(World::new(vec![]).unwrap(), None).unwrap();
        let mut flights = Projectiles::default();
        flights.launch(1, 1, curved.clone()).unwrap();
        let mut terminals = Vec::new();
        while terminals.is_empty() {
            terminals = flights.advance(33_333, &scene);
        }
        assert_eq!(terminals[0].outcome, "expired");
        assert_eq!(terminals[0].age_us, curved.lifetime_us as f64);
    }

    #[test]
    fn catchup_preserves_frozen_trajectory_and_expiration() {
        let world = World::new(vec![]).unwrap();
        let scene = CollisionScene::new(world, None).unwrap();
        let mut slow = Projectiles::default();
        let mut fast = Projectiles::default();
        let mut launch = launch();
        launch.acceleration = Vec3([0.0, -12.0, 0.0]);
        slow.launch(1, 1, launch.clone()).unwrap();
        fast.launch(1, 1, launch).unwrap();
        for _ in 0..9 {
            assert!(fast.advance(100_000, &scene).is_empty());
        }
        assert!(slow.advance(900_000, &scene).is_empty());
        assert_eq!(slow.snapshot()[0].position, fast.snapshot()[0].position);
        let terminal = slow.advance(2_000_000, &scene);
        assert_eq!(terminal[0].outcome, "expired");
        assert_eq!(terminal[0].age_us, 1_000_000.0);
        assert_eq!(terminal[0].position, Vec3([0.0, -6.0, 100.0]));
    }

    #[test]
    fn terrain_hits_and_missing_coverage_settle_locally_without_cancelling_other_flights() {
        let scene = crate::collision::tests::flat_scene(-1000.);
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
        let terminals = projectiles.advance(1_000_000, &scene);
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
        let expiry = projectiles.advance(1_000_000, &scene);
        assert_eq!(expiry.len(), 1);
        assert_eq!(expiry[0].id, flying.id);
        assert_eq!(expiry[0].outcome, "expired");
        assert!(projectiles.advance(1_000_000, &scene).is_empty());
    }

    #[test]
    fn lifetime_ends_before_a_later_terrain_contact() {
        let scene = crate::collision::tests::flat_scene(-1000.);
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
        let terminal = projectiles.advance(1_000_000, &scene);
        assert_eq!(terminal[0].outcome, "expired");
        assert_eq!(terminal[0].position, Vec3([25., 5., 25.]));
        assert!(terminal[0].hit.is_none());
    }
}
