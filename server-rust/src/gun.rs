//! Physical-round admission ported from the working adapter's GunState.
//! The client supplies its explicit descriptor data once and a trigger ray per
//! trigger; dispersion, range and ammunition are owned here. One trigger of a
//! burst gun launches several rounds on burst_mechanics.BurstClock's cadence.
//! The reload durations already contain the mounted devices and crew; loader
//! perks which act during the battle belong to `loader`.
use crate::armor::Kind;
use crate::dispersion::{Sample, scatter};
use crate::geometry::Vec3;
use crate::projectile::{Flight, Launch, Projectiles, RoundIdentity, Warhead};
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;

/// The working adapter's PROJECTILE_MAX_TIME_MS.
const MAX_FLIGHT_US: u64 = 20_000_000;
/// The working adapter's bounds for `gun.burst`.
const MAX_BURST_COUNT: u32 = 64;
const MAX_BURST_INTERVAL_US: u64 = 10_000_000;

#[derive(Clone, Copy, Debug, Deserialize, Serialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Shell {
    pub id: u32,
    pub ammunition: u32,
    pub speed: f64,
    pub gravity: f64,
    pub max_distance: f64,
    /// Armour and damage data of this mounted shot.
    pub impact: crate::armor::Shell,
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Definition {
    pub shells: Vec<Shell>,
    pub selected: usize,
    pub clip_size: u32,
    pub reload_us: u64,
    pub clip_reload_us: u64,
    pub burst: Burst,
}

/// The descriptor's `gun.burst`: rounds of one trigger and their interval.
#[derive(Clone, Copy, Debug, Deserialize, Serialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Burst {
    pub count: u32,
    pub interval_us: u64,
}

/// The exact client's gun ray and displayed dispersion at the trigger edge.
#[derive(Clone, Copy, Debug, Deserialize, Serialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Trigger {
    pub origin: Vec3,
    pub direction: Vec3,
    pub dispersion_angle: f64,
}

/// The #1513 VEHICLE_SETTING shell operations, in reliable command order.
#[derive(Clone, Copy, Debug, Deserialize, Serialize, PartialEq)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum Setting {
    NextShell { selected: usize },
    CurrentShell { selected: usize },
    ReloadClip,
}

/// One admitted round and its place in the group of its trigger.
#[derive(Clone, Debug)]
pub struct Shot {
    pub flight: Flight,
    pub shell_id: u32,
    pub burst_index: u32,
    pub burst_count: u32,
}

impl Shot {
    pub fn last(&self) -> bool {
        self.burst_index + 1 == self.burst_count
    }
}

/// Rounds of one admitted trigger which have not left the barrel yet.
#[derive(Clone, Debug, Serialize)]
struct Tail {
    next: u32,
    count: u32,
    /// Time to the next round; negative when a late tick already passed it.
    #[serde(skip)]
    wait_us: i64,
    /// The gun ray and circle which the next round takes.
    #[serde(skip)]
    trigger: Trigger,
    #[serde(skip)]
    issuer: Issuer,
}

/// Who fired, repeated on every round of the group.
#[derive(Clone, Copy, Debug)]
pub struct Issuer {
    pub owner: u64,
    pub generation: u64,
    pub request_id: u64,
}

#[derive(Clone, Debug, Serialize)]
pub struct State {
    #[serde(skip)]
    definition: Definition,
    /// Full-reload multiplier of the present module and crew state.
    #[serde(skip)]
    reload_factor: f64,
    device_chance: f64,
    /// The gun itself is out of action.
    #[serde(skip)]
    broken: bool,
    ammunition: Vec<u32>,
    selected: usize,
    pending: Option<usize>,
    clip: u32,
    /// Reload starts only after the last round of a burst.
    burst: Option<Tail>,
    remaining_us: u64,
    /// Full duration of the current or last completed reload.
    reload_us: u64,
    /// Changes at each discrete transition; a coalesced snapshot can arrive
    /// after a newer reliable reply and must not rewind its presentation.
    revision: u64,
    /// Changes only when a reload starts, so one is never merged with the next.
    reload_cycle: u64,
}

