//! Stun of a vehicle's crew by a high-explosive artillery shell.
//!
//! Ports the working adapter's later `stun_mechanics.py`. The shell's stun
//! component and the full-strength effects are the exact client's descriptor and
//! its `items/stun` configuration; nothing here has a default.
use crate::critical::Factors;
use serde::{Deserialize, Serialize};

/// What a stun of full strength multiplies.
#[derive(Clone, Copy, Debug, Deserialize, Serialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Effects {
    pub mobility: f64,
    pub speed: f64,
    pub traverse: f64,
    pub turret_speed: f64,
    pub vision: f64,
    pub reload: f64,
    pub aiming_time: f64,
    pub dispersion: f64,
    pub bloom_movement: f64,
    pub bloom_rotation: f64,
    pub bloom_turret: f64,
}

impl Effects {
    fn map(&self, change: impl Fn(f64) -> f64) -> Self {
        Self {
            mobility: change(self.mobility),
            speed: change(self.speed),
            traverse: change(self.traverse),
            turret_speed: change(self.turret_speed),
            vision: change(self.vision),
            reload: change(self.reload),
            aiming_time: change(self.aiming_time),
            dispersion: change(self.dispersion),
            bloom_movement: change(self.bloom_movement),
            bloom_rotation: change(self.bloom_rotation),
            bloom_turret: change(self.bloom_turret),
        }
    }

    fn valid(&self) -> bool {
        let slower = [
            self.mobility,
            self.speed,
            self.traverse,
            self.turret_speed,
            self.vision,
        ];
        let longer = [
            self.reload,
            self.aiming_time,
            self.dispersion,
            self.bloom_movement,
            self.bloom_rotation,
            self.bloom_turret,
        ];
        slower.iter().all(|v| (0. ..=1.).contains(v))
            && longer.iter().all(|v| (1. ..=100.).contains(v))
    }

    /// Losses of a stunned vehicle on top of its module and crew losses.
    pub fn worsen(&self, factors: Factors) -> Factors {
        Factors {
            reload: factors.reload * self.reload,
            dispersion: factors.dispersion * self.dispersion,
            aiming_time: factors.aiming_time * self.aiming_time,
            turret_speed: factors.turret_speed * self.turret_speed,
            // The stock gunner factor slows the turret and the gun alike.
            gun_speed: factors.gun_speed * self.turret_speed,
            mobility: factors.mobility * self.mobility,
            speed: factors.speed * self.speed,
            traverse: factors.traverse * self.traverse,
            vision: (factors.vision * self.vision).max(crate::critical::MINIMUM_VISION),
            bloom_movement: factors.bloom_movement * self.bloom_movement,
            bloom_rotation: factors.bloom_rotation * self.bloom_rotation,
            bloom_turret: factors.bloom_turret * self.bloom_turret,
        }
    }
}

/// Stun component of one mounted shell with the client's stun configuration.
#[derive(Clone, Copy, Debug, Deserialize, Serialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Shell {
    pub radius: f64,
    /// Seconds at full damage.
    pub duration: f64,
    pub strength: f64,
    /// Share of the duration which any hit gives, and what full damage adds.
    pub guaranteed_duration: f64,
    pub damage_duration: f64,
    pub guaranteed_effect: f64,
    pub damage_effect: f64,
    /// A shorter stun does not happen.
    pub minimum: f64,
    pub effects: Effects,
}

impl Shell {
    pub fn valid(&self) -> bool {
        let share = |value: f64| (0. ..=1.).contains(&value);
        self.radius > 0.
            && self.radius <= 100.
            && (0. ..=900.).contains(&self.duration)
            && (0. ..=900.).contains(&self.minimum)
            && share(self.strength)
            && share(self.guaranteed_duration)
            && share(self.damage_duration)
            && share(self.guaranteed_effect)
            && share(self.damage_effect)
            && self.effects.valid()
    }

    /// The stun of a hit which took `damage` of the nominal health, `distance`
    /// metres from the burst. `resistance` shortens and weakens it.
    pub fn hit(
        &self,
        damage: f64,
        nominal: f64,
        distance: f64,
        resistance: [f64; 2],
    ) -> Option<Stun> {
        if distance > self.radius {
            return None;
        }
        let fraction = (damage / nominal).clamp(0., 1.);
        let [shorter, weaker] = resistance.map(|value| 1. - value.clamp(0., 1.));
        let seconds =
            self.duration * (self.guaranteed_duration + self.damage_duration * fraction) * shorter;
        if seconds <= 0. || seconds < self.minimum {
            return None;
        }
        let strength =
            self.strength * (self.guaranteed_effect + self.damage_effect * fraction) * weaker;
        let strength = strength.clamp(0., 1.);
        Some(Stun {
            remaining_us: (seconds * 1e6).round() as u64,
            effects: self.effects.map(|full| 1. + (full - 1.) * strength),
        })
    }
}

/// A present or a new stun.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Stun {
    pub remaining_us: u64,
    pub effects: Effects,
}

/// Client view of a present stun. Every new one has another number.
#[derive(Clone, Copy, Debug, Serialize, PartialEq)]
pub struct Status {
    id: u32,
    remaining_us: u64,
}

/// Stun of one vehicle.
#[derive(Clone, Debug, Default)]
pub struct State {
    count: u32,
    present: Option<Stun>,
}

impl State {
    pub fn present(&self) -> Option<&Stun> {
        self.present.as_ref()
    }

    /// A hit which would end no later neither shortens nor weakens a stun.
    pub fn add(&mut self, stun: Stun) {
        if self
            .present
            .is_none_or(|present| stun.remaining_us > present.remaining_us)
        {
            self.count += 1;
            self.present = Some(stun);
        }
    }

    pub fn clear(&mut self) {
        self.present = None;
    }

    pub fn advance(&mut self, elapsed_us: u64) {
        if let Some(stun) = &mut self.present {
            stun.remaining_us = stun.remaining_us.saturating_sub(elapsed_us);
            if stun.remaining_us == 0 {
                self.present = None;
            }
        }
    }

    pub fn status(&self) -> Option<Status> {
        self.present.map(|stun| Status {
            id: self.count,
            remaining_us: stun.remaining_us,
        })
    }
}
