//! Module, crew, fire and interior-surface laws against the working adapter.
use serde::Deserialize;
use serde_json::{Value, json};
use std::collections::BTreeMap;
use wot_offline_server::{
    armor::Shell,
    critical::{Contact, Exposed, Extra, Internals, Reach, Rolls, State},
    equipment::{Equipment, Kit},
    geometry::Vec3,
    interior::Zone,
};

#[derive(Deserialize)]
struct Corpus {
    surfaces: Vec<Surface>,
    battles: Vec<Battle>,
}

#[derive(Deserialize)]
struct Surface {
    zone: Zone,
    rays: Vec<Ray>,
    cones: Vec<Cone>,
}

#[derive(Deserialize)]
struct Ray {
    start: Vec3,
    end: Vec3,
    entry: Option<f64>,
}

#[derive(Deserialize)]
struct Cone {
    apex: Vec3,
    axis: Vec3,
    depth: f64,
    entry: Option<f64>,
}

#[derive(Deserialize)]
struct Battle {
    internals: Internals,
    devices: f64,
    max_health: u32,
    kits: Vec<Kit>,
    crew: bool,
    steps: Vec<Step>,
}

#[derive(Deserialize)]
#[serde(untagged)]
enum Step {
    Strike {
        reach: String,
        contacts: Vec<Row>,
        uniforms: Vec<f64>,
        shells: Vec<f64>,
        equipment: Vec<Charge>,
        state: Expected,
    },
    Use {
        kit: u32,
        selected: Extra,
        used: bool,
        equipment: Vec<Charge>,
        state: Expected,
    },
    Time {
        elapsed_us: u64,
        damage: u32,
        equipment: Vec<Charge>,
        state: Expected,
    },
}

/// Remaining uses and cooldown.
type Charge = (Option<u32>, u64);

#[derive(Deserialize)]
struct Row {
    distance: f64,
    plate: bool,
    along: Option<f64>,
    exposed: Option<Exposed>,
}

#[derive(Deserialize)]
struct Expected {
    devices: BTreeMap<Extra, f64>,
    destroyed: Value,
    critical: Value,
    crew_out: Value,
    burning: bool,
    ammo_rack: bool,
    factors: [f64; 6],
}

struct Script {
    uniforms: std::vec::IntoIter<f64>,
    shells: std::vec::IntoIter<f64>,
}

impl Rolls for Script {
    fn uniform(&mut self) -> f64 {
        self.uniforms.next().expect("an extra uniform roll")
    }

    fn shell_roll(&mut self) -> f64 {
        self.shells.next().expect("an extra shell roll")
    }
}

fn corpus() -> Corpus {
    serde_json::from_str(include_str!("fixtures/critical-reference.json")).unwrap()
}

fn same(actual: Option<f64>, expected: Option<f64>) -> bool {
    match (actual, expected) {
        (None, None) => true,
        (Some(a), Some(b)) => (a - b).abs() < 1e-9,
        _ => false,
    }
}

#[test]
fn interior_rays_and_burst_cones_match_the_working_adapter() {
    let (mut reached, mut missed) = ([0; 2], [0; 2]);
    let mut count = |kind: usize, entry: Option<f64>| match entry {
        Some(_) => reached[kind] += 1,
        None => missed[kind] += 1,
    };
    for case in corpus().surfaces {
        case.zone.validate().unwrap();
        for ray in case.rays {
            let actual = case.zone.entry(ray.start, ray.end - ray.start);
            assert!(same(actual, ray.entry), "{actual:?} {:?}", ray.entry);
            count(0, actual);
        }
        for cone in case.cones {
            let actual = case.zone.cone_entry(cone.apex, cone.axis, cone.depth);
            assert!(same(actual, cone.entry), "{actual:?} {:?}", cone.entry);
            count(1, actual);
        }
    }
    assert!(reached.iter().chain(&missed).all(|&cases| cases > 50));
}

fn check(state: &State, internals: &Internals, expected: &Expected) {
    let actual = state.snapshot(internals, 1., 0.);
    assert_eq!(actual["destroyed"], expected.destroyed);
    assert_eq!(actual["critical"], expected.critical);
    assert_eq!(actual["crew_out"], expected.crew_out);
    assert_eq!(actual["burning"], expected.burning);
    assert_eq!(state.ammo_rack(), expected.ammo_rack);
    let health = state.device_health();
    assert!(health.keys().eq(expected.devices.keys()));
    for (name, value) in health {
        assert!((value - expected.devices[name]).abs() < 1e-6, "{name:?}");
    }
    let f = state.factors(internals, 0.);
    let factors = [
        f.reload,
        f.dispersion,
        f.aiming_time,
        f.turret_speed,
        f.mobility,
        f.vision,
    ];
    for (actual, expected) in factors.into_iter().zip(expected.factors) {
        assert!((actual - expected).abs() < 1e-9, "{factors:?}");
    }
}

