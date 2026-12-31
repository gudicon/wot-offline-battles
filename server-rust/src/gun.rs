//! Physical-round admission ported from the working adapter's GunState.
//! The client supplies its explicit descriptor data once and a trigger ray per
//! round; dispersion, range and ammunition are owned here. Multi-round burst
//! triggers and crew skills such as loader intuition are not implemented.
use crate::dispersion::{Sample, scatter};
use crate::geometry::Vec3;
use crate::projectile::{Flight, Launch, Projectiles, RoundIdentity, Warhead};
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;

/// The working adapter's PROJECTILE_MAX_TIME_MS.
const MAX_FLIGHT_US: u64 = 20_000_000;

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

#[derive(Clone, Debug, Serialize)]
pub struct State {
    #[serde(skip)]
    definition: Definition,
    /// Full-reload multiplier of the present module and crew state.
    #[serde(skip)]
    reload_factor: f64,
    /// The gun itself is out of action.
    #[serde(skip)]
    broken: bool,
    ammunition: Vec<u32>,
    selected: usize,
    pending: Option<usize>,
    clip: u32,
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
            remaining_us: self.reload_us,
            reload_us: self.reload_us,
            revision: 1,
            reload_cycle: 1,
            reload_factor: 1.,
            broken: false,
            definition: self.clone(),
        })
    }
}

impl State {
    pub fn selected(&self) -> usize {
        self.selected
    }

    pub fn shell(&self) -> &Shell {
        &self.definition.shells[self.selected]
    }

    pub fn ready(&self) -> bool {
        !self.broken
            && self.remaining_us == 0
            && self.clip > 0
            && self.ammunition[self.selected] > 0
    }

    pub fn advance(&mut self, elapsed_us: u64) {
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

    /// Follow module and crew state. A changed factor keeps the completed part
    /// of a full reload; the interval inside a clip has none.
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

    fn select(&mut self, selected: usize) {
        self.pending = None;
        if selected != self.selected {
            self.selected = selected;
            self.clip = 0;
            self.start_reload(self.full_reload());
        }
    }

    /// Apply one ordered shell key. A next shell waits for the loaded clip;
    /// a current shell or partial-clip reload restarts a full reload now.
    pub fn apply(&mut self, setting: Setting) -> Result<(), &'static str> {
        match setting {
            Setting::NextShell { selected } | Setting::CurrentShell { selected } => {
                match self.ammunition.get(selected) {
                    None => return Err("gun_shell_unknown"),
                    Some(0) => return Err("gun_shell_empty"),
                    Some(_) => {}
                }
                if matches!(setting, Setting::CurrentShell { .. })
                    // Nothing would ever promote a round queued behind an
                    // exhausted shell type.
                    || self.ammunition[self.selected] == 0
                {
                    self.select(selected);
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
                self.clip = 0;
                self.start_reload(self.full_reload());
            }
        }
        self.revision += 1;
        Ok(())
    }

    /// Freeze the selected shell, admit the projectile, then debit ammunition.
    /// A rejected trigger leaves all gun state unchanged. Terminal flight faults
    /// retain the debit/reload: admission already created a real projectile.
    #[allow(clippy::too_many_arguments)]
    pub fn fire(
        &mut self,
        projectiles: &mut Projectiles,
        owner: u64,
        generation: u64,
        request_id: u64,
        selected: usize,
        trigger: Trigger,
        sample: Sample,
        range_origin: Vec3,
    ) -> Result<(Flight, u32), &'static str> {
        if selected != self.selected {
            return Err("gun_shell_changed");
        }
        if self.broken {
            return Err("gun_destroyed");
        }
        if self.remaining_us > 0 {
            return Err("gun_reloading");
        }
        if self.clip == 0 || self.ammunition[selected] == 0 {
            return Err("gun_empty");
        }
        let shell = self.definition.shells[selected];
        let direction = scatter(trigger.direction, trigger.dispersion_angle, sample)?;
        let launch = Launch {
            position: trigger.origin,
            velocity: direction * shell.speed,
            acceleration: Vec3([0., -shell.gravity, 0.]),
            lifetime_us: MAX_FLIGHT_US,
        }
        .limit_distance(shell.max_distance)?;
        let flight = projectiles.launch_round(
            owner,
            request_id,
            launch,
            RoundIdentity {
                generation,
                shell_id: shell.id,
            },
            Warhead {
                shell: shell.impact,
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
            self.clip = 0;
            self.start_reload(self.full_reload());
        }
        Ok((flight, shell.id))
    }
}
