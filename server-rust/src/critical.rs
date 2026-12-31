//! Module damage, crew knock-outs and fire, ported from the working adapter's
//! critical_damage.py, device_damage.py and track_damage.py. They are that
//! project's reviewed development laws, not a recovered retail server.
//! Consumables, crew skills and optional devices are not implemented, so their
//! factors keep the source's bare-vehicle values.
use crate::armor::Shell;
use crate::dispersion::Random;
use crate::interior::Zone;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet};

/// Uniform spread of a shell's device damage.
const DEVICE_SPREAD: f64 = 0.25;
const CRITICAL_FRACTION: f64 = 0.5;
const TRACK_REPAIR_SECONDS: f64 = 12.;
const DEVICE_REPAIR_SECONDS: f64 = 21.6;
const FIRE_DAMAGE_FRACTION: f64 = 0.05;
const FIRE_US: u64 = 10_000_000;
const SECOND_US: u64 = 1_000_000;
/// #1513 role factor: 0.57 + 0.43 of a level, a live commander adding a tenth.
const FIT: f64 = 0.57 + 0.43 * 1.1;
const ROLE_OUT: f64 = 0.57;
const COMMANDER_OUT: f64 = 1.;
const DAMAGED: f64 = 0.5;
const DESTROYED: f64 = 0.25;
const MINIMUM_VISION: f64 = 0.5;

/// Vehicle extras which hold module or crew health, in the source's event order.
#[derive(Clone, Copy, Debug, Deserialize, Serialize, PartialEq, Eq, PartialOrd, Ord)]
pub enum Extra {
    #[serde(rename = "ammoBayHealth")]
    AmmoBay,
    #[serde(rename = "engineHealth")]
    Engine,
    #[serde(rename = "fuelTankHealth")]
    FuelTank,
    #[serde(rename = "gunHealth")]
    Gun,
    #[serde(rename = "leftTrackHealth")]
    LeftTrack,
    #[serde(rename = "radioHealth")]
    Radio,
    #[serde(rename = "rightTrackHealth")]
    RightTrack,
    #[serde(rename = "surveyingDeviceHealth")]
    SurveyingDevice,
    #[serde(rename = "turretRotatorHealth")]
    TurretRotator,
    #[serde(rename = "commanderHealth")]
    Commander,
    #[serde(rename = "driverHealth")]
    Driver,
    #[serde(rename = "gunner1Health")]
    Gunner1,
    #[serde(rename = "gunner2Health")]
    Gunner2,
    #[serde(rename = "loader1Health")]
    Loader1,
    #[serde(rename = "loader2Health")]
    Loader2,
    #[serde(rename = "radioman1Health")]
    Radioman1,
    #[serde(rename = "radioman2Health")]
    Radioman2,
}

const DEVICES: [Extra; 9] = [
    Extra::AmmoBay,
    Extra::Engine,
    Extra::FuelTank,
    Extra::Gun,
    Extra::LeftTrack,
    Extra::Radio,
    Extra::RightTrack,
    Extra::SurveyingDevice,
    Extra::TurretRotator,
];

impl Extra {
    pub fn is_crew(self) -> bool {
        self >= Self::Commander
    }

    fn is_track(self) -> bool {
        matches!(self, Self::LeftTrack | Self::RightTrack)
    }
}

/// The device or crewman behind one armour material.
#[derive(Clone, Copy, Debug, Deserialize, Serialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Exposed {
    pub extra: Extra,
    /// Shell damage channel of the material: 0 is armour, 1 is devices.
    pub channel: u8,
    /// Chance to be hit by a projectile and by an explosion.
    pub chances: [f64; 2],
}

#[derive(Clone, Copy, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
enum Role {
    Commander,
    Driver,
    Gunner,
    Loader,
    Radioman,
}

#[derive(Clone, Copy, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Health {
    max_health: u32,
    regen_health: u32,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Crewman {
    name: Extra,
    roles: Vec<Role>,
}

/// Driving-wheel bounds along the chassis and the divisor between them.
#[derive(Clone, Copy, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Tracks {
    front: f64,
    rear: f64,
    bulk_factor: f64,
}

