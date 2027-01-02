//! What every vehicle did in one battle: the input of its result and rewards.
//!
//! A port of the ledgers of `lan_battle_server.py`. Hits on allies count only
//! as damage to the ally; an assist is paid for damage which another ally did.
use crate::{
    armor::Verdict,
    critical::{Change, Condition, Extra},
    target::Impact,
};
use serde::Serialize;
use std::collections::{BTreeMap, BTreeSet};

fn none<T: Default + PartialEq>(value: &T) -> bool {
    *value == T::default()
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Crit {
    Damaged,
    Destroyed,
    Out,
}

/// What one vehicle did to another. Absent numbers are zero.
#[derive(Clone, Debug, Default, Serialize)]
pub struct Deed {
    #[serde(skip_serializing_if = "none")]
    pub spotted: bool,
    #[serde(skip_serializing_if = "none")]
    pub hits: u32,
    #[serde(skip_serializing_if = "none")]
    pub pierced: u32,
    #[serde(skip_serializing_if = "none")]
    pub blasts: u32,
    #[serde(skip_serializing_if = "none")]
    pub ricochets: u32,
    #[serde(skip_serializing_if = "none")]
    pub resisted: u32,
    #[serde(skip_serializing_if = "none")]
    pub damage: u32,
    /// Damage which its armour kept out.
    #[serde(skip_serializing_if = "none")]
    pub blocked: u32,
    #[serde(skip_serializing_if = "none")]
    pub fires: u32,
    #[serde(skip_serializing_if = "none")]
    pub stuns: u32,
    #[serde(skip_serializing_if = "none")]
    pub stun_us: u64,
    #[serde(skip_serializing_if = "none")]
    pub assisted_track: u32,
    #[serde(skip_serializing_if = "none")]
    pub assisted_radio: u32,
    #[serde(skip_serializing_if = "none")]
    pub assisted_stun: u32,
    /// How it destroyed the other one.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub killed: Option<&'static str>,
    #[serde(skip_serializing_if = "none")]
    pub crits: BTreeSet<(Extra, Crit)>,
}

#[derive(Clone, Debug, Default, Serialize)]
pub struct Row {
    pub shots: u32,
    /// Rounds fired by shell identity.
    pub shells: BTreeMap<u32, u32>,
    pub equipment: BTreeSet<u32>,
    /// Damage it took from anybody, and what the shells could have done.
    pub received: u32,
    pub potential: u32,
    pub capture_points: u32,
    pub dropped_points: u32,
    pub ally_damage: u32,
    pub ally_kills: u32,
    /// Who destroyed it and how; zero for nobody.
    pub killer: u32,
    pub death: Option<&'static str>,
    pub targets: BTreeMap<u32, Deed>,
}

/// One loss of health with what the target suffered from before it.
pub struct Damage {
    pub attacker: u32,
    pub target: u32,
    pub allies: bool,
    pub amount: u32,
    pub destroyed: bool,
    pub cause: &'static str,
    pub immobile: bool,
    pub stunned: bool,
}

/// What one vehicle earned by damage or by a discovery of somebody else's.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Merit {
    Spotted,
    Track,
    Stun,
    Radio,
}

/// One merit as the HUD of its vehicle announces it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
pub struct Credit {
    pub vehicle_id: u32,
    pub target_id: u32,
    pub merit: Merit,
    pub damage: u32,
}

#[derive(Default)]
pub struct Tally {
    rows: BTreeMap<u32, Row>,
    /// Living enemies with a direct line to each vehicle at its last sample.
    watchers: BTreeMap<u32, Vec<u32>>,
    trackers: BTreeMap<u32, u32>,
    stunners: BTreeMap<u32, u32>,
}

/// Equal parts of a whole; the first ones get the rest.
fn shares(amount: u32, count: usize) -> impl Iterator<Item = u32> {
    let count = count as u32;
    (0..count).map(move |index| amount / count + u32::from(index < amount % count))
}

impl Tally {
    pub fn row(&mut self, vehicle: u32) -> &mut Row {
        self.rows.entry(vehicle).or_default()
    }

    fn deed(&mut self, vehicle: u32, target: u32) -> &mut Deed {
        self.row(vehicle).targets.entry(target).or_default()
    }

    pub fn rows(&self) -> &BTreeMap<u32, Row> {
        &self.rows
    }

    pub fn shot(&mut self, vehicle: u32, shell: u32) {
        let row = self.row(vehicle);
        row.shots += 1;
        *row.shells.entry(shell).or_default() += 1;
    }

    /// Who sees the vehicle now. A team which did not know it credits them all.
    pub fn watched(&mut self, vehicle: u32, watchers: Vec<u32>, known: bool) -> Vec<Credit> {
        let mut credits = Vec::new();
        if !known {
            for &watcher in &watchers {
                self.deed(watcher, vehicle).spotted = true;
                credits.push(Credit {
                    vehicle_id: watcher,
                    target_id: vehicle,
                    merit: Merit::Spotted,
                    damage: 0,
                });
            }
        }
        self.watchers.insert(vehicle, watchers);
        credits
    }

