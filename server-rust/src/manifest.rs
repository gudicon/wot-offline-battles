//! Who fights in one battle: a list of vehicles with their exported profiles.
use crate::{
    battle::{Entry, MAX_VEHICLES},
    gunnery::Skill,
    navigation::Graph,
    opponent::{Advance, Orders},
    shot_geometry::Pose,
    tank, target,
};
use serde::Deserialize;
use std::{
    collections::BTreeMap,
    error::Error,
    fs::File,
    path::{Path, PathBuf},
};

const FORMAT: &str = "wot-development-battle-v1";
/// A hull put on uneven ground settles from this height.
const LIFT: f64 = 0.1;

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct Manifest {
    format: String,
    vehicles: Vec<Vehicle>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct Vehicle {
    /// Files of the same vehicle, relative to the manifest.
    profile: PathBuf,
    target: PathBuf,
    team: u8,
    #[serde(default)]
    name: String,
    /// A place for a player instead of a crew.
    #[serde(default)]
    player: bool,
    /// How good the crew is, from 0 to 1; absent: a regular one.
    #[serde(default)]
    rating: Option<f64>,
    /// A vehicle without a crew.
    #[serde(default)]
    parked: bool,
    /// Absent: the next free place of the team's line-up.
    #[serde(default)]
    pose: Option<Pose>,
    /// Absent: the team gives the crew a lane.
    #[serde(default)]
    orders: Option<Orders>,
}

type Roster = Result<Vec<Entry>, Box<dyn Error>>;

fn profile(path: &Path) -> Result<tank::Definition, Box<dyn Error>> {
    Ok(tank::Definition::read(File::open(path)?)?)
}

fn armour(path: &Path) -> Result<target::Definition, Box<dyn Error>> {
    Ok(target::Definition::read(File::open(path)?)?)
}

/// One player's tank, alone or against one target.
pub fn duel(own: &Path, target: Option<&Path>) -> Roster {
    let own = profile(own)?;
    let player = |team, vehicle| -> Result<Entry, Box<dyn Error>> {
        Ok(Entry {
            team,
            name: String::new(),
            template: own.build()?,
            vehicle,
            orders: None,
            skill: Skill::default(),
            player: true,
        })
    };
    let Some(path) = target else {
        return Ok(vec![player(1, None)?]);
    };
    let definition = armour(path)?;
    let orders = definition.orders.clone();
    // The player drives the tank which the target's crew fights.
    let team = match &orders {
        Some(Orders::Advance(advance)) if advance.team == 1 => 1,
        _ => 2,
    };
    let vehicle = definition.build()?;
    let template = own.clone().placed(vehicle.pose())?.build()?;
    Ok(vec![
        player(3 - team, Some(vehicle.twin(1, 0)))?,
        Entry {
            team,
            name: String::new(),
            template,
            vehicle: Some(vehicle),
            orders,
            skill: Skill::default(),
            player: false,
        },
    ])
}

/// Every vehicle of a battle; without a pose it takes its team's line-up.
pub fn battle(path: &Path, graph: Option<&Graph>) -> Roster {
    let manifest: Manifest = serde_json::from_reader(File::open(path)?)?;
    if manifest.format != FORMAT || manifest.vehicles.len() > MAX_VEHICLES {
        return Err("unsupported battle manifest".into());
    }
    let folder = path.parent().unwrap_or(Path::new(""));
    let mut profiles = BTreeMap::new();
    let mut armours = BTreeMap::new();
    let mut places = [0, 0];
    let mut roster = Vec::new();
    for vehicle in manifest.vehicles {
        if !(1..=2).contains(&vehicle.team) {
            return Err("a battle has the teams 1 and 2".into());
        }
        if vehicle.player && (vehicle.parked || vehicle.orders.is_some()) {
            return Err("a player's vehicle takes no orders".into());
        }
        let path = folder.join(&vehicle.profile);
        if !profiles.contains_key(&path) {
            profiles.insert(path.clone(), profile(&path)?);
        }
        let body = profiles[&path].clone();
        let path = folder.join(&vehicle.target);
        if !armours.contains_key(&path) {
            armours.insert(path.clone(), armour(&path)?);
        }
        let mut definition = armours[&path].clone();
        definition.pose = match vehicle.pose {
            Some(pose) => pose,
            None => {
                let place = &mut places[usize::from(vehicle.team - 1)];
                let formation = graph.and_then(|graph| graph.formation(vehicle.team));
                let formation = formation.unwrap_or_default();
                let (mut position, yaw) = *formation
                    .get(*place)
                    .ok_or("the map has no free place for a vehicle without a pose")?;
                *place += 1;
                position.0[1] += LIFT;
                Pose {
                    position,
                    yaw,
                    pitch: 0.,
                    roll: 0.,
                    turret_yaw: 0.,
                    gun_pitch: 0.,
                }
            }
        };
        definition.orders = None;
        let hull = definition.build()?;
        let advance = Orders::Advance(Advance {
            team: vehicle.team,
            lane: None,
        });
        roster.push(Entry {
            team: vehicle.team,
            name: vehicle.name,
            template: body.placed(hull.pose())?.build()?,
            vehicle: Some(hull),
            orders: (!vehicle.player && !vehicle.parked).then(|| vehicle.orders.unwrap_or(advance)),
            skill: vehicle.rating.map_or_else(Skill::default, Skill::of),
            player: vehicle.player,
        });
    }
    Ok(roster)
}