impl Definition {
    pub fn build(&self) -> Result<State, &'static str> {
        let ids: BTreeSet<_> = self.shells.iter().map(|shell| shell.id).collect();
        if self.shells.is_empty()
            || self.shells.len() > 64
            || self.selected >= self.shells.len()
            || ids.contains(&0)
            || ids.len() != self.shells.len()
            || self.clip_size == 0
            || self.reload_us == 0
            || !(1..=MAX_BURST_COUNT).contains(&self.burst.count)
            || self.burst.interval_us > MAX_BURST_INTERVAL_US
            || (self.burst.count > 1 && self.burst.interval_us == 0)
            || self.shells.iter().any(|shell| {
                !shell.speed.is_finite()
                    || shell.speed <= 0.
                    || !shell.gravity.is_finite()
                    || shell.gravity < 0.
                    || !shell.max_distance.is_finite()
                    || shell.max_distance <= 0.
                    || !shell.impact.valid()
            })
        {
            return Err("invalid_gun_definition");
        }
        // GunState starts empty with a full reload, even with carried ammo.
        Ok(State {
            ammunition: self.shells.iter().map(|shell| shell.ammunition).collect(),
            selected: self.selected,
            pending: None,
            clip: 0,
            burst: None,
            remaining_us: self.reload_us,
            reload_us: self.reload_us,
            revision: 1,
            reload_cycle: 1,
            reload_factor: 1.,
            device_chance: 0.,
            broken: false,
            definition: self.clone(),
        })
    }
}

impl State {
    pub fn selected(&self) -> usize {
        self.selected
    }

    pub fn definition(&self) -> &Definition {
        &self.definition
    }

    pub fn shell(&self) -> &Shell {
        &self.definition.shells[self.selected]
    }

    pub fn ready(&self) -> bool {
        !self.broken
            && self.burst.is_none()
            && self.remaining_us == 0
            && self.clip > 0
            && self.ammunition[self.selected] > 0
    }

    /// The magazine or a running burst still owes a round after the last one.
    pub fn follows(&self) -> bool {
        self.burst.is_some() || self.definition.clip_size > 1 && self.clip > 0 && self.armed()
    }

    /// Seconds until the next round.
    pub fn reload_seconds(&self) -> f64 {
        self.remaining_us as f64 / 1e6
    }

    /// A running burst still owns its remaining rounds.
    pub fn fires(&self) -> bool {
        self.ready() || self.burst.is_some()
    }

    /// This gun can fire again sooner or later.
    pub fn armed(&self) -> bool {
        self.ammunition.iter().any(|&rounds| rounds > 0)
    }

    pub fn advance(&mut self, elapsed_us: u64) {
        if let Some(tail) = &mut self.burst {
            tail.wait_us = tail.wait_us.saturating_sub_unsigned(elapsed_us);
        }
        if self.remaining_us == 0 {
            return;
        }
        self.remaining_us = self.remaining_us.saturating_sub(elapsed_us);
        if self.remaining_us == 0 {
            self.revision += 1;
            if self.clip == 0 {
                self.clip = self
                    .definition
                    .clip_size
                    .min(self.ammunition[self.selected]);
            }
        }
    }

    fn full_reload(&self) -> u64 {
        (self.definition.reload_us as f64 * self.reload_factor).round() as u64
    }

    /// Whether a trigger still owes rounds.
    pub fn bursting(&self) -> bool {
        self.burst.is_some()
    }

    /// Follow module and crew state. A changed factor keeps the completed part
    /// of a full reload; the interval inside a clip has none.
    /// What the gunner adds to the chance of the next rounds to hit modules.
    pub fn sharpen(&mut self, device_chance: f64) {
        self.device_chance = device_chance;
    }

    pub fn impair(&mut self, reload_factor: f64, broken: bool) {
        self.broken = broken;
        if reload_factor == self.reload_factor {
            return;
        }
        self.reload_factor = reload_factor;
        let duration = self.full_reload();
        if self.remaining_us > 0 && self.clip == 0 && self.reload_us > 0 {
            let left = self.remaining_us as f64 / self.reload_us as f64;
            // At least one microsecond: only `advance` completes a reload.
            self.start_reload(((duration as f64 * left).round() as u64).max(1));
            self.reload_us = duration;
            self.revision += 1;
        }
    }

