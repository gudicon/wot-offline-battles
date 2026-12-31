//! Development crew for the physical target: it follows an explicit route with
//! the same movement signals as a player and fires the same gun owner. This is
//! a controlled scenario, not the tactical Bot director or navigation.
use crate::collision::{CollisionScene, Trace};
use crate::dispersion::Random;
use crate::geometry::Vec3;
use crate::gun::Trigger;
use crate::gunnery::{self, AimError, Bloom, Gunnery, LEAD_ERROR, wrap};
use crate::projectile::{Flight, Projectiles};
use crate::shot_geometry::Pose;
use crate::tank::Session;
use crate::target::Target;
use serde::{Deserialize, Serialize};

/// Trusted player ids start at one, so this never names a connected player.
pub const OWNER: u64 = 0;
const FORWARD: u32 = 1;
const LEFT: u32 = 4;
const RIGHT: u32 = 8;
/// driver.WAYPOINT_ARRIVAL_RADIUS.
const ARRIVAL_RADIUS: f64 = 1.5;
/// Scenario driver limits: pivot first, then steer; give up a blocked leg.
const PIVOT_ERROR: f64 = 0.5;
const STEER_ERROR: f64 = 0.05;
const BLOCKED_SECONDS: f64 = 4.;
/// bot_runtime's gun_aligned tolerances.
const ALIGNED: [f64; 2] = [0.06, 0.04];

/// Scenario orders: X/Z waypoints driven in a loop with a halt at each one.
#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Orders {
    pub route: Vec<[f64; 2]>,
    pub halt_seconds: f64,
}

impl Orders {
    pub fn validate(&self) -> Result<(), &'static str> {
        if self.route.is_empty()
            || !self.route.iter().flatten().all(|value| value.is_finite())
            || !self.halt_seconds.is_finite()
            || self.halt_seconds < 0.
        {
            return Err("invalid target orders");
        }
        Ok(())
    }
}

/// The controlled vehicle as the opponent's gunner sees it.
pub struct Enemy<'a> {
    pub vehicle: &'a Target,
    pub velocity: Vec3,
    /// Known to this crew: detected now or within the spotting memory.
    pub spotted: bool,
}

pub struct Opponent {
    orders: Orders,
    gunnery: Gunnery,
    bloom: Bloom,
    waypoint: usize,
    halt: f64,
    closest: f64,
    blocked: f64,
    signals: Option<u32>,
    sequence: u64,
    held: f64,
    laying: f64,
    opening: bool,
    error: Option<(u64, AimError)>,
    shots: u64,
}

