//! Physical-round admission ported from the working adapter's GunState.
//! The caller supplies explicit ammunition and reload data, and a frozen launch.
//! Descriptor export, dispersion, range and trigger/burst scheduling are separate.
use crate::projectile::{Flight, Launch, Projectiles, RoundIdentity};
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Definition {
    pub shell_ids: Vec<u32>,
    pub ammunition: Vec<u32>,
    pub selected: usize,
    pub clip_size: u32,
    pub reload_us: u64,
    pub clip_reload_us: u64,
}

#[derive(Clone, Debug, Serialize)]
pub struct State {
    definition: Definition,
    ammunition: Vec<u32>,
    selected: usize,
    clip: u32,
    remaining_us: u64,
}

impl Definition {
    pub fn build(&self) -> Result<State, &'static str> {
        if self.shell_ids.is_empty()
            || self.shell_ids.len() > 64
            || self.ammunition.len() != self.shell_ids.len()
            || self.selected >= self.shell_ids.len()
            || self.shell_ids.contains(&0)
            || self.shell_ids.iter().collect::<BTreeSet<_>>().len() != self.shell_ids.len()
            || self.clip_size == 0
            || self.reload_us == 0
        {
            return Err("invalid_gun_definition");
        }
        // GunState starts empty with a full reload, even with carried ammo.
        Ok(State {
            definition: self.clone(),
            ammunition: self.ammunition.clone(),
            selected: self.selected,
            clip: 0,
            remaining_us: self.reload_us,
        })
    }
}

impl State {
    pub fn selected(&self) -> usize {
        self.selected
    }

    pub fn advance(&mut self, elapsed_us: u64) {
        if self.remaining_us == 0 {
            return;
        }
        self.remaining_us = self.remaining_us.saturating_sub(elapsed_us);
        if self.remaining_us == 0 && self.clip == 0 {
            self.clip = self
                .definition
                .clip_size
                .min(self.ammunition[self.selected]);
        }
    }

    /// Freeze the selected shell, admit the projectile, then debit ammunition.
    /// A rejected launch leaves all gun state unchanged. Terminal flight faults
    /// retain the debit/reload: admission already created a real projectile.
    pub fn fire(
        &mut self,
        projectiles: &mut Projectiles,
        owner: u64,
        generation: u64,
        request_id: u64,
        selected: usize,
        launch: Launch,
    ) -> Result<(Flight, u32), &'static str> {
        if selected != self.selected {
            return Err("gun_shell_changed");
        }
        if self.remaining_us > 0 {
            return Err("gun_reloading");
        }
        if self.clip == 0 || self.ammunition[selected] == 0 {
            return Err("gun_empty");
        }
        let shell_id = self.definition.shell_ids[selected];
        let flight = projectiles.launch_round(
            owner,
            request_id,
            launch,
            RoundIdentity {
                generation,
                shell_id,
            },
        )?;
        self.ammunition[selected] -= 1;
        self.clip -= 1;
        if self.clip > 0 && self.ammunition[selected] > 0 {
            self.remaining_us = self.definition.clip_reload_us;
        } else {
            // Same exhaustion order as GunState.commit_burst_round's final
            // physical round. A queued shell-selection command is not inferred.
            if self.ammunition[selected] == 0 {
                for offset in 1..=self.ammunition.len() {
                    let next = (selected + offset) % self.ammunition.len();
                    if self.ammunition[next] > 0 {
                        self.selected = next;
                        break;
                    }
                }
            }
            self.clip = 0;
            self.remaining_us = self.definition.reload_us;
        }
        Ok((flight, shell_id))
    }
}