    fn start_reload(&mut self, duration_us: u64) {
        self.remaining_us = duration_us;
        self.reload_us = duration_us;
        self.reload_cycle += 1;
    }

    /// Load another shell; report whether loader intuition had it ready.
    fn select(&mut self, selected: usize, instant: bool) -> bool {
        self.pending = None;
        if selected == self.selected {
            return false;
        }
        self.selected = selected;
        self.unload();
        // Intuition never worked with clips or bursts.
        let instant = instant
            && self.definition.clip_size == 1
            && self.definition.burst.count == 1
            && self.ammunition[selected] > 0;
        if instant {
            self.clip = 1;
            self.remaining_us = 0;
        }
        instant
    }

    /// Empty the clip, drop the rest of a burst and start a full reload.
    fn unload(&mut self) {
        self.burst = None;
        self.clip = 0;
        self.start_reload(self.full_reload());
    }

    /// Apply one ordered shell key. A next shell waits for the loaded clip;
    /// a current shell or partial-clip reload restarts a full reload now.
    /// `intuition` is the loaders' roll for a current shell; the result says
    /// whether it saved the reload.
    pub fn apply(&mut self, setting: Setting, intuition: bool) -> Result<bool, &'static str> {
        let mut instant = false;
        match setting {
            Setting::NextShell { selected } | Setting::CurrentShell { selected } => {
                match self.ammunition.get(selected) {
                    None => return Err("gun_shell_unknown"),
                    Some(0) => return Err("gun_shell_empty"),
                    Some(_) => {}
                }
                if matches!(setting, Setting::CurrentShell { .. }) {
                    instant = self.select(selected, intuition);
                } else if self.ammunition[self.selected] == 0 {
                    // Nothing would ever promote a round queued behind an
                    // exhausted shell type.
                    self.select(selected, false);
                } else {
                    self.pending = (selected != self.selected).then_some(selected);
                }
            }
            Setting::ReloadClip => {
                let size = self.definition.clip_size;
                if size <= 1 || self.ammunition[self.selected] == 0 {
                    return Err("gun_clip_not_reloadable");
                }
                let pending = self.pending.take().filter(|&i| self.ammunition[i] > 0);
                if pending.is_none()
                    && (self.clip >= size || (self.clip == 0 && self.remaining_us > 0))
                {
                    return Err("gun_clip_not_reloadable");
                }
                self.selected = pending.unwrap_or(self.selected);
                self.unload();
            }
        }
        self.revision += 1;
        Ok(instant)
    }

    /// Freeze the selected shell, admit the projectile, then debit ammunition.
    /// A rejected trigger leaves all gun state unchanged. Terminal flight faults
    /// retain the debit/reload: admission already created a real projectile.
    /// Later rounds of a burst leave through `fire_due`.
    pub fn fire(
        &mut self,
        projectiles: &mut Projectiles,
        issuer: Issuer,
        selected: usize,
        trigger: Trigger,
        sample: Sample,
        range_origin: Vec3,
    ) -> Result<Shot, &'static str> {
        if selected != self.selected {
            return Err("gun_shell_changed");
        }
        if self.broken {
            return Err("gun_destroyed");
        }
        if self.burst.is_some() {
            return Err("gun_burst_active");
        }
        if self.remaining_us > 0 {
            return Err("gun_reloading");
        }
        if self.clip == 0 || self.ammunition[selected] == 0 {
            return Err("gun_empty");
        }
        let tail = Tail {
            next: 0,
            count: self
                .definition
                .burst
                .count
                .min(self.clip)
                .min(self.ammunition[selected]),
            wait_us: 0,
            trigger,
            issuer,
        };
        self.launch(projectiles, tail, sample, range_origin)
    }

    /// Whether another round of the running burst has to leave now.
    pub fn burst_due(&self) -> bool {
        self.burst.as_ref().is_some_and(|tail| tail.wait_us <= 0)
    }

    /// Lay the remaining rounds of a running burst along the present gun ray.
    pub fn follow(&mut self, trigger: Trigger) {
        if let Some(tail) = &mut self.burst {
            tail.trigger = trigger;
        }
    }

    /// Launch one due round. A late tick owes several, so call it until None.
    /// A broken gun or a refused launch ends the burst with ordinary recovery.
    pub fn fire_due(
        &mut self,
        projectiles: &mut Projectiles,
        sample: Sample,
        range_origin: Vec3,
    ) -> Option<Shot> {
        let tail = self.burst.take_if(|tail| tail.wait_us <= 0)?;
        let shot = if self.broken {
            Err("gun_destroyed")
        } else {
            self.launch(projectiles, tail.clone(), sample, range_origin)
        };
        if shot.is_err() {
            self.burst = Some(tail);
            self.cancel_burst();
        }
        shot.ok()
    }

    /// Drop the rounds which have not left yet and start the usual reload.
    pub fn cancel_burst(&mut self) {
        if self.burst.take().is_some() {
            self.start_reload(if self.clip > 0 {
                self.definition.clip_reload_us
            } else {
                self.full_reload()
            });
            self.revision += 1;
        }
    }

    fn launch(
        &mut self,
        projectiles: &mut Projectiles,
        mut tail: Tail,
        sample: Sample,
        range_origin: Vec3,
    ) -> Result<Shot, &'static str> {
        let (selected, trigger, issuer) = (self.selected, tail.trigger, tail.issuer);
        let shell = self.definition.shells[selected];
        let direction = scatter(trigger.direction, trigger.dispersion_angle, sample)?;
        let mut impact = shell.impact;
        // Only these three kinds, as in the working adapter.
        if matches!(
            impact.kind,
            Kind::ArmorPiercing | Kind::ArmorPiercingCr | Kind::HollowCharge
        ) {
            impact.device_chance = self.device_chance;
        }
        let launch = Launch {
            position: trigger.origin,
            velocity: direction * shell.speed,
            acceleration: Vec3([0., -shell.gravity, 0.]),
            lifetime_us: MAX_FLIGHT_US,
        }
        .limit_distance(shell.max_distance)?;
        let flight = projectiles.launch_round(
            issuer.owner,
            issuer.request_id,
            launch,
            RoundIdentity {
                generation: issuer.generation,
                shell_id: shell.id,
            },
            Warhead {
                shell: impact,
                max_distance: shell.max_distance,
                max_lifetime_us: MAX_FLIGHT_US,
                range_origin,
                penetration_factor: sample.penetration,
                rolled_damage: shell.impact.damage * sample.damage,
                critical_seed: sample.critical,
            },
        )?;
        self.revision += 1;
        self.ammunition[selected] -= 1;
        self.clip -= 1;
        let shot = Shot {
            flight,
            shell_id: shell.id,
            burst_index: tail.next,
            burst_count: tail.count,
        };
        if !shot.last() {
            tail.next += 1;
            tail.wait_us = tail
                .wait_us
                .saturating_add_unsigned(self.definition.burst.interval_us);
            self.burst = Some(tail);
            return Ok(shot);
        }
        if self.clip > 0 && self.ammunition[selected] > 0 {
            self.start_reload(self.definition.clip_reload_us);
        } else {
            // Same order as GunState.commit_burst_round's final physical round:
            // a queued shell waits for the whole clip, then exhaustion advances.
            if let Some(next) = self.pending.take().filter(|&i| self.ammunition[i] > 0) {
                self.selected = next;
            } else if self.ammunition[selected] == 0 {
                for offset in 1..=self.ammunition.len() {
                    let next = (selected + offset) % self.ammunition.len();
                    if self.ammunition[next] > 0 {
                        self.selected = next;
                        break;
                    }
                }
            }
            self.unload();
        }
        // The reload began when a late round was due, not when a tick saw it.
        // At least one microsecond: only `advance` completes a reload.
        if self.remaining_us > 0 {
            let late = tail.wait_us.min(0).unsigned_abs();
            self.remaining_us = self.remaining_us.saturating_sub(late).max(1);
        }
        Ok(shot)
    }
}