/// Module and crew data of one selected vehicle.
#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Internals {
    devices: BTreeMap<Extra, Health>,
    crew: Vec<Crewman>,
    fire_chance: f64,
    minimum_fire_damage: f64,
    tracks: Tracks,
    pub zones: Vec<Zone>,
}

impl Internals {
    pub fn validate(&self) -> Result<(), &'static str> {
        let known = |extra: Extra| {
            if extra.is_crew() {
                self.crew.iter().any(|man| man.name == extra)
            } else {
                self.devices.contains_key(&extra)
            }
        };
        let sound = self.devices.len() == DEVICES.len()
            && self.devices.iter().all(|(extra, health)| {
                !extra.is_crew()
                    && health.regen_health > 0
                    && health.regen_health <= health.max_health
            })
            && !self.crew.is_empty()
            && self.crew.iter().all(|man| man.name.is_crew())
            && (0. ..=1.).contains(&self.fire_chance)
            && self.minimum_fire_damage.is_finite()
            && self.tracks.front.is_finite()
            && self.tracks.rear <= self.tracks.front
            && self.tracks.bulk_factor.is_finite()
            && self.tracks.bulk_factor > 0.
            && self.zones.iter().all(|zone| known(zone.extra));
        sound.then_some(()).ok_or("invalid vehicle internals")?;
        self.zones.iter().try_for_each(Zone::validate)
    }
}

/// One armour or interior contact in the source's shared distance order.
#[derive(Clone, Copy, Debug)]
pub struct Contact {
    pub distance: f64,
    /// A plate with thickness which takes vehicle damage.
    pub plate: bool,
    pub exposed: Option<Exposed>,
    /// Longitudinal chassis coordinate of a track contact.
    pub along: Option<f64>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Reach {
    /// A solid shell which got through.
    Through,
    /// A solid shell stopped by the first plate.
    Stopped,
    /// A burst; its contacts are already limited to its own reach.
    Blast,
}

/// Rolls of one strike. The audit replays recorded ones.
pub trait Rolls {
    /// Uniform in 0..1.
    fn uniform(&mut self) -> f64;
    /// Bell-shaped shell damage factor of the armour channel.
    fn shell_roll(&mut self) -> f64;
}

impl Rolls for Random {
    fn uniform(&mut self) -> f64 {
        Random::uniform(self)
    }

    fn shell_roll(&mut self) -> f64 {
        Random::shell_roll(self)
    }
}

#[derive(Clone, Copy, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Condition {
    Normal,
    Critical,
    Destroyed,
}

/// One visible transition. Hidden module damage has none.
#[derive(Clone, Copy, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Change {
    Device {
        name: Extra,
        old_state: Condition,
        state: Condition,
    },
    Crew {
        name: Extra,
    },
    Fire {
        burning: bool,
    },
    AmmoRack,
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct Fire {
    burned_us: u64,
}

/// Changing module, crew and fire state of one vehicle.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct State {
    /// Health of every device which has been hit.
    devices: BTreeMap<Extra, f64>,
    destroyed: BTreeSet<Extra>,
    critical: BTreeSet<Extra>,
    crew_out: BTreeSet<Extra>,
    fire: Option<Fire>,
    ammo_rack: bool,
}

/// Performance factors which module and crew state change.
#[derive(Clone, Copy, Debug, PartialEq, Serialize)]
pub struct Factors {
    pub reload: f64,
    pub dispersion: f64,
    pub aiming_time: f64,
    pub turret_speed: f64,
    pub mobility: f64,
    pub vision: f64,
}

impl State {
    fn condition(&self, extra: Extra) -> Condition {
        if self.destroyed.contains(&extra) {
            Condition::Destroyed
        } else if self.critical.contains(&extra) {
            Condition::Critical
        } else {
            Condition::Normal
        }
    }

    pub fn is_destroyed(&self, extra: Extra) -> bool {
        self.destroyed.contains(&extra)
    }

    pub fn ammo_rack(&self) -> bool {
        self.ammo_rack
    }

    /// Transitions from an earlier state, in the source's order.
    pub fn changes_since(&self, before: &Self) -> Vec<Change> {
        let mut changes = Vec::new();
        for name in DEVICES {
            let (old_state, state) = (before.condition(name), self.condition(name));
            if old_state != state {
                changes.push(Change::Device {
                    name,
                    old_state,
                    state,
                });
            }
        }
        changes.extend(
            self.crew_out
                .difference(&before.crew_out)
                .map(|&name| Change::Crew { name }),
        );
        if self.fire.is_some() != before.fire.is_some() {
            changes.push(Change::Fire {
                burning: self.fire.is_some(),
            });
        }
        if self.ammo_rack && !before.ammo_rack {
            changes.push(Change::AmmoRack);
        }
        changes
    }

