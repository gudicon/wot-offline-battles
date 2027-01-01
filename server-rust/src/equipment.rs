//! Consumables of one vehicle: kits, extinguishers, fuel, the RPM limiter and food.
//!
//! Ports the working `equipment_mechanics.py`. Charges, cooldown and bonuses
//! come from the exact client descriptors; nothing here has a default.
use crate::critical::{Extra, Internals, State};
use crate::stun;
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Kind {
    Repairkit,
    Medkit,
    Extinguisher,
    /// Works for the whole battle by being mounted.
    Fuel,
    /// Switched on and off; it wears the engine while it is on.
    RpmLimiter,
    /// Food: the client's crew factors already contain it for the whole battle.
    Stimulator,
}

/// One mounted consumable as the client descriptor defines it.
#[derive(Clone, Copy, Debug, Deserialize, Serialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Kit {
    pub id: u32,
    pub kind: Kind,
    /// Charges for the whole battle; None is unlimited.
    pub uses: Option<u32>,
    pub cooldown_us: u64,
    /// Works by itself and never on command.
    pub automatic: bool,
    /// Treats everything at once instead of one chosen device or crewman.
    pub whole: bool,
    /// Passive of an unused repair or first aid kit.
    pub bonus: f64,
    /// Mounted engine-fire factor of an extinguisher.
    pub fire_chance: f64,
    /// Engine power factor of fuel, or of a limiter while it is on.
    pub power: f64,
    /// Engine health which a limiter takes each second while it is on.
    pub engine_wear: f64,
    /// How much an unused consumable shortens and weakens a stun.
    #[serde(default)]
    pub stun_resistance: [f64; 2],
}

/// What mounted consumables change without being used.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Passives {
    pub fire_chance: f64,
    pub crew_hit: f64,
    pub repair: f64,
    pub power: f64,
    pub stun_resistance: [f64; 2],
}

impl Default for Passives {
    fn default() -> Self {
        Self {
            fire_chance: 1.,
            crew_hit: 1.,
            repair: 1.,
            power: 1.,
            stun_resistance: [0.; 2],
        }
    }
}

#[derive(Clone, Copy, Debug)]
struct Slot {
    kit: Kit,
    uses: Option<u32>,
    cooldown_us: u64,
    /// Only a limiter can be on.
    active: bool,
    /// A server crew reacts one tick after it first sees the damage.
    noticed: bool,
}

/// Shares by which something shortens and weakens a stun.
pub fn valid_resistance(value: [f64; 2]) -> bool {
    value.iter().all(|share| (0. ..=1.).contains(share))
}

/// Changing charges and cooldowns of at most three consumables.
#[derive(Clone, Debug, Default)]
pub struct Equipment(Vec<Slot>);

/// Client view of one consumable.
#[derive(Clone, Copy, Debug, Serialize)]
pub struct Status {
    id: u32,
    uses: Option<u32>,
    cooldown_us: u64,
    active: bool,
}

impl Slot {
    fn ready(&self) -> bool {
        self.uses != Some(0) && self.cooldown_us == 0
    }

    fn helps(&self, state: &State, stun: &stun::State, selected: Option<Extra>) -> bool {
        let fits = |damaged: &dyn Fn(Extra) -> bool, any: bool| match selected {
            _ if self.kit.whole => any,
            Some(name) => damaged(name),
            None => false,
        };
        match self.kit.kind {
            Kind::Extinguisher => state.burning(),
            Kind::Repairkit => fits(&|name| state.is_damaged(name), state.any_damaged()),
            // A stun makes any choice good: stock sends the commander then.
            Kind::Medkit => {
                stun.present().is_some() || fits(&|name| state.is_out(name), state.any_out())
            }
            Kind::Fuel | Kind::RpmLimiter | Kind::Stimulator => false,
        }
    }

    fn spend(
        &mut self,
        state: &mut State,
        stun: &mut stun::State,
        data: &Internals,
        selected: Option<Extra>,
    ) {
        let selected = selected.filter(|_| !self.kit.whole);
        match self.kit.kind {
            Kind::Extinguisher => state.extinguish(data),
            Kind::Repairkit => state.restore_devices(data, selected),
            Kind::Medkit => {
                // Without a choice a small kit treats the stun alone.
                if self.kit.whole || selected.is_some() {
                    state.restore_crew(selected);
                }
                stun.clear();
            }
            Kind::Fuel | Kind::RpmLimiter | Kind::Stimulator => return,
        }
        self.uses = self.uses.map(|uses| uses - 1);
        self.cooldown_us = self.kit.cooldown_us;
        self.noticed = false;
    }
}

