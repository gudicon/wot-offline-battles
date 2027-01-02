//! Crew skills which act on single events of a battle, ported from the working
//! adapter. Each works while one of its carriers is conscious.
use crate::critical::Extra;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

/// The working adapter's upper bound of Controlled Impact.
const RAM_BONUS_LIMIT: f64 = 0.15;

/// One finished perk with the client's number.
#[derive(Clone, Debug, Deserialize, Serialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Perk {
    pub carriers: BTreeSet<Extra>,
    pub value: f64,
}

/// Seconds for which the target stays visible longer inside a sector of the gun.
#[derive(Clone, Debug, Deserialize, Serialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Designation {
    pub carriers: BTreeSet<Extra>,
    pub seconds: f64,
    pub half_angle: f64,
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq)]
#[serde(deny_unknown_fields, default)]
pub struct Talents {
    /// Deadeye: added to the chance that a solid shell hits a module.
    pub sniper: Option<Perk>,
    /// Preventative Maintenance: factor of the chance that an engine burns.
    pub tidy: Option<Perk>,
    /// Call for Vengeance: seconds for which a lost crew still reports.
    pub last_effort: Option<Perk>,
    /// Designated Target.
    pub designation: Option<Designation>,
    /// Controlled Impact: share of ram damage by each carrier's level.
    pub ramming: BTreeMap<Extra, f64>,
    /// Armorer: what each carrier leaves of a damaged gun's dispersion.
    pub gunsmith: BTreeMap<Extra, f64>,
    /// Eagle Eye: what each carrier adds to the view through broken optics.
    pub optics: BTreeMap<Extra, f64>,
    /// Armour factor of a spall liner against rams and bursts.
    pub spall: f64,
    /// What the liner leaves of the chance to hit a crewman.
    pub crew_hit: f64,
}

impl Default for Talents {
    fn default() -> Self {
        Self {
            sniper: None,
            tidy: None,
            last_effort: None,
            designation: None,
            ramming: BTreeMap::new(),
            gunsmith: BTreeMap::new(),
            optics: BTreeMap::new(),
            spall: 1.,
            crew_hit: 1.,
        }
    }
}

fn awake(carriers: &BTreeSet<Extra>, out: impl Fn(Extra) -> bool) -> bool {
    carriers.iter().any(|&name| !out(name))
}

