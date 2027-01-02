//! What every vehicle did in one battle: the input of its result and rewards.
//!
//! A port of the ledgers of `lan_battle_server.py`. Hits on allies count only
//! as damage to the ally; an assist is paid for damage which another ally did.
use crate::{
    armor::Verdict,
    critical::{Change, Condition, Extra},
    geometry::Vec3,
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

/// From here on a hit counts as a sniper's.
const SNIPER_DISTANCE: f64 = 300.;
/// Health percentage at which armour that still holds is remarkable.
const WEAK_PERCENT: u32 = 10;

/// What only the moment of a kill can tell.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize)]
pub struct Kill {
    /// From the firing vehicle to the hit; absent without a shell.
    pub distance: Option<f64>,
    /// The victim stood in the base circle of its destroyer.
    pub defended_base: bool,
    pub actor_speed: f64,
    pub victim_speed: f64,
    #[serde(skip)]
    pub last_enemy: bool,
}

/// What medals ask about one vehicle. Absent numbers are zero.
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct Feats {
    #[serde(skip_serializing_if = "none")]
    pub ally_hits: u32,
    /// Direct hits which took health or broke something.
    #[serde(skip_serializing_if = "none")]
    pub damaging_hits: u32,
    #[serde(skip_serializing_if = "none")]
    pub sniper_damage: u32,
    /// Most direct hits in a row which its armour took without a loss.
    #[serde(skip_serializing_if = "none")]
    pub best_bounces: u32,
    /// Those which its hull or turret took while it had hardly any health left.
    #[serde(skip_serializing_if = "none")]
    pub weak_bounces: u32,
    #[serde(skip_serializing_if = "none")]
    pub best_shot_kills: u32,
    /// Living enemies when it became the last one of its team.
    #[serde(skip_serializing_if = "none")]
    pub lone_stand: u32,
    /// Its last round destroyed the last enemy, at once or by fire.
    #[serde(skip_serializing_if = "none")]
    pub last_round: bool,
    /// An enemy destroyed by its own team stood beside it.
    #[serde(skip_serializing_if = "none")]
    pub lucky: bool,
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
    /// Resisted hits which took no health, and those which did or could have.
    #[serde(skip_serializing_if = "none")]
    pub harmless: u32,
    #[serde(skip_serializing_if = "none")]
    pub harmful: u32,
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
    #[serde(skip_serializing_if = "Option::is_none")]
    pub kill: Option<Kill>,
    /// Somebody else hurt it while this one alone saw it.
    #[serde(skip_serializing_if = "none")]
    pub sole_spotter: bool,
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
    pub feats: Feats,
    #[serde(skip)]
    bounces: u32,
    pub targets: BTreeMap<u32, Deed>,
}

/// One loss of health with what the target suffered from before it.
pub struct Damage {
    pub attacker: u32,
    pub target: u32,
    pub allies: bool,
    pub amount: u32,
    pub destroyed: Option<Kill>,
    /// The shell which did it at once.
    pub shell: Option<u64>,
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
    flights: BTreeMap<u64, Flight>,
    /// Who set the vehicle on fire with its last round.
    last_fires: BTreeMap<u32, u32>,
}

/// One shell in the air.
struct Flight {
    origin: Vec3,
    /// Nothing was left to fire after it.
    last: bool,
    kills: u32,
}

/// The struck vehicle's state besides its impact.
#[derive(Clone, Copy, Debug)]
pub struct Hit {
    pub shell: u64,
    /// Mean damage of the shell, and whether it explodes.
    pub potential: f64,
    pub explosive: bool,
    pub max_health: u32,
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

    pub fn launched(&mut self, flight: u64, origin: Vec3, last: bool) {
        let kills = 0;
        self.flights.insert(
            flight,
            Flight {
                origin,
                last,
                kills,
            },
        );
    }

    pub fn landed(&mut self, flight: u64) {
        self.flights.remove(&flight);
    }

    /// How far a shell got from the vehicle which fired it.
    pub fn distance(&self, flight: u64, position: Vec3) -> Option<f64> {
        let flight = self.flights.get(&flight)?;
        Some((position - flight.origin).length())
    }

    pub fn stands_alone(&mut self, vehicle: u32, enemies: u32) {
        let feats = &mut self.row(vehicle).feats;
        feats.lone_stand = feats.lone_stand.max(enemies);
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

    /// One struck or splashed vehicle.
    pub fn hit(&mut self, attacker: u32, impact: &Impact, allies: bool, hit: Hit) {
        let target = impact.vehicle_id;
        let lights = |change: &Change| matches!(change, Change::Fire { burning: true });
        if impact.critical.iter().any(lights) {
            self.last_fires.remove(&target);
            if self.flights.get(&hit.shell).is_some_and(|v| v.last) {
                self.last_fires.insert(target, attacker);
            }
        }
        if impact.wreck || attacker == 0 {
            return;
        }
        if allies {
            let direct = !impact.splash && attacker != target;
            self.row(attacker).feats.ally_hits += u32::from(direct);
            return;
        }
        let potential = hit.potential.round() as u32;
        let mut harms = false;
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
                harms = true;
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
        let blocked = if impact.verdict != Verdict::Pierced && !hit.explosive {
            potential.saturating_sub(impact.damage)
        } else {
            0
        };
        deed.blocked += blocked;
        deed.harmful += u32::from(impact.damage > 0 || blocked > 0);
        let harmless = impact.verdict == Verdict::Resisted && impact.damage == 0;
        deed.harmless += u32::from(harmless);
        let harms = harms || impact.damage > 0;
        let far = self.distance(hit.shell, impact.position);
        let feats = &mut self.row(attacker).feats;
        feats.damaging_hits += u32::from(harms);
        if far.is_some_and(|far| far >= SNIPER_DISTANCE) {
            feats.sniper_damage += impact.damage;
        }
        let row = self.row(target);
        row.potential += potential;
        if harmless || impact.verdict == Verdict::Ricochet {
            row.bounces += 1;
            row.feats.best_bounces = row.feats.best_bounces.max(row.bounces);
            if impact.structural && impact.health * 100 <= WEAK_PERCENT * hit.max_health {
                row.feats.weak_bounces += 1;
            }
        } else if impact.damage > 0 {
            row.bounces = 0;
        }
    }

    /// Count one loss and name who helped to cause it.
    pub fn damage(&mut self, loss: Damage) -> Vec<Credit> {
        let (attacker, target, amount) = (loss.attacker, loss.target, loss.amount);
        let row = self.row(target);
        row.received += amount;
        if loss.destroyed.is_some() {
            (row.killer, row.death) = (attacker, Some(loss.cause));
        }
        if attacker == 0 || attacker == target || amount == 0 {
            return Vec::new();
        }
        if loss.allies {
            let row = self.row(attacker);
            row.ally_damage += amount;
            row.ally_kills += u32::from(loss.destroyed.is_some());
            return Vec::new();
        }
        let deed = self.deed(attacker, target);
        deed.damage += amount;
        if let Some(kill) = loss.destroyed {
            (deed.killed, deed.kill) = (Some(loss.cause), Some(kill));
            let burnt = loss.cause == "fire" && self.last_fires.get(&target) == Some(&attacker);
            let flight = loss.shell.and_then(|shell| self.flights.get_mut(&shell));
            let (last, kills) = flight.map_or((burnt, 0), |flight| {
                flight.kills += 1;
                (flight.last, flight.kills)
            });
            let feats = &mut self.row(attacker).feats;
            feats.last_round |= last && kill.last_enemy;
            feats.best_shot_kills = feats.best_shot_kills.max(kills);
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
        if let [watcher] = watchers[..] {
            if watcher != attacker {
                self.deed(watcher, target).sole_spotter = true;
            }
        }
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
            destroyed: None,
            shell: None,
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
            destroyed: Some(Kill::default()),
            ..damage(4, 60)
        });
        let row = &tally.rows()[&4];
        assert_eq!((row.ally_damage, row.ally_kills), (60, 1));
        assert!(row.targets.is_empty());
        assert_eq!(tally.rows()[&9].killer, 4);
    }

    fn impact(verdict: Verdict, damage: u32, health: u32) -> Impact {
        Impact {
            vehicle_id: 9,
            verdict,
            component: 1,
            component_name: "vehicleHull",
            material_kind: 1,
            armor: None,
            effective_armor: None,
            piercing: None,
            angle_cos: 1.,
            position: Vec3([0., 0., 350.]),
            direction: Vec3([0., 0., 1.]),
            splash: false,
            damage,
            critical: Vec::new(),
            stun_us: None,
            health,
            revision: 1,
            wreck: false,
            structural: true,
        }
    }

    const HIT: Hit = Hit {
        shell: 7,
        potential: 50.,
        explosive: false,
        max_health: 100,
    };

    #[test]
    fn a_run_of_bounces_ends_with_the_first_loss() {
        let mut tally = Tally::default();
        tally.launched(7, Vec3::default(), false);
        for (verdict, damage, health) in [
            (Verdict::Ricochet, 0, 60),
            (Verdict::Resisted, 0, 60),
            (Verdict::Pierced, 50, 10),
            (Verdict::Resisted, 0, 10),
        ] {
            tally.hit(4, &impact(verdict, damage, health), false, HIT);
        }
        tally.hit(4, &impact(Verdict::Pierced, 5, 5), true, HIT);
        let feats = &tally.rows()[&9].feats;
        assert_eq!((feats.best_bounces, feats.weak_bounces), (2, 1));
        let row = &tally.rows()[&4];
        let deed = &row.targets[&9];
        assert_eq!((deed.hits, deed.harmless, deed.harmful), (4, 2, 4));
        assert_eq!((row.feats.damaging_hits, row.feats.ally_hits), (1, 1));
        assert_eq!(row.feats.sniper_damage, 50);
    }

    #[test]
    fn the_last_round_counts_at_once_and_through_its_fire() {
        let last_enemy = Kill {
            last_enemy: true,
            ..Kill::default()
        };
        let killed = |target, shell, cause| Damage {
            target,
            destroyed: Some(last_enemy),
            shell,
            cause,
            ..damage(4, 60)
        };
        for (last, cause, shell) in [
            (true, "shot", Some(7)),
            (false, "shot", Some(7)),
            (true, "fire", None),
            (false, "fire", None),
        ] {
            let mut tally = Tally::default();
            tally.launched(7, Vec3::default(), last);
            let mut lit = impact(Verdict::Pierced, 5, 60);
            lit.critical = vec![Change::Fire { burning: true }];
            tally.hit(4, &lit, false, HIT);
            tally.damage(killed(9, shell, cause));
            tally.damage(killed(8, shell, "shot"));
            let feats = &tally.rows()[&4].feats;
            assert_eq!(feats.last_round, last, "{cause}");
            assert_eq!(feats.best_shot_kills, if shell.is_some() { 2 } else { 0 });
        }
    }

    #[test]
    fn only_a_single_watcher_reveals_an_enemy_alone() {
        let mut tally = Tally::default();
        tally.watched(9, vec![1, 2], false);
        tally.damage(damage(4, 10));
        assert!(!tally.rows()[&1].targets[&9].sole_spotter);
        tally.watched(9, vec![1], true);
        tally.damage(damage(4, 10));
        assert!(tally.rows()[&1].targets[&9].sole_spotter);
    }
}