impl Equipment {
    pub fn new(kits: &[Kit]) -> Result<Self, &'static str> {
        let sound = kits.len() <= 3
            && kits.iter().enumerate().all(|(index, kit)| {
                kits[..index].iter().all(|other| other.id != kit.id)
                    && kit.uses != Some(0)
                    && kit.bonus.is_finite()
                    && kit.bonus >= 0.
                    && kit.fire_chance.is_finite()
                    && kit.fire_chance >= 0.
                    && kit.power > 0.
                    && kit.power <= 10.
                    && (0. ..=1_000.).contains(&kit.engine_wear)
                    && valid_resistance(kit.stun_resistance)
            });
        if !sound {
            return Err("invalid_equipment");
        }
        Ok(Self(
            kits.iter()
                .map(|&kit| Slot {
                    kit,
                    uses: kit.uses,
                    cooldown_us: 0,
                    active: false,
                    noticed: false,
                })
                .collect(),
        ))
    }

    pub fn passives(&self) -> Passives {
        let mut result = Passives::default();
        let (mut repair, mut protection) = (0., 0.);
        for slot in &self.0 {
            if slot.uses != Some(0) {
                for (sum, value) in result
                    .stun_resistance
                    .iter_mut()
                    .zip(slot.kit.stun_resistance)
                {
                    *sum += value;
                }
            }
            // An extinguisher works by being mounted, a kit only until spent.
            match slot.kit.kind {
                Kind::Extinguisher => result.fire_chance *= slot.kit.fire_chance,
                Kind::Repairkit if slot.uses != Some(0) => repair += slot.kit.bonus,
                Kind::Medkit if slot.uses != Some(0) => protection += slot.kit.bonus,
                Kind::Fuel => result.power *= slot.kit.power,
                Kind::RpmLimiter if slot.active => result.power *= slot.kit.power,
                _ => {}
            }
        }
        result.repair = 1. + repair;
        // The descriptor stores 0.30 for the advertised 15 percent.
        result.crew_hit = (1. - 0.5 * protection).max(0.);
        result
    }

    pub fn advance(&mut self, elapsed_us: u64) {
        for slot in &mut self.0 {
            slot.cooldown_us = slot.cooldown_us.saturating_sub(elapsed_us);
        }
    }

    /// Use one consumable on command. A refusal changes nothing.
    pub fn activate(
        &mut self,
        id: u32,
        selected: Option<Extra>,
        state: &mut State,
        stun: &mut stun::State,
        data: &Internals,
    ) -> Result<(), &'static str> {
        let slot = self.0.iter_mut().find(|slot| slot.kit.id == id);
        let slot = slot.ok_or("equipment_not_mounted")?;
        if slot.kit.automatic || matches!(slot.kit.kind, Kind::Fuel | Kind::Stimulator) {
            return Err("equipment_automatic_only");
        }
        if !slot.ready() {
            return Err("equipment_not_ready");
        }
        if !slot.helps(state, stun, selected) {
            return Err("equipment_not_needed");
        }
        slot.spend(state, stun, data, selected);
        Ok(())
    }

    /// Switch a limiter. Like the working adapter's, it has no cooldown.
    pub fn switch(&mut self, id: u32, active: bool) -> Result<(), &'static str> {
        let slot = self.0.iter_mut().find(|slot| slot.kit.id == id);
        let slot = slot.ok_or("equipment_not_mounted")?;
        if slot.kit.kind != Kind::RpmLimiter || slot.active == active {
            return Err("equipment_not_needed");
        }
        slot.active = active;
        Ok(())
    }

    /// Engine health which active limiters take in this interval.
    pub fn engine_wear(&self, elapsed_us: u64) -> f64 {
        let active = self.0.iter().filter(|slot| slot.active);
        active.map(|slot| slot.kit.engine_wear).sum::<f64>() * elapsed_us as f64 / 1e6
    }

    /// Let automatic consumables work, and a server crew use its own kits.
    pub fn poll(
        &mut self,
        state: &mut State,
        stun: &mut stun::State,
        data: &Internals,
        crew: bool,
    ) {
        for slot in &mut self.0 {
            let wanted = slot.ready()
                && slot.helps(state, stun, None)
                && (slot.kit.kind != Kind::Repairkit || !crew || state.worth_a_repair_kit());
            let kit = crew && slot.kit.kind != Kind::Extinguisher;
            if !wanted {
                slot.noticed = false;
            } else if kit && !slot.noticed {
                slot.noticed = true;
            } else if kit || slot.kit.automatic {
                slot.spend(state, stun, data, None);
            }
        }
    }

    pub fn status(&self) -> Vec<Status> {
        let status = |slot: &Slot| Status {
            id: slot.kit.id,
            uses: slot.uses,
            cooldown_us: slot.cooldown_us,
            active: slot.active,
        };
        self.0.iter().map(status).collect()
    }
}