    /// Roll every device and crewman one shell or burst reached.
    pub fn strike(
        &mut self,
        data: &Internals,
        shell: &Shell,
        reach: Reach,
        mut contacts: Vec<Contact>,
        rolls: &mut impl Rolls,
    ) {
        let blast = reach == Reach::Blast;
        // One roll per damage channel serves the whole strike.
        let device_roll =
            shell.devices * (1. - DEVICE_SPREAD + 2. * DEVICE_SPREAD * rolls.uniform());
        let mut armor_roll = None;
        contacts.sort_by(|a, b| a.distance.total_cmp(&b.distance));
        let mut plates = contacts.iter().filter(|c| c.plate).map(|c| c.distance);
        // A stopped shell reaches only what is in front of its plate. One which
        // got through is spent after the far wall.
        let limit = match reach {
            Reach::Blast => f64::INFINITY,
            Reach::Stopped => plates.next().unwrap_or(1e9),
            Reach::Through => plates.nth(1).unwrap_or(f64::INFINITY),
        };
        let mut rolled = BTreeSet::new();
        for contact in contacts {
            let Some(exposed) = contact.exposed else {
                continue;
            };
            let name = exposed.extra;
            if contact.distance > limit || !rolled.insert(name) {
                continue;
            }
            if rolls.uniform() >= exposed.chances[usize::from(blast)].min(1.) {
                continue;
            }
            if name.is_crew() {
                self.crew_out.insert(name);
                continue;
            }
            let Some(&Health { max_health, .. }) = data.devices.get(&name) else {
                continue;
            };
            let loss = match contact.along {
                Some(along) if name.is_track() && !blast => {
                    let base = if exposed.channel == 0 {
                        shell.damage * *armor_roll.get_or_insert_with(|| rolls.shell_roll())
                    } else {
                        device_roll
                    };
                    if along >= data.tracks.front || along <= data.tracks.rear {
                        base
                    } else {
                        base * (1. / data.tracks.bulk_factor)
                    }
                }
                _ => device_roll,
            };
            let maximum = f64::from(max_health);
            let before = self.devices.get(&name).copied().unwrap_or(maximum);
            let after = (before - loss).max(0.);
            self.devices.insert(name, after);
            if after <= 0. {
                self.destroyed.insert(name);
                self.critical.remove(&name);
            } else if after <= maximum * CRITICAL_FRACTION && !self.destroyed.contains(&name) {
                self.critical.insert(name);
            }
            if name == Extra::AmmoBay && after <= 0. {
                self.ammo_rack = true;
                break;
            }
            let ignites = after < before
                && self.fire.is_none()
                && match name {
                    Extra::FuelTank => after <= 0.,
                    Extra::Engine => {
                        device_roll >= data.minimum_fire_damage
                            && data.fire_chance > 0.
                            && rolls.uniform() < data.fire_chance
                    }
                    _ => false,
                };
            if ignites {
                self.fire = Some(Fire { burned_us: 0 });
            }
        }
    }

    /// Burn for one interval and return the vehicle damage of its full seconds.
    pub fn burn(&mut self, data: &Internals, elapsed_us: u64, max_health: u32) -> u32 {
        let Some(fire) = &mut self.fire else {
            return 0;
        };
        let before = fire.burned_us;
        fire.burned_us = (before + elapsed_us).min(FIRE_US);
        let seconds = (fire.burned_us / SECOND_US - before / SECOND_US) as u32;
        if fire.burned_us == FIRE_US {
            self.extinguish(data);
        }
        seconds * ((f64::from(max_health) * FIRE_DAMAGE_FRACTION) as u32).max(1)
    }

    /// The source returns a burnt fuel tank to its working level with the fire.
    fn extinguish(&mut self, data: &Internals) {
        self.fire = None;
        let name = Extra::FuelTank;
        let level = data.devices.get(&name).map(|h| f64::from(h.regen_health));
        if let (Some(level), Some(health)) = (level, self.devices.get_mut(&name)) {
            if *health < level {
                *health = level;
                self.destroyed.remove(&name);
                self.critical.insert(name);
            }
        }
    }