fn charges(equipment: &Equipment, expected: &[Charge]) {
    let status = json!(equipment.status());
    let actual: Vec<_> = status.as_array().unwrap().iter().collect();
    assert_eq!(actual.len(), expected.len());
    for (row, (uses, cooldown)) in actual.into_iter().zip(expected) {
        assert_eq!(row["uses"], json!(uses));
        assert_eq!(row["cooldown_us"], *cooldown);
    }
}

/// The gunner's 0.03 is added to the chance itself, before the kit's protection.
#[test]
fn a_sniper_adds_to_the_chance_of_every_module() {
    let battle = corpus().battles.into_iter().next().unwrap();
    let (mut hits, name) = ([0; 2], Extra::Radio);
    for (index, device_chance) in [0., 0.03].into_iter().enumerate() {
        let mut shell: Shell = serde_json::from_value(json!({"kind":"ARMOR_PIERCING",
            "caliber":76.,"damage":110.,"devices":500.,"piercing":[80.,60.]}))
        .unwrap();
        shell.device_chance = device_chance;
        for draw in 0..100 {
            let mut script = Draws(vec![0.5, f64::from(draw) / 100.].into_iter());
            let mut state = State::default();
            let contact = Contact {
                distance: 1.,
                plate: false,
                exposed: Some(Exposed {
                    extra: name,
                    channel: 1,
                    chances: [0.45, 0.45],
                }),
                along: None,
            };
            state.strike(
                &battle.internals,
                &shell,
                Reach::Through,
                vec![contact],
                Default::default(),
                &mut script,
            );
            hits[index] += usize::from(state.is_destroyed(name));
        }
    }
    assert_eq!(hits, [45, 48]);
}

struct Draws(std::vec::IntoIter<f64>);

impl Rolls for Draws {
    fn uniform(&mut self) -> f64 {
        self.0.next().unwrap()
    }

    fn shell_roll(&mut self) -> f64 {
        panic!("no armour damage here")
    }
}

#[test]
fn strikes_fire_repairs_and_consumables_match_the_working_adapter() {
    let (mut fires, mut racks, mut losses) = (0, 0, 0);
    let (mut commanded, mut refused, mut automatic) = (0, 0, 0);
    for battle in corpus().battles {
        let data = battle.internals;
        data.validate().unwrap();
        let shell: Shell = serde_json::from_value(json!({"kind":"ARMOR_PIERCING",
            "caliber":76.,"damage":110.,"devices":battle.devices,"piercing":[80.,60.]}))
        .unwrap();
        let mut state = State::default();
        let mut equipment = Equipment::new(&battle.kits).unwrap();
        for step in battle.steps {
            match step {
                Step::Time {
                    elapsed_us,
                    damage,
                    equipment: ledger,
                    state: expected,
                } => {
                    let before = json!(equipment.status());
                    equipment.advance(elapsed_us);
                    equipment.poll(&mut state, &mut Default::default(), &data, battle.crew);
                    let after = json!(equipment.status());
                    for (old, new) in before
                        .as_array()
                        .unwrap()
                        .iter()
                        .zip(after.as_array().unwrap())
                    {
                        automatic += usize::from(old["uses"] != new["uses"]);
                    }
                    charges(&equipment, &ledger);
                    assert_eq!(state.burn(&data, elapsed_us, battle.max_health), damage);
                    state.repair(&data, elapsed_us, equipment.passives().repair);
                    fires += usize::from(damage > 0);
                    check(&state, &data, &expected);
                }
                Step::Use {
                    kit,
                    selected,
                    used,
                    equipment: ledger,
                    state: expected,
                } => {
                    let result = equipment.activate(
                        kit,
                        Some(selected),
                        &mut state,
                        &mut Default::default(),
                        &data,
                    );
                    assert_eq!(result.is_ok(), used, "{result:?}");
                    commanded += usize::from(used);
                    refused += usize::from(!used);
                    charges(&equipment, &ledger);
                    check(&state, &data, &expected);
                }
                Step::Strike {
                    reach,
                    contacts,
                    uniforms,
                    shells,
                    equipment: ledger,
                    state: expected,
                } => {
                    let contacts = contacts
                        .into_iter()
                        .map(|row| Contact {
                            distance: row.distance,
                            plate: row.plate,
                            exposed: row.exposed,
                            along: row.along,
                        })
                        .collect();
                    let mut script = Script {
                        uniforms: uniforms.into_iter(),
                        shells: shells.into_iter(),
                    };
                    let reach = match reach.as_str() {
                        "through" => Reach::Through,
                        "stopped" => Reach::Stopped,
                        _ => Reach::Blast,
                    };
                    let passives = equipment.passives();
                    state.strike(&data, &shell, reach, contacts, passives, &mut script);
                    charges(&equipment, &ledger);
                    assert!(script.uniforms.next().is_none() && script.shells.next().is_none());
                    racks += usize::from(state.ammo_rack());
                    losses += usize::from(!expected.crew_out.as_array().unwrap().is_empty());
                    check(&state, &data, &expected);
                }
            }
        }
    }
    assert!(
        fires > 20 && racks > 2 && losses > 50,
        "{fires} {racks} {losses}"
    );
    assert!(
        commanded > 25 && refused > 100 && automatic > 15,
        "{commanded} {refused} {automatic}"
    );
}
