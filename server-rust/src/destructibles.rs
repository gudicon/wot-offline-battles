//! Destructible map objects: which ones exist, what breaks them, what is broken.
//!
//! The crush gate is #1513 `Vehicle._isDestructibleMayBeBroken`; tree contact,
//! the reachable-speed rule and shell traversal follow the working
//! destructibles_sensor.py. A breaking object never slows the vehicle, as in
//! that source. Objects without an exported identity stay solid.
use crate::{
    assets::MapIdentity,
    collision::CollisionScene,
    geometry::Vec3,
    spotting::{FallParameters, Trunk},
};
use serde::{Deserialize, Serialize};
use std::{
    collections::{BTreeSet, HashMap},
    io::{self, Read},
};

const FORMAT: &str = "wot-destructibles-v2";
const MAX_BYTES: u64 = 16 << 20;
/// Joules to destructible health in the stock gate.
const KINETIC_FACTOR: f64 = 0.00015;
const CELL_METRES: f64 = 8.;
/// `_vehicle_contact_box` margin around the hull.
const CONTACT_MARGIN: f64 = 0.075;
/// `_SOLID_CONTACT_RADIUS_1513` around a tree's origin.
const TREE_RADIUS: f64 = 0.5;

#[derive(Clone, Copy, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Kind {
    Fragile,
    Module,
    Falling,
    Tree,
}