impl Talents {
    pub fn validate(&self) -> Result<(), &'static str> {
        let crew = |carriers: &BTreeSet<Extra>| carriers.iter().all(|name| name.is_crew());
        let perk = |perk: &Option<Perk>, limit: f64| {
            perk.as_ref()
                .is_none_or(|perk| crew(&perk.carriers) && (0. ..=limit).contains(&perk.value))
        };
        let sound = perk(&self.sniper, 1.)
            && perk(&self.tidy, 1.)
            && perk(&self.last_effort, 60.)
            && self.designation.as_ref().is_none_or(|value| {
                crew(&value.carriers)
                    && (0. ..=60.).contains(&value.seconds)
                    && (0. ..=std::f64::consts::PI).contains(&value.half_angle)
            })
            && self
                .ramming
                .iter()
                .all(|(name, share)| name.is_crew() && (0. ..=1.).contains(share))
            && self
                .gunsmith
                .iter()
                .all(|(name, factor)| name.is_crew() && (0. ..=1.).contains(factor))
            && self
                .optics
                .iter()
                .all(|(name, factor)| name.is_crew() && (1. ..=10.).contains(factor))
            && self.spall.is_finite()
            && self.spall >= 1.
            && (0. ..=1.).contains(&self.crew_hit);
        sound.then_some(()).ok_or("invalid_crew_talents")
    }

    /// What this crew adds to a solid shell's chance to hit each module and crewman.
    pub fn device_chance(&self, out: impl Fn(Extra) -> bool) -> f64 {
        match &self.sniper {
            Some(perk) if awake(&perk.carriers, out) => perk.value,
            _ => 0.,
        }
    }

    pub fn fire_chance(&self, out: impl Fn(Extra) -> bool) -> f64 {
        match &self.tidy {
            Some(perk) if awake(&perk.carriers, out) => perk.value,
            _ => 1.,
        }
    }

    /// Several carriers do not add up.
    pub fn ram_bonus(&self, out: impl Fn(Extra) -> bool) -> f64 {
        self.ramming
            .iter()
            .filter(|&(&name, _)| !out(name))
            .fold(0., |best: f64, (_, &share)| best.max(share))
            .min(RAM_BONUS_LIMIT)
    }

    /// Factor of the dispersion while the gun is damaged but works.
    pub fn damaged_gun(&self, out: impl Fn(Extra) -> bool) -> f64 {
        self.gunsmith
            .iter()
            .filter(|&(&name, _)| !out(name))
            .fold(1., |best: f64, (_, &factor)| best.min(factor))
    }

    /// Factor of the view range while the optics are broken.
    pub fn broken_optics(&self, out: impl Fn(Extra) -> bool) -> f64 {
        self.optics
            .iter()
            .filter(|&(&name, _)| !out(name))
            .fold(1., |best: f64, (_, &factor)| best.max(factor))
    }

    /// For how long an enemy stays visible longer; `aside` is his angle off the gun.
    pub fn extra_memory(&self, aside: f64, out: impl Fn(Extra) -> bool) -> f64 {
        match &self.designation {
            Some(value)
                if aside.abs() <= value.half_angle + 1e-9 && awake(&value.carriers, out) =>
            {
                value.seconds
            }
            _ => 0.,
        }
    }

    /// For how long a crew reports after its vehicle is destroyed. `out` names
    /// those who were knocked out before the last blow.
    pub fn last_report(&self, out: impl Fn(Extra) -> bool) -> f64 {
        match &self.last_effort {
            Some(perk) if awake(&perk.carriers, out) => perk.value,
            _ => 0.,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_talent_leaves_with_its_last_conscious_carrier() {
        let carriers = BTreeSet::from([Extra::Gunner1, Extra::Gunner2]);
        let perk = |value| {
            Some(Perk {
                carriers: carriers.clone(),
                value,
            })
        };
        let crew = Talents {
            sniper: perk(0.03),
            tidy: perk(0.75),
            last_effort: perk(2.),
            designation: Some(Designation {
                carriers: carriers.clone(),
                seconds: 2.,
                half_angle: 0.0873,
            }),
            ramming: BTreeMap::from([(Extra::Gunner1, 0.15), (Extra::Gunner2, 0.06)]),
            gunsmith: BTreeMap::from([(Extra::Gunner1, 0.8), (Extra::Gunner2, 0.9)]),
            optics: BTreeMap::from([(Extra::Gunner1, 1.2)]),
            spall: 1.2,
            crew_hit: 0.8,
        };
        crew.validate().unwrap();
        let values = |gone: &[Extra]| {
            let out = |name| gone.contains(&name);
            (
                crew.device_chance(out),
                crew.fire_chance(out),
                crew.ram_bonus(out),
                crew.extra_memory(-0.08, out),
                crew.last_report(out),
            )
        };
        assert_eq!(values(&[]), (0.03, 0.75, 0.15, 2., 2.));
        assert_eq!(values(&[Extra::Gunner1]), (0.03, 0.75, 0.06, 2., 2.));
        assert_eq!(
            values(&[Extra::Gunner1, Extra::Gunner2]),
            (0., 1., 0., 0., 0.)
        );
        assert_eq!(crew.extra_memory(0.09, |_| false), 0.);
        let gone = |name| name == Extra::Gunner1;
        assert_eq!(
            (crew.damaged_gun(|_| false), crew.damaged_gun(gone)),
            (0.8, 0.9)
        );
        assert_eq!(
            (crew.broken_optics(|_| false), crew.broken_optics(gone)),
            (1.2, 1.)
        );
        let weaker = Talents {
            spall: 0.9,
            ..crew.clone()
        };
        let device = Talents {
            ramming: BTreeMap::from([(Extra::Gun, 0.1)]),
            ..crew
        };
        assert!(weaker.validate().is_err() && device.validate().is_err());
    }
}
