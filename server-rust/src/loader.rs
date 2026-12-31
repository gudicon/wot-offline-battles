//! Loader perks which change reloading. Intuition ports the working adapter's
//! `_roll_loader_intuition`; Desperado follows #1513's skill data and text.
use crate::critical::Extra;
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;

/// Crewmen with a finished perk; only a conscious one helps.
#[derive(Clone, Debug, Deserialize, Serialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Intuition {
    pub carriers: BTreeSet<Extra>,
    /// Chance of each carrier that a changed shell arrives loaded.
    pub chance: f64,
}

/// Several carriers do not add up.
#[derive(Clone, Debug, Deserialize, Serialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Desperado {
    pub carriers: BTreeSet<Extra>,
    /// The perk works strictly below this share of full health.
    pub health_share: f64,
    pub reload_factor: f64,
}

#[derive(Clone, Debug, Default, Deserialize, Serialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Perks {
    #[serde(default)]
    pub intuition: Option<Intuition>,
    #[serde(default)]
    pub desperado: Option<Desperado>,
}

impl Perks {
    pub fn validate(&self) -> Result<(), &'static str> {
        let crew = |carriers: &BTreeSet<Extra>| carriers.iter().all(|name| name.is_crew());
        let share = |value: f64| (0. ..=1.).contains(&value);
        if self
            .intuition
            .as_ref()
            .is_some_and(|perk| !crew(&perk.carriers) || !share(perk.chance))
            || self.desperado.as_ref().is_some_and(|perk| {
                !crew(&perk.carriers)
                    || !share(perk.health_share)
                    || !perk.reload_factor.is_finite()
                    || perk.reload_factor <= 0.
            })
        {
            return Err("invalid_loader_perks");
        }
        Ok(())
    }

    /// Roll every conscious carrier once for one shell change.
    pub fn intuition(&self, out: impl Fn(Extra) -> bool, mut draw: impl FnMut() -> f64) -> bool {
        self.intuition.as_ref().is_some_and(|perk| {
            perk.carriers
                .iter()
                .filter(|&&name| !out(name))
                .any(|_| draw() < perk.chance)
        })
    }

    /// Full-reload multiplier at the present share of health.
    pub fn reload_factor(&self, out: impl Fn(Extra) -> bool, health_share: f64) -> f64 {
        match &self.desperado {
            Some(perk)
                if health_share < perk.health_share
                    && perk.carriers.iter().any(|&name| !out(name)) =>
            {
                perk.reload_factor
            }
            _ => 1.,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn perks() -> Perks {
        let carriers = BTreeSet::from([Extra::Loader1, Extra::Loader2]);
        Perks {
            intuition: Some(Intuition {
                carriers: carriers.clone(),
                chance: 0.17,
            }),
            desperado: Some(Desperado {
                carriers,
                health_share: 0.1,
                reload_factor: 0.909,
            }),
        }
    }

    #[test]
    fn every_conscious_loader_rolls_intuition_once() {
        let perks = perks();
        let roll = |out: &[Extra], draws: &[f64]| {
            let mut left = draws.iter();
            let lucky = perks.intuition(|name| out.contains(&name), || *left.next().unwrap());
            (lucky, left.count())
        };
        assert_eq!(roll(&[], &[0.17, 0.169]), (true, 0));
        assert_eq!(roll(&[], &[0.5, 0.5]), (false, 0));
        assert_eq!(roll(&[Extra::Loader1], &[0.17, 0.]), (false, 1));
        assert_eq!(roll(&[Extra::Loader1, Extra::Loader2], &[0.]), (false, 1));
    }

    #[test]
    fn desperado_works_once_below_its_health_with_a_conscious_loader() {
        let perks = perks();
        let factor = |out: &[Extra], share| perks.reload_factor(|name| out.contains(&name), share);
        assert_eq!(factor(&[], 0.1), 1.);
        assert_eq!(factor(&[], 0.099), 0.909);
        assert_eq!(factor(&[Extra::Loader2], 0.05), 0.909);
        assert_eq!(factor(&[Extra::Loader1, Extra::Loader2], 0.05), 1.);
        assert_eq!(Perks::default().reload_factor(|_| false, 0.01), 1.);
    }

    #[test]
    fn perks_of_devices_and_impossible_numbers_are_refused() {
        assert!(perks().validate().is_ok() && Perks::default().validate().is_ok());
        let change = |edit: fn(&mut Perks)| {
            let mut value = perks();
            edit(&mut value);
            value.validate().is_err()
        };
        assert!(change(|p| {
            p.intuition.as_mut().unwrap().carriers.insert(Extra::Gun);
        }));
        assert!(change(|p| p.intuition.as_mut().unwrap().chance = 1.1));
        assert!(change(
            |p| p.desperado.as_mut().unwrap().health_share = f64::NAN
        ));
        assert!(change(|p| p.desperado.as_mut().unwrap().reload_factor = 0.));
    }
}