    /// One struck or splashed vehicle; `potential` is the shell's mean damage.
    pub fn hit(&mut self, attacker: u32, impact: &Impact, allies: bool, shell: (f64, bool)) {
        let target = impact.vehicle_id;
        if impact.wreck || allies || attacker == 0 {
            return;
        }
        let (potential, explosive) = (shell.0.round() as u32, shell.1);
        for change in &impact.critical {
            let crit = match change {
                Change::Device { name, state, .. } => match state {
                    Condition::Critical => Some((*name, Crit::Damaged)),
                    Condition::Destroyed => Some((*name, Crit::Destroyed)),
                    _ => None,
                },
                Change::Crew { name, out: true } => Some((*name, Crit::Out)),
                Change::Fire { burning: true } => {
                    self.deed(attacker, target).fires += 1;
                    None
                }
                _ => None,
            };
            if let Some(crit) = crit {
                if crit.0.is_track() && crit.1 == Crit::Destroyed {
                    self.trackers.insert(target, attacker);
                }
                self.deed(attacker, target).crits.insert(crit);
            }
        }
        if let Some(stun_us) = impact.stun_us {
            self.stunners.insert(target, attacker);
            let deed = self.deed(attacker, target);
            deed.stuns += 1;
            deed.stun_us += stun_us;
        }
        let deed = self.deed(attacker, target);
        if impact.splash {
            deed.blasts += 1;
            return;
        }
        deed.hits += 1;
        match impact.verdict {
            Verdict::Pierced => deed.pierced += 1,
            Verdict::Ricochet => deed.ricochets += 1,
            Verdict::Resisted => deed.resisted += 1,
        }
        if impact.verdict != Verdict::Pierced && !explosive {
            deed.blocked += potential.saturating_sub(impact.damage);
        }
        self.row(target).potential += potential;
    }

    /// Count one loss and name who helped to cause it.
    pub fn damage(&mut self, loss: Damage) -> Vec<Credit> {
        let (attacker, target, amount) = (loss.attacker, loss.target, loss.amount);
        let row = self.row(target);
        row.received += amount;
        if loss.destroyed {
            (row.killer, row.death) = (attacker, Some(loss.cause));
        }
        if attacker == 0 || attacker == target || amount == 0 {
            return Vec::new();
        }
        if loss.allies {
            let row = self.row(attacker);
            row.ally_damage += amount;
            row.ally_kills += u32::from(loss.destroyed);
            return Vec::new();
        }
        let deed = self.deed(attacker, target);
        deed.damage += amount;
        if loss.destroyed {
            deed.killed = Some(loss.cause);
        }
        let other = |holders: &BTreeMap<u32, u32>| {
            holders.get(&target).copied().filter(|&id| id != attacker)
        };
        let mut credits = Vec::new();
        let mut credit = |vehicle_id, merit, damage| {
            credits.push(Credit {
                vehicle_id,
                target_id: target,
                merit,
                damage,
            });
        };
        if let Some(holder) = other(&self.trackers).filter(|_| loss.immobile) {
            self.deed(holder, target).assisted_track += amount;
            credit(holder, Merit::Track, amount);
        }
        if let Some(holder) = other(&self.stunners).filter(|_| loss.stunned) {
            self.deed(holder, target).assisted_stun += amount;
            credit(holder, Merit::Stun, amount);
        }
        let watchers = self.watchers.get(&target).cloned().unwrap_or_default();
        if !watchers.contains(&attacker) {
            for (&watcher, share) in watchers.iter().zip(shares(amount, watchers.len())) {
                self.deed(watcher, target).assisted_radio += share;
                if share > 0 {
                    credit(watcher, Merit::Radio, share);
                }
            }
        }
        credits
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn damage(attacker: u32, amount: u32) -> Damage {
        Damage {
            attacker,
            target: 9,
            allies: false,
            amount,
            destroyed: false,
            cause: "shot",
            immobile: false,
            stunned: false,
        }
    }

    #[test]
    fn watchers_share_damage_of_a_shooter_which_does_not_see_the_target() {
        let mut tally = Tally::default();
        let found = tally.watched(9, vec![1, 2, 3], false);
        assert_eq!(
            Vec::from_iter(found.iter().map(|v| v.vehicle_id)),
            [1, 2, 3]
        );
        let credits = tally.damage(damage(4, 100));
        let told = credits.iter().map(|v| (v.vehicle_id, v.merit, v.damage));
        let radio = [(1, 34), (2, 33), (3, 33)].map(|(id, share)| (id, Merit::Radio, share));
        assert_eq!(Vec::from_iter(told), radio);
        let radio = |tally: &Tally, id| tally.rows()[&id].targets[&9].assisted_radio;
        assert_eq!([1, 2, 3].map(|id| radio(&tally, id)), [34, 33, 33]);
        assert!(tally.rows()[&1].targets[&9].spotted);
        // One which sees it itself needs nobody.
        assert!(tally.damage(damage(1, 50)).is_empty());
        assert_eq!(radio(&tally, 2), 33);
        assert_eq!(tally.rows()[&9].received, 150);
    }

    #[test]
    fn a_team_discovers_a_known_vehicle_once() {
        let mut tally = Tally::default();
        tally.watched(9, vec![1], false);
        assert!(tally.watched(9, vec![1, 2], true).is_empty());
        assert!(tally.rows()[&1].targets[&9].spotted);
        assert!(!tally.rows().contains_key(&2));
    }

    #[test]
    fn tracks_and_stuns_pay_their_author_only_while_they_last() {
        let mut tally = Tally::default();
        tally.trackers.insert(9, 1);
        tally.stunners.insert(9, 2);
        tally.damage(Damage {
            immobile: true,
            stunned: true,
            ..damage(4, 60)
        });
        tally.damage(damage(4, 40));
        let deed = |id: u32| &tally.rows()[&id].targets[&9];
        assert_eq!((deed(1).assisted_track, deed(2).assisted_stun), (60, 60));
        assert_eq!(deed(4).damage, 100);
    }

    #[test]
    fn a_hit_on_an_ally_earns_nothing() {
        let mut tally = Tally::default();
        tally.damage(Damage {
            allies: true,
            destroyed: true,
            ..damage(4, 60)
        });
        let row = &tally.rows()[&4];
        assert_eq!((row.ally_damage, row.ally_kills), (60, 1));
        assert!(row.targets.is_empty());
        assert_eq!(tally.rows()[&9].killer, 4);
    }
}