    /// The crew returns destroyed devices to a working but damaged level.
    pub fn repair(&mut self, data: &Internals, elapsed_us: u64) {
        let seconds = elapsed_us as f64 / 1e6;
        for name in self.destroyed.clone() {
            if name == Extra::FuelTank && self.fire.is_some() {
                continue;
            }
            let (Some(level), Some(health)) =
                (data.devices.get(&name), self.devices.get_mut(&name))
            else {
                continue;
            };
            let level = f64::from(level.regen_health);
            *health = (*health + level / repair_seconds(name) * seconds).min(level);
            if *health >= level {
                self.destroyed.remove(&name);
                self.critical.insert(name);
            }
        }
    }

    /// A dead vehicle has nothing left to work, burn or repair.
    pub fn die(&mut self, data: &Internals) {
        self.fire = None;
        self.critical.clear();
        self.destroyed = DEVICES.into();
        self.devices = DEVICES.map(|name| (name, 0.)).into();
        self.crew_out = data.crew.iter().map(|man| man.name).collect();
    }

    fn role_out(&self, data: &Internals, role: Role) -> bool {
        data.crew
            .iter()
            .any(|man| self.crew_out.contains(&man.name) && man.roles.contains(&role))
    }

    pub fn factors(&self, data: &Internals) -> Factors {
        let out = |role, factor| {
            if self.role_out(data, role) {
                factor
            } else {
                1.
            }
        };
        let slower = |role| out(role, FIT / ROLE_OUT) * out(Role::Commander, FIT / COMMANDER_OUT);
        let weaker = |role| out(role, ROLE_OUT / FIT) * out(Role::Commander, COMMANDER_OUT / FIT);
        let module = |name, critical, destroyed| match self.condition(name) {
            Condition::Normal => 1.,
            Condition::Critical => critical,
            Condition::Destroyed => destroyed,
        };
        let aiming = slower(Role::Gunner) * module(Extra::Gun, 1. / DAMAGED, 1.);
        Factors {
            reload: slower(Role::Loader) * module(Extra::AmmoBay, 1. / DAMAGED, 1.),
            dispersion: aiming,
            aiming_time: aiming,
            turret_speed: weaker(Role::Gunner) * module(Extra::TurretRotator, DAMAGED, 0.),
            mobility: weaker(Role::Driver) * module(Extra::Engine, DAMAGED, 0.),
            vision: (out(Role::Commander, ROLE_OUT / FIT)
                * out(Role::Radioman, ROLE_OUT / FIT)
                * module(Extra::SurveyingDevice, DAMAGED, DESTROYED))
            .clamp(MINIMUM_VISION, 1.),
        }
    }

    pub fn snapshot(&self, data: &Internals) -> Value {
        // The client shows no repair bar for the fuel tank.
        let repairs: BTreeMap<_, _> = self
            .destroyed
            .iter()
            .filter(|&&name| name != Extra::FuelTank)
            .filter_map(|&name| {
                let level = f64::from(data.devices.get(&name)?.regen_health);
                let progress = self.devices.get(&name)? / level;
                Some((
                    name,
                    [progress, repair_seconds(name) * (1. - progress).max(0.)],
                ))
            })
            .collect();
        json!({"destroyed":self.destroyed,"critical":self.critical,"crew_out":self.crew_out,
            "burning":self.fire.is_some(),"repairs":repairs,"factors":self.factors(data)})
    }

    /// Device health as (name, value) pairs for the source comparison.
    pub fn device_health(&self) -> &BTreeMap<Extra, f64> {
        &self.devices
    }
}

fn repair_seconds(name: Extra) -> f64 {
    if name.is_track() {
        TRACK_REPAIR_SECONDS
    } else {
        DEVICE_REPAIR_SECONDS
    }
}

#[cfg(test)]
impl State {
    pub(crate) fn broken(devices: &[Extra]) -> Self {
        Self {
            destroyed: devices.iter().copied().collect(),
            devices: devices.iter().map(|&name| (name, 0.)).collect(),
            ..Self::default()
        }
    }
}