impl Opponent {
    pub fn new(orders: Orders, gunnery: Gunnery) -> Result<Self, &'static str> {
        orders.validate()?;
        gunnery.validate()?;
        Ok(Self {
            orders,
            gunnery,
            bloom: Bloom::default(),
            waypoint: 0,
            halt: 0.,
            closest: f64::INFINITY,
            blocked: 0.,
            signals: None,
            sequence: 0,
            held: 0.,
            laying: 0.,
            opening: true,
            error: None,
            shots: 0,
        })
    }

    fn next_leg(&mut self, halt: f64) {
        self.waypoint = (self.waypoint + 1) % self.orders.route.len();
        self.halt = halt;
        self.closest = f64::INFINITY;
        self.blocked = 0.;
    }

    fn drive(&mut self, pose: Pose, seconds: f64) -> u32 {
        if self.halt > 0. {
            self.halt -= seconds;
            return 0;
        }
        let [x, z] = self.orders.route[self.waypoint];
        let (dx, dz) = (x - pose.position.0[0], z - pose.position.0[2]);
        let distance = dx.hypot(dz);
        if distance <= ARRIVAL_RADIUS {
            self.next_leg(self.orders.halt_seconds);
            return 0;
        }
        let error = wrap(dx.atan2(dz) - pose.yaw);
        let turn = if error.abs() <= STEER_ERROR {
            0
        } else if error > 0. {
            RIGHT
        } else {
            LEFT
        };
        if error.abs() > PIVOT_ERROR {
            return turn;
        }
        if distance < self.closest - 0.25 {
            self.closest = distance;
            self.blocked = 0.;
        } else {
            self.blocked += seconds;
            if self.blocked > BLOCKED_SECONDS {
                self.next_leg(0.);
                return 0;
            }
        }
        FORWARD | turn
    }

    /// Raw local gun angles for a lead shot at a visible enemy.
    fn solve(
        &mut self,
        own: &Target,
        body: &Session,
        enemy: &Enemy,
        random: &mut Random,
    ) -> Option<[f64; 2]> {
        let (origin, _) = own.muzzle_ray().ok()?;
        let shell = body.gun_state()?.shell();
        let point = enemy.vehicle.center();
        let delta = point - origin;
        let flat = delta.0[0].hypot(delta.0[2]);
        if flat <= 1. {
            return None;
        }
        let epoch = gunnery::bias_epoch(self.held);
        let error = match self.error {
            Some((current, error)) if current == epoch => error,
            _ => random.aim_error(LEAD_ERROR),
        };
        self.error = Some((epoch, error));
        let [lateral, vertical] = error.offset(self.gunnery.dispersion_angle, delta.length());
        let aim = point
            + Vec3([
                delta.0[2] / flat * lateral,
                vertical,
                -delta.0[0] / flat * lateral,
            ]);
        let (aim, pitch, flight) = gunnery::intercept(
            origin,
            aim,
            enemy.velocity * error.lead_scale,
            shell.speed,
            shell.gravity,
        )?;
        if shell.speed * flight > shell.max_distance {
            return None;
        }
        let yaw = (aim.0[0] - origin.0[0]).atan2(aim.0[2] - origin.0[2]);
        let direction = Vec3([
            yaw.sin() * pitch.cos(),
            -pitch.sin(),
            yaw.cos() * pitch.cos(),
        ]);
        own.pose().local_angles(direction).ok()
    }

    /// One room tick after physics: steer, lay the gun and perhaps fire once.
    /// A refused round stays a local hold; the next tick decides again.
    #[allow(clippy::too_many_arguments)]
    pub fn advance(
        &mut self,
        seconds: f64,
        body: &mut Session,
        own: &mut Target,
        enemy: Enemy,
        scene: &CollisionScene,
        random: &mut Random,
        projectiles: &mut Projectiles,
    ) -> Option<(Flight, u32)> {
        if !own.alive() {
            return None;
        }
        let factors = own.factors();
        let gunnery = self.gunnery.impaired(&factors);
        let pose = own.pose();
        let engaged = enemy.vehicle.alive();
        let signals = if engaged {
            self.drive(pose, seconds)
        } else {
            0
        };
        if self.signals != Some(signals) {
            self.sequence += 1;
            if body
                .input(OWNER, body.generation, self.sequence, signals, true)
                .is_ok()
            {
                self.signals = Some(signals);
            }
        }
        let visible = engaged
            && enemy.spotted
            && own.muzzle_ray().is_ok_and(|(origin, _)| {
                matches!(
                    scene.shell_raycast(origin, enemy.vehicle.center()),
                    Ok(Trace::Clear)
                )
            });
        let wanted = if visible {
            self.held += seconds;
            self.laying += seconds;
            self.solve(own, body, &enemy, random)
        } else {
            None
        };
        let current = [pose.turret_yaw, pose.gun_pitch];
        let angles = wanted.map_or(current, |wanted| gunnery.slew(current, wanted, seconds));
        own.lay(angles);
        let [speed, rotation] = body.motion_rates();
        self.bloom.advance(
            &gunnery,
            factors.dispersion,
            seconds,
            [
                speed,
                rotation,
                wrap(angles[0] - current[0]).abs() / seconds,
            ],
        );
        let wanted = wanted?;
        if wrap(wanted[0] - angles[0]).abs() > ALIGNED[0]
            || (wanted[1] - angles[1]).abs() > ALIGNED[1]
            || !gunnery::may_fire(self.held, self.laying, self.bloom.factor, self.opening)
            || !body.gun_state().is_some_and(|gun| gun.ready())
        {
            return None;
        }
        let (origin, direction) = own.muzzle_ray().ok()?;
        self.shots += 1;
        let selected = body.gun_state()?.selected();
        let shot = body
            .fire(
                OWNER,
                body.generation,
                self.shots,
                selected,
                Trigger {
                    origin,
                    direction,
                    dispersion_angle: self.gunnery.dispersion_angle * self.bloom.factor,
                },
                random.sample(),
                projectiles,
            )
            .ok()?;
        self.bloom.shot(&gunnery, factors.dispersion);
        self.opening = false;
        self.laying = 0.;
        Some(shot)
    }
}