/// An oriented box: centre and three half axes.
#[derive(Clone, Copy, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct OrientedBox {
    pub center: Vec3,
    pub half_axes: [Vec3; 3],
}

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct Item {
    kind: Kind,
    chunk_id: u32,
    item_index: u32,
    material_kind: Option<u32>,
    health: i64,
    mass_correction: f64,
    position: Vec3,
    instances: Vec<u32>,
    boxes: Vec<OrientedBox>,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct Tree {
    chunk_id: u32,
    item_index: u32,
    position: Vec3,
    /// World images of the local axes; they include the placed scale.
    axes: [Vec3; 3],
    fall: FallParameters,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct Asset {
    format: String,
    map_identity: MapIdentity,
    items: Vec<Item>,
    trees: Vec<Tree>,
    unit_vehicle_mass_kg: f64,
    shell_through_health: i64,
    shell_piercing_loss: f64,
}

/// One destruction in stock terms, for every client to present.
#[derive(Clone, Debug, Serialize)]
pub struct Broken {
    pub kind: Kind,
    pub chunk_id: u32,
    pub item_index: u32,
    pub material_kind: Option<u32>,
    pub position: Vec3,
    pub fall_yaw: f64,
    pub speed: f64,
    pub shot: bool,
}

/// A moving hull just before one physical step.
#[derive(Clone, Copy, Debug)]
pub struct Hull {
    pub shape: OrientedBox,
    /// World displacement of the coming step.
    pub travel: Vec3,
    pub mass_kg: f64,
    pub speed: f64,
    /// Speed reachable with the held controls, and the side they push toward.
    pub drive: Option<Drive>,
}

#[derive(Clone, Copy, Debug)]
pub struct Drive {
    pub speed: f64,
    /// None while turning: every side of the hull pushes.
    pub direction: Option<Vec3>,
}

pub struct Destructibles {
    identity: MapIdentity,
    items: Vec<Item>,
    trees: Vec<Tree>,
    unit_mass: f64,
    shell_through_health: i64,
    pub shell_piercing_loss: f64,
    cells: HashMap<[i32; 2], Vec<usize>>,
    tree_cells: HashMap<[i32; 2], Vec<usize>>,
    by_instance: HashMap<u32, usize>,
    broken: BTreeSet<usize>,
    felled: BTreeSet<usize>,
    /// Every destruction of this round, in order.
    events: Vec<Broken>,
    published: usize,
}

/// `_boxes_intersect`: a box swept along `travel` is a four-generator zonotope,
/// so the separating axes are the cross products of every generator pair.
fn touches(a: &OrientedBox, travel: Vec3, b: &OrientedBox) -> bool {
    let half = travel * 0.5;
    let delta = b.center - (a.center + half);
    let [ax, ay, az] = a.half_axes;
    let [bx, by, bz] = b.half_axes;
    let generators = [ax, ay, az, half, bx, by, bz];
    (0..generators.len()).all(|first| {
        (first + 1..generators.len()).all(|second| {
            let axis = generators[first].cross(generators[second]);
            let length = axis.length();
            let reach: f64 = generators.iter().map(|half| half.dot(axis).abs()).sum();
            length <= 1e-8 || delta.dot(axis).abs() <= reach + 1e-7 * length
        })
    })
}

/// Where a segment enters a box, as a fraction of its length.
fn entry(start: Vec3, end: Vec3, body: &OrientedBox) -> Option<f64> {
    let [x, y, z] = body.half_axes;
    let faces = [y.cross(z), z.cross(x), x.cross(y)];
    let (mut near, mut far) = (0_f64, 1_f64);
    for (face, half) in faces.into_iter().zip(body.half_axes) {
        let scale = face.dot(half);
        let from = (start - body.center).dot(face) / scale;
        let delta = (end - start).dot(face) / scale;
        if delta.abs() <= 1e-12 {
            if from.abs() > 1. {
                return None;
            }
            continue;
        }
        let [first, second] = [(-1. - from) / delta, (1. - from) / delta];
        near = near.max(first.min(second));
        far = far.min(first.max(second));
    }
    (near <= far).then_some(near)
}

fn cells(low: [f64; 2], high: [f64; 2]) -> impl Iterator<Item = [i32; 2]> {
    let cell = |value: f64| (value / CELL_METRES).floor() as i32;
    (cell(low[0])..=cell(high[0]))
        .flat_map(move |x| (cell(low[1])..=cell(high[1])).map(move |z| [x, z]))
}

/// Horizontal X/Z bounds of a box.
fn footprint(body: &OrientedBox) -> [[f64; 2]; 2] {
    let half = [0, 2].map(|axis| {
        body.half_axes
            .iter()
            .map(|half| half.0[axis].abs())
            .sum::<f64>()
    });
    let center = [body.center.0[0], body.center.0[2]];
    [
        [center[0] - half[0], center[1] - half[1]],
        [center[0] + half[0], center[1] + half[1]],
    ]
}

impl Hull {
    fn expanded(&self) -> OrientedBox {
        OrientedBox {
            center: self.shape.center,
            half_axes: self
                .shape
                .half_axes
                .map(|half| half * (1. + CONTACT_MARGIN / half.length())),
        }
    }

    /// Whether the swept rectangle comes within the tree radius of a point.
    fn reaches(&self, tree: Vec3) -> bool {
        let steps = (self.travel.length() / TREE_RADIUS).ceil().max(1.) as u32;
        (0..=steps).any(|step| {
            let moved = self.travel * (f64::from(step) / f64::from(steps));
            let offset = tree - (self.shape.center + moved);
            let outside = [0, 2].map(|axis| {
                let half = self.shape.half_axes[axis];
                let half = Vec3([half.0[0], 0., half.0[2]]);
                let length = half.length().max(f64::MIN_POSITIVE);
                (offset.dot(half).abs() / length - length).max(0.)
            });
            outside[0].hypot(outside[1]) <= TREE_RADIUS
        })
    }
}

impl Destructibles {
    pub fn read(source: impl Read) -> io::Result<Self> {
        let mut bytes = Vec::new();
        source.take(MAX_BYTES + 1).read_to_end(&mut bytes)?;
        if bytes.len() as u64 > MAX_BYTES {
            return Err(io::Error::other("destructibles exceed the resource limit"));
        }
        let asset = serde_json::from_slice(&bytes).map_err(io::Error::other)?;
        Self::new(asset).map_err(io::Error::other)
    }

    fn new(asset: Asset) -> Result<Self, String> {
        if asset.format != FORMAT {
            return Err("unsupported destructible format".into());
        }
        asset.map_identity.validate()?;
        let constants = [asset.unit_vehicle_mass_kg, asset.shell_piercing_loss];
        if constants.iter().any(|value| !value.is_finite())
            || asset.unit_vehicle_mass_kg <= 0.
            || asset.shell_piercing_loss < 0.
        {
            return Err("invalid destructible constants".into());
        }
        let mut wires = BTreeSet::new();
        let (mut by_instance, mut item_cells) = (HashMap::new(), HashMap::<_, Vec<_>>::new());
        for (index, item) in asset.items.iter().enumerate() {
            let sound = item.position.finite()
                && item.mass_correction.is_finite()
                && item.kind != Kind::Tree
                && (item.kind == Kind::Module) == item.material_kind.is_some()
                && !item.boxes.is_empty()
                && item.boxes.iter().all(|body| {
                    body.center.finite()
                        && body
                            .half_axes
                            .iter()
                            .all(|half| half.finite() && half.length() > 0.)
                });
            if !sound || !wires.insert((item.chunk_id, item.item_index, item.material_kind)) {
                return Err(format!("invalid destructible item {index}"));
            }
            for &instance in &item.instances {
                if by_instance.insert(instance, index).is_some() {
                    return Err(format!("shared destructible instance {instance}"));
                }
            }
            for body in &item.boxes {
                let [low, high] = footprint(body);
                for cell in cells(low, high) {
                    let entries = item_cells.entry(cell).or_default();
                    if entries.last() != Some(&index) {
                        entries.push(index);
                    }
                }
            }
        }
        let mut tree_cells = HashMap::<_, Vec<_>>::new();
        for (index, tree) in asset.trees.iter().enumerate() {
            let placed = tree.position.finite()
                && tree.axes.iter().all(|axis| axis.finite())
                && tree.axes[1].length() > 0.
                && tree.fall.sound();
            if !placed || !wires.insert((tree.chunk_id, tree.item_index, None)) {
                return Err(format!("invalid destructible tree {index}"));
            }
            let point = [tree.position.0[0], tree.position.0[2]];
            for cell in cells(point, point) {
                tree_cells.entry(cell).or_default().push(index);
            }
        }
        Ok(Self {
            identity: asset.map_identity,
            items: asset.items,
            trees: asset.trees,
            unit_mass: asset.unit_vehicle_mass_kg,
            shell_through_health: asset.shell_through_health,
            shell_piercing_loss: asset.shell_piercing_loss,
            cells: item_cells,
            tree_cells,
            by_instance,
            broken: BTreeSet::new(),
            felled: BTreeSet::new(),
            events: Vec::new(),
            published: 0,
        })
    }

    pub fn identity(&self) -> &MapIdentity {
        &self.identity
    }

    /// Whether this kinetic energy breaks one item.
    fn yields(&self, item: &Item, mass_kg: f64, speed: f64) -> bool {
        let mut damage = 0.5 * mass_kg * speed * speed * KINETIC_FACTOR;
        if item.kind != Kind::Module {
            damage *= (mass_kg / self.unit_mass).powf(item.mass_correction);
        }
        (item.health as f64) < damage
    }

    fn crushed(&self, hull: &Hull) -> (Vec<usize>, Vec<usize>) {
        let shape = hull.expanded();
        let [mut low, mut high] = footprint(&shape);
        for (slot, axis) in [0, 2].into_iter().enumerate() {
            let travel = hull.travel.0[axis];
            low[slot] += travel.min(0.) - TREE_RADIUS;
            high[slot] += travel.max(0.) + TREE_RADIUS;
        }
        let (mut items, mut trees) = (BTreeSet::new(), BTreeSet::new());
        for cell in cells(low, high) {
            for &index in self.cells.get(&cell).into_iter().flatten() {
                let item = &self.items[index];
                if self.broken.contains(&index) || items.contains(&index) {
                    continue;
                }
                let touched = |body: &&OrientedBox| touches(&shape, hull.travel, body);
                let Some(body) = item.boxes.iter().find(touched) else {
                    continue;
                };
                // From rest a tank can push through what its reachable speed
                // would break. The source allows that for everything but poles.
                let pushed = hull.drive.is_some_and(|drive| {
                    item.kind != Kind::Falling
                        && drive.direction.is_none_or(|direction| {
                            (body.center - hull.shape.center).dot(direction) > 0.
                        })
                        && self.yields(item, hull.mass_kg, drive.speed)
                });
                if pushed || self.yields(item, hull.mass_kg, hull.speed) {
                    items.insert(index);
                }
            }
            for &index in self.tree_cells.get(&cell).into_iter().flatten() {
                if !self.felled.contains(&index) && hull.reaches(self.trees[index].position) {
                    trees.insert(index);
                }
            }
        }
        (items.into_iter().collect(), trees.into_iter().collect())
    }

    fn record(&mut self, index: usize, fall_yaw: f64, speed: f64, shot: bool) {
        self.broken.insert(index);
        let item = &self.items[index];
        self.events.push(Broken {
            kind: item.kind,
            chunk_id: item.chunk_id,
            item_index: item.item_index,
            material_kind: item.material_kind,
            position: item.position,
            fall_yaw,
            speed,
            shot,
        });
    }
}

/// What a shell does after reaching an intact destructible.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Obstacle {
    /// The object is gone and the shell flies on with this much less piercing.
    Passed { piercing_loss: f64 },
    /// The object is gone, but it ended the flight.
    Stopped,
}

impl CollisionScene {
    pub fn with_destructibles(mut self, value: Destructibles) -> Result<Self, &'static str> {
        if self.world().identity() != Some(value.identity()) {
            return Err("collision/destructible map identities disagree");
        }
        let present = self.world().instances();
        if value.by_instance.keys().any(|id| !present.contains(id)) {
            return Err("destructibles name geometry missing from the collision export");
        }
        self.destructibles = Some(value);
        Ok(self)
    }

    pub fn destructibles(&self) -> Option<&Destructibles> {
        self.destructibles.as_ref()
    }

    /// Break whatever this hull drives through in the coming step.
    pub fn crush(&mut self, hull: &Hull) {
        let Some(state) = &mut self.destructibles else {
            return;
        };
        let (items, trees) = state.crushed(hull);
        if items.is_empty() && trees.is_empty() {
            return;
        }
        let [x, _, z] = if hull.travel.length() > 1e-8 {
            hull.travel.0
        } else {
            hull.shape.half_axes[2].0
        };
        let fall_yaw = x.atan2(z);
        for index in items {
            state.record(index, fall_yaw, hull.speed, false);
            self.world.replace(&state.items[index].instances);
        }
        let mut dropped = Vec::new();
        for index in trees {
            state.felled.insert(index);
            let tree = &state.trees[index];
            state.events.push(Broken {
                kind: Kind::Tree,
                chunk_id: tree.chunk_id,
                item_index: tree.item_index,
                material_kind: None,
                position: tree.position,
                fall_yaw,
                speed: hull.speed,
                shot: false,
            });
            let trunk = Trunk {
                position: tree.position,
                axes: tree.axes,
                fall: tree.fall,
            };
            dropped.push(((tree.chunk_id, tree.item_index), trunk));
        }
        for (wire, trunk) in dropped {
            self.drop_crown(wire, trunk, fall_yaw, hull.speed);
        }
    }

    /// The intact object whose authored face a shell has hit.
    pub fn object_of(&self, instance: u32) -> Option<usize> {
        let state = self.destructibles.as_ref()?;
        let index = *state.by_instance.get(&instance)?;
        (!state.broken.contains(&index)).then_some(index)
    }

    /// The first intact object on a segment. Most fences let native shell
    /// rays through, so the working adapter tests their reviewed boxes.
    pub fn first_object(&self, start: Vec3, end: Vec3) -> Option<(f64, usize)> {
        let state = self.destructibles.as_ref()?;
        let bounds =
            |pick: fn(f64, f64) -> f64| [0, 2].map(|axis| pick(start.0[axis], end.0[axis]));
        cells(bounds(f64::min), bounds(f64::max))
            .filter_map(|cell| state.cells.get(&cell))
            .flatten()
            .filter(|index| !state.broken.contains(index))
            .flat_map(|&index| {
                let boxes = &state.items[index].boxes;
                boxes
                    .iter()
                    .filter_map(move |body| Some((entry(start, end, body)?, index)))
            })
            .min_by(|a, b| a.partial_cmp(b).unwrap())
    }

    /// Break the object a shell has reached.
    pub fn shoot(&mut self, index: usize, fall_yaw: f64, piercing: bool) -> Option<Obstacle> {
        let state = self.destructibles.as_mut()?;
        // The source's nominal fall speed for a shot.
        state.record(index, fall_yaw, 12., true);
        let item = &state.items[index];
        self.world.replace(&item.instances);
        Some(if piercing && item.health <= state.shell_through_health {
            Obstacle::Passed {
                piercing_loss: state.shell_piercing_loss,
            }
        } else {
            Obstacle::Stopped
        })
    }

    /// Everything broken this round, for a client which joins late.
    pub fn broken(&self) -> &[Broken] {
        self.destructibles
            .as_ref()
            .map_or(&[], |state| &state.events)
    }

    /// Destructions since the previous call.
    pub fn newly_broken(&mut self) -> &[Broken] {
        let Some(state) = &mut self.destructibles else {
            return &[];
        };
        let from = std::mem::replace(&mut state.published, state.events.len());
        &state.events[from..]
    }

    /// A new round starts with an intact map.
    pub fn restore(&mut self) {
        self.world.restore();
        if let Some(state) = &mut self.destructibles {
            state.broken.clear();
            state.felled.clear();
            state.events.clear();
            state.published = 0;
        }
        if let Some(foliage) = &mut self.foliage {
            foliage.restore();
        }
    }
}

#[cfg(test)]
#[path = "destructibles_tests.rs"]
mod tests;
