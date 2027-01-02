//! Path search over the baked navigation graphs and following of one path.
//!
//! A port of ai/navigation.py for its prebaked graph and a single crew. The
//! source spreads searches over render frames and shares them between Bots;
//! here one search completes in place, so its pending states do not exist.
//! Wreck edges and moving-vehicle avoidance are not joined.
use crate::{driver::ARRIVAL_RADIUS, geometry::Vec3};
use serde::Deserialize;
use std::{
    cmp::{Ordering, Reverse},
    collections::{BTreeMap, BinaryHeap, HashMap, HashSet},
    f64::consts::SQRT_2,
    io::{self, Read},
};

pub const DEEP_WATER: u8 = 1;
const EDGE: u8 = 2;
pub const SHALLOW: u8 = 4;
/// Wet part of the baked edge erosion; `with_shore_hazards` derives it.
const SHORE: u8 = 8;
/// Never entered, even where erosion removed the routing cell.
pub const MOTION_HAZARDS: u8 = DEEP_WATER | SHORE;
const NEIGHBOURS: [(i32, i32, f64); 8] = [
    (-1, -1, SQRT_2),
    (0, -1, 1.),
    (1, -1, SQRT_2),
    (-1, 0, 1.),
    (1, 0, 1.),
    (-1, 1, SQRT_2),
    (0, 1, 1.),
    (1, 1, SQRT_2),
];
const SHALLOW_PENALTY: f64 = 4.;
const CLEARANCE_WEIGHT: f64 = 0.2;
const HEURISTIC_WEIGHT: f64 = 1.7;
const MAX_EXPANSIONS: usize = 4096;
const BLOCKED_SECONDS: f64 = 1.;
const BLOCKED_VERDICTS: u32 = 4;
const BLOCKED_EDGE_TTL: f64 = 12.;
const STALL_SECONDS: f64 = 12.;
const STALL_PROGRESS: f64 = 0.2;
const TARGET_CHANGE: f64 = 2.;
const ESCAPE_TTL: f64 = 4.;
const FAILED_PATH_SECONDS: f64 = 8.;
/// BAKED_MOTION_LOOKAHEAD_SECONDS and the direct approach of _navigation_target.
const LOOKAHEAD_SECONDS: f64 = 1.5;
pub const DIRECT_METRES: f64 = 15.;
/// How far beside the middle of a capture circle its crew may stand.
const CAPTURE_STAND_CELLS: i32 = 4;
/// driver.FIRST_CANDIDATE_OFFSET.
const ESCAPE_OFFSET: f64 = 0.42;

pub type Cell = (i32, i32);
/// An undirected graph edge with its smaller cell first.
pub type Edge = (Cell, Cell);
pub type Edges = HashSet<Edge>;

fn edge(a: Cell, b: Cell) -> Edge {
    if a < b { (a, b) } else { (b, a) }
}

pub fn distance(a: Vec3, b: Vec3) -> f64 {
    let (dx, dz) = (a.0[0] - b.0[0], a.0[2] - b.0[2]);
    (dx * dx + dz * dz).sqrt()
}

#[derive(Deserialize)]
struct Bake {
    max_grade: f64,
    vehicle_half_width: f64,
    edge_clearance_radii: Vec<f64>,
}

/// One authored lane. The third waypoint number is a baker flag.
#[derive(Deserialize)]
struct Lane {
    id: String,
    /// X, Z and the source's strongpoint mark, which one crew does not use.
    waypoints: Vec<(f64, f64, bool)>,
    #[serde(default)]
    capacity: usize,
    #[serde(default)]
    risk: f64,
    #[serde(default)]
    role_weights: BTreeMap<String, f64>,
    #[serde(default)]
    class_weights: Option<BTreeMap<String, f64>>,
}

/// Fields of navgraphs/<map>.json which a crew needs.
#[derive(Deserialize)]
struct Asset {
    format: String,
    version: u32,
    game_version: String,
    map: String,
    width: i32,
    height: i32,
    cell_size: f64,
    origin: [f64; 2],
    bounds: [f64; 4],
    bake: Bake,
    heights_mm: Vec<Option<i32>>,
    links: Vec<u8>,
    hazards: Vec<u8>,
    routes: BTreeMap<String, Vec<Lane>>,
    /// Middles of the capture circles of teams 1 and 2, X and Z.
    #[serde(default)]
    objective_bases: Option<[[f64; 2]; 2]>,
    /// Line-up of both teams: X, Y, Z and yaw of each place.
    #[serde(default)]
    spawn_formations: BTreeMap<String, Vec<[f64; 4]>>,
}

pub struct Graph {
    asset: Asset,
}

/// A* frontier entry in the source's (priority, insertion) order.
struct Entry {
    priority: f64,
    sequence: u64,
    cell: Cell,
    cost: f64,
}

impl PartialEq for Entry {
    fn eq(&self, other: &Self) -> bool {
        self.cmp(other) == Ordering::Equal
    }
}
impl Eq for Entry {}
impl PartialOrd for Entry {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}
impl Ord for Entry {
    fn cmp(&self, other: &Self) -> Ordering {
        self.priority
            .total_cmp(&other.priority)
            .then(self.sequence.cmp(&other.sequence))
    }
}

/// Cells of a grid line, both ends included.
fn line(start: Cell, end: Cell) -> Vec<Cell> {
    let (mut x, mut z) = start;
    let (dx, dz) = ((end.0 - x).abs(), (end.1 - z).abs());
    let step = (
        if x < end.0 { 1 } else { -1 },
        if z < end.1 { 1 } else { -1 },
    );
    let mut error = dx - dz;
    let mut cells = vec![start];
    while (x, z) != end {
        let doubled = error * 2;
        if doubled > -dz {
            error -= dz;
            x += step.0;
        }
        if doubled < dx {
            error += dx;
            z += step.1;
        }
        cells.push((x, z));
    }
    cells
}

/// A climb right after a bend needs the bend as its square approach.
fn keeps_climb_approach(path: &[Vec3]) -> bool {
    path.windows(3).all(|points| {
        let [before, pivot, after] = points else {
            unreachable!()
        };
        let (inward, outward) = (*pivot - *before, *after - *pivot);
        let run = outward.0[0].hypot(outward.0[2]);
        if run <= 0.1 || outward.0[1] / run <= 0.1 || inward.0[0].abs() + inward.0[2].abs() <= 0.1 {
            return true;
        }
        let turn = outward.0[0].atan2(outward.0[2]) - inward.0[0].atan2(inward.0[2]);
        crate::gunnery::wrap(turn).abs() <= 0.3
    })
}

impl Graph {
    pub fn read(source: impl Read) -> io::Result<Self> {
        let mut bytes = Vec::new();
        source.take(16_777_217).read_to_end(&mut bytes)?;
        if bytes.len() > 16_777_216 {
            return Err(io::Error::other("navigation graph exceeds resource limit"));
        }
        let asset = serde_json::from_slice(&bytes).map_err(io::Error::other)?;
        Self::build(asset).map_err(io::Error::other)
    }

    fn build(mut asset: Asset) -> Result<Self, String> {
        let count = i64::from(asset.width) * i64::from(asset.height);
        let bases = asset.objective_bases.iter().flatten().flatten();
        let numbers = asset.origin.iter().chain(&asset.bounds).chain(bases);
        let waypoints = asset.routes.values().flatten().flat_map(|lane| {
            let used = lane.waypoints.iter().flat_map(|point| [&point.0, &point.1]);
            used.chain((lane.waypoints.len() < 2).then_some(&f64::NAN))
        });
        if asset.format != "offline-lan-0922-navgraph"
            || asset.version != 2
            || crate::CLIENT_BUILD.strip_prefix("wot-") != Some(&asset.game_version)
            || asset.width <= 0
            || asset.height <= 0
            || count > 4_194_304
            || [
                asset.heights_mm.len(),
                asset.links.len(),
                asset.hazards.len(),
            ]
            .iter()
            .any(|&length| length as i64 != count)
            || !asset.cell_size.is_finite()
            || asset.cell_size < 1.
            || !numbers.chain(waypoints).all(|value| value.is_finite())
            || !asset.bake.max_grade.is_finite()
        {
            return Err("invalid navigation graph".into());
        }
        // The source trusts a corridor only when its bake is this wide.
        let widest = asset
            .bake
            .edge_clearance_radii
            .iter()
            .copied()
            .fold(0., f64::max);
        if asset.bake.vehicle_half_width < 2.15 || widest < 3. {
            return Err("navigation graph was baked without vehicle clearance".into());
        }
        let radius = (widest / asset.cell_size).ceil() as i32;
        let shore: Vec<usize> = (0..asset.hazards.len())
            .filter(|&index| asset.hazards[index] & EDGE != 0)
            .filter(|&index| {
                let (row, column) = (index as i32 / asset.width, index as i32 % asset.width);
                ((row - radius).max(0)..(row + radius + 1).min(asset.height)).any(|z| {
                    ((column - radius).max(0)..(column + radius + 1).min(asset.width)).any(|x| {
                        asset.hazards[(z * asset.width + x) as usize] & (DEEP_WATER | SHALLOW) != 0
                    })
                })
            })
            .collect();
        for hazard in &mut asset.hazards {
            *hazard &= !SHORE;
        }
        for index in shore {
            asset.hazards[index] |= SHORE;
        }
        Ok(Self { asset })
    }

    pub fn map(&self) -> &str {
        &self.asset.map
    }

    /// Gates of one lane from its team's base, on the baked ground.
    pub fn lane(&self, team: u8, id: &str) -> Option<Vec<Vec3>> {
        let lanes = self.asset.routes.get(&team.to_string())?;
        let lane = lanes.iter().find(|lane| lane.id == id)?;
        let place = |&(x, z, _): &(f64, f64, bool)| {
            let point = Vec3([x, 0., z]);
            Vec3([x, self.ground(point).unwrap_or(0.), z])
        };
        Some(lane.waypoints.iter().map(place).collect())
    }

    /// Every lane of one team as its squad weighs it.
    pub fn lanes(&self, team: u8) -> Vec<crate::squad::Lane> {
        let lanes = self.asset.routes.get(&team.to_string());
        lanes
            .into_iter()
            .flatten()
            .map(|lane| crate::squad::Lane {
                id: lane.id.clone(),
                gates: lane.waypoints.iter().map(|&(x, z, _)| [x, z]).collect(),
                capacity: lane.capacity,
                risk: lane.risk,
                roles: lane.role_weights.clone(),
                classes: lane.class_weights.clone(),
            })
            .collect()
    }

    /// Position and yaw of each place in one team's line-up.
    pub fn formation(&self, team: u8) -> Option<Vec<(Vec3, f64)>> {
        let places = self.asset.spawn_formations.get(&team.to_string())?;
        let places = places.iter();
        Some(
            places
                .map(|&[x, y, z, yaw]| (Vec3([x, y, z]), yaw))
                .collect(),
        )
    }

    /// The middles of the capture circles of teams 1 and 2, on the baked ground.
    pub fn objectives(&self) -> Option<[Vec3; 2]> {
        let place = |[x, z]: [f64; 2]| {
            let ground = self.ground(Vec3([x, 0., z]));
            Vec3([x, ground.unwrap_or(0.), z])
        };
        self.asset.objective_bases.map(|bases| bases.map(place))
    }

    /// Where a vehicle can stand nearest to the middle of each capture circle.
    /// The middle itself is often a flagpole without drivable ground.
    pub fn capture_stands(&self) -> Option<[Vec3; 2]> {
        let stand = |middle: Vec3| {
            let cell = self.nearest(self.cell_for(middle), CAPTURE_STAND_CELLS)?;
            Some(self.point_for(cell, self.height(cell)?))
        };
        let [first, second] = self.objectives()?;
        stand(first).zip(stand(second)).map(Into::into)
    }

    /// The middle of the points where the lanes of one team start.
    pub fn base(&self, team: u8) -> Option<Vec3> {
        let lanes = self.asset.routes.get(&team.to_string())?;
        let starts = lanes.iter().filter_map(|lane| lane.waypoints.first());
        let (sum, count) = starts.fold((Vec3::default(), 0.), |(sum, count), &(x, z, _)| {
            (sum + Vec3([x, 0., z]), count + 1.)
        });
        (count > 0.).then(|| sum * (1. / count))
    }

    /// Left, bottom, right and top of the arena.
    pub fn bounds(&self) -> [f64; 4] {
        self.asset.bounds
    }

    pub fn cell_size(&self) -> f64 {
        self.asset.cell_size
    }

    pub fn cell_for(&self, point: Vec3) -> Cell {
        let axis = |value: f64, origin: f64| {
            ((value - origin) / self.asset.cell_size + 0.5).floor() as i32
        };
        (
            axis(point.0[0], self.asset.origin[0]),
            axis(point.0[2], self.asset.origin[1]),
        )
    }

    fn point_for(&self, cell: Cell, height: f64) -> Vec3 {
        let [x, z] = self.asset.origin;
        let size = self.asset.cell_size;
        Vec3([
            x + f64::from(cell.0) * size,
            height,
            z + f64::from(cell.1) * size,
        ])
    }

    fn slot(&self, (x, z): Cell) -> Option<usize> {
        ((0..self.asset.width).contains(&x) && (0..self.asset.height).contains(&z))
            .then_some((z * self.asset.width + x) as usize)
    }

    /// A cell which belongs to the routing graph.
    fn index(&self, cell: Cell) -> Option<usize> {
        self.slot(cell)
            .filter(|&index| self.asset.heights_mm[index].is_some())
    }

    fn height(&self, cell: Cell) -> Option<f64> {
        let height = self.asset.heights_mm[self.slot(cell)?]?;
        Some(f64::from(height) / 1000.)
    }

    fn inside(&self, point: Vec3) -> bool {
        let [left, bottom, right, top] = self.asset.bounds;
        (left..=right).contains(&point.0[0]) && (bottom..=top).contains(&point.0[2])
    }

    pub fn ground(&self, point: Vec3) -> Option<f64> {
        self.inside(point)
            .then(|| self.height(self.cell_for(point)))
            .flatten()
    }

    /// Whether this very pose stands on the routing graph.
    pub fn supports(&self, point: Vec3) -> bool {
        self.index(self.cell_for(point)).is_some()
    }

    fn nearest(&self, cell: Cell, radius: i32) -> Option<Cell> {
        if self.index(cell).is_some() {
            return Some(cell);
        }
        for ring in 1..=radius {
            let mut best: Option<(i32, Cell)> = None;
            for z in cell.1 - ring..=cell.1 + ring {
                for x in cell.0 - ring..=cell.0 + ring {
                    let (dx, dz) = (x - cell.0, z - cell.1);
                    if dx.abs().max(dz.abs()) != ring || self.index((x, z)).is_none() {
                        continue;
                    }
                    let distance = dx * dx + dz * dz;
                    if best.is_none_or(|(known, _)| distance < known) {
                        best = Some((distance, (x, z)));
                    }
                }
            }
            if let Some((_, cell)) = best {
                return Some(cell);
            }
        }
        None
    }

    /// Whether one chassis rectangle stands on the routing graph.
    pub fn hull_fits(&self, point: Vec3, yaw: f64, [half_length, half_width]: [f64; 2]) -> bool {
        let (sine, cosine) = yaw.sin_cos();
        [-half_length, 0., half_length].iter().all(|along| {
            [-half_width, 0., half_width].iter().all(|across| {
                self.supports(Vec3([
                    point.0[0] + sine * along + cosine * across,
                    0.,
                    point.0[2] + cosine * along - sine * across,
                ]))
            })
        })
    }

    fn edges(&self, start: Vec3, end: Vec3) -> Vec<Edge> {
        line(self.cell_for(start), self.cell_for(end))
            .windows(2)
            .map(|pair| edge(pair[0], pair[1]))
            .collect()
    }

    fn crosses(&self, start: Vec3, end: Vec3, edges: &Edges) -> bool {
        !edges.is_empty() && self.edges(start, end).iter().any(|key| edges.contains(key))
    }

    fn path_crosses(&self, path: &[Vec3], edges: &Edges) -> bool {
        path.windows(2)
            .any(|pair| self.crosses(pair[0], pair[1], edges))
    }

    /// Routing cells of a straight segment; empty outside the graph.
    fn cells(&self, start: Vec3, end: Vec3) -> Vec<Cell> {
        let end = self.cell_for(end);
        match self.nearest(self.cell_for(start), 2) {
            Some(start) if self.index(end).is_some() => line(start, end),
            _ => Vec::new(),
        }
    }

    fn edge_height(&self, cell: Cell, next: Cell) -> Option<f64> {
        let index = self.index(cell)?;
        let step = (next.0 - cell.0, next.1 - cell.1);
        let direction = NEIGHBOURS.iter().position(|&(x, z, _)| (x, z) == step)?;
        (self.asset.links[index] & (1 << direction) != 0)
            .then(|| self.height(next))
            .flatten()
    }

    /// Linked all the way, and the hazards of every entered cell.
    fn corridor(&self, start: Vec3, end: Vec3) -> (bool, Option<u8>) {
        let cells = self.cells(start, end);
        if cells.is_empty() {
            return (false, None);
        }
        let (mut clear, mut hazards) = (true, 0);
        for pair in cells.windows(2) {
            let Some(index) = self.index(pair[1]) else {
                return (false, None);
            };
            hazards |= self.asset.hazards[index];
            clear = clear && self.edge_height(pair[0], pair[1]).is_some();
        }
        (clear, Some(hazards))
    }

    pub fn segment_clear(&self, start: Vec3, end: Vec3) -> bool {
        self.inside(end) && (distance(start, end) < 0.25 || self.corridor(start, end).0)
    }

    /// The occupied start cell is exempt, so a tank can leave a ford.
    fn hazardous(&self, start: Vec3, end: Vec3, mask: u8) -> bool {
        self.corridor(start, end)
            .1
            .is_none_or(|hazards| hazards & mask != 0)
    }

    /// The same for cells which erosion removed from the routing graph.
    pub fn motion_hazard(&self, start: Vec3, end: Vec3, mask: u8) -> bool {
        let cells = line(self.cell_for(start), self.cell_for(end));
        self.slot(cells[0]).is_none()
            || cells[1..].iter().any(|&cell| {
                self.slot(cell)
                    .is_none_or(|index| self.asset.hazards[index] & mask != 0)
            })
    }

    pub fn wades(&self, point: Vec3) -> bool {
        self.slot(self.cell_for(point))
            .is_some_and(|index| self.asset.hazards[index] & SHALLOW != 0)
    }

    /// Shallow cells a segment enters, or None off the graph.
    fn fords(&self, start: Vec3, end: Vec3) -> Option<Vec<Cell>> {
        self.index(self.cell_for(start))?;
        let cells = self.cells(start, end);
        if cells.is_empty() {
            return None;
        }
        let mut fords = Vec::new();
        for &cell in &cells[1..] {
            if self.asset.hazards[self.index(cell)?] & SHALLOW != 0 {
                fords.push(cell);
            }
        }
        Some(fords)
    }

    fn dry(&self, start: Vec3, end: Vec3) -> bool {
        !self.hazardous(start, end, SHALLOW) && self.segment_clear(start, end)
    }

    fn missing_links(&self, cell: Cell) -> u32 {
        8 - self
            .index(cell)
            .map_or(0, |index| self.asset.links[index].count_ones())
    }

    fn exposure(&self, path: &[Vec3]) -> Option<f64> {
        let mut cells: Vec<Cell> = Vec::new();
        for pair in path.windows(2) {
            let segment = self.cells(pair[0], pair[1]);
            let repeated = usize::from(cells.last() == Some(segment.first()?));
            cells.extend(&segment[repeated..]);
        }
        let missing: u32 = cells.iter().map(|&cell| self.missing_links(cell)).sum();
        Some(f64::from(missing) / cells.len() as f64)
    }

    /// Never smooth a centred path back onto a corridor edge.
    fn keeps_clearance(&self, path: &[Vec3]) -> bool {
        if path.len() < 3 {
            return true;
        }
        match (
            self.exposure(path),
            self.exposure(&[path[0], path[path.len() - 1]]),
        ) {
            (Some(original), Some(shortcut)) => shortcut <= original + 0.25,
            _ => false,
        }
    }

    fn penalty(&self, cell: Cell, clearance: bool) -> f64 {
        let size = self.asset.cell_size;
        let mut penalty = if clearance {
            f64::from(self.missing_links(cell)) * size * CLEARANCE_WEIGHT
        } else {
            0.
        };
        if self
            .index(cell)
            .is_some_and(|index| self.asset.hazards[index] & SHALLOW != 0)
        {
            penalty += size * SHALLOW_PENALTY;
        }
        penalty
    }

    /// One short linked detour, or None when standing is the only safe action.
    fn detour(
        &self,
        current: Vec3,
        goal: Vec3,
        side: f64,
        edges: &Edges,
        minimum: f64,
    ) -> Option<Vec3> {
        let delta = goal - current;
        if delta.0[0].abs() + delta.0[2].abs() < 0.1 {
            return None;
        }
        let desired = delta.0[0].atan2(delta.0[2]);
        let mut best: Option<([f64; 2], Vec3)> = None;
        for reach in [0.78, 0.52].map(|part| self.asset.cell_size * part) {
            for offset in [0., 0.45, -0.45, 0.85, -0.85, 1.3, -1.3, 1.75, -1.75] {
                let offset: f64 = offset * side;
                if offset.abs() < minimum {
                    continue;
                }
                let (sine, cosine) = (desired + offset).sin_cos();
                let mut candidate = current + Vec3([sine * reach, -current.0[1], cosine * reach]);
                let Some(height) = self.ground(candidate) else {
                    continue;
                };
                candidate.0[1] = height;
                if !self.dry(current, candidate) || self.crosses(current, candidate, edges) {
                    continue;
                }
                let score = distance(candidate, goal)
                    + offset.abs() * 3.5
                    + self.penalty(self.cell_for(candidate), false) * 2.;
                let rank = [score, offset.abs()];
                if best.is_none_or(|(known, _)| rank < known) {
                    best = Some((rank, candidate));
                }
            }
        }
        best.map(|(_, candidate)| candidate)
    }

    /// Weighted A* without the vetoed edges. Empty when nothing useful is
    /// reachable; a bounded search returns its safest progress.
    pub fn plan(&self, start: Vec3, goal: Vec3, clearance: bool, vetoed: &Edges) -> Vec<Vec3> {
        let (Some(start), Some(goal_cell)) = (
            self.nearest(self.cell_for(start), 3),
            self.nearest(self.cell_for(goal), 3),
        ) else {
            return Vec::new();
        };
        let away = |cell: Cell| {
            let (dx, dz) = (
                f64::from(cell.0 - goal_cell.0),
                f64::from(cell.1 - goal_cell.1),
            );
            (dx * dx + dz * dz).sqrt()
        };
        let size = self.asset.cell_size;
        let grade = self.asset.bake.max_grade.max(0.05);
        let mut frontier = BinaryHeap::from([Reverse(Entry {
            priority: 0.,
            sequence: 0,
            cell: start,
            cost: 0.,
        })]);
        let mut known: HashMap<Cell, (f64, Cell)> = HashMap::from([(start, (0., start))]);
        let (mut closest, mut closest_distance) = (start, away(start));
        let (mut sequence, mut expansions, mut reached) = (0, 0, None);
        while expansions < MAX_EXPANSIONS {
            let Some(Reverse(entry)) = frontier.pop() else {
                break;
            };
            let current = entry.cell;
            if entry.cost != known[&current].0 {
                continue;
            }
            expansions += 1;
            let remaining = away(current);
            if remaining < closest_distance {
                (closest, closest_distance) = (current, remaining);
            }
            if current == goal_cell {
                reached = Some(current);
                break;
            }
            let height = self.height(current).unwrap();
            for (dx, dz, length) in NEIGHBOURS {
                let next = (current.0 + dx, current.1 + dz);
                let Some(next_height) = self.edge_height(current, next) else {
                    continue;
                };
                if vetoed.contains(&edge(current, next)) {
                    continue;
                }
                let run = size * length;
                let rise = next_height - height;
                let ratio = rise.abs() / run.max(0.1) / grade;
                let mut slope = run * ratio * ratio * 6.;
                if rise < 0. {
                    slope *= 1.25;
                }
                let cost = entry.cost + run + slope + self.penalty(next, clearance);
                if known.get(&next).is_none_or(|&(known, _)| cost < known) {
                    known.insert(next, (cost, current));
                    sequence += 1;
                    frontier.push(Reverse(Entry {
                        priority: cost + away(next) * size * HEURISTIC_WEIGHT,
                        sequence,
                        cell: next,
                        cost,
                    }));
                }
            }
        }
        let reached = match reached {
            Some(cell) => cell,
            None if !vetoed.is_empty() && closest == start => return Vec::new(),
            None if closest_distance <= 3. => closest,
            None if !frontier.is_empty() && closest != start => closest,
            None => return Vec::new(),
        };
        let mut cells = vec![reached];
        while cells[cells.len() - 1] != start {
            cells.push(known[&cells[cells.len() - 1]].1);
        }
        let mut path: Vec<_> = cells
            .iter()
            .rev()
            .map(|&cell| self.point_for(cell, self.height(cell).unwrap()))
            .collect();
        let last = path[path.len() - 1];
        let goal = Vec3([goal.0[0], self.ground(goal).unwrap_or(last.0[1]), goal.0[2]]);
        if self.segment_clear(last, goal) && !self.crosses(last, goal, vetoed) {
            path.push(goal);
        }
        self.smooth(path, clearance, vetoed)
    }

    fn smooth(&self, path: Vec<Vec3>, clearance: bool, vetoed: &Edges) -> Vec<Vec3> {
        if path.len() < 3 {
            return path;
        }
        let mut result = vec![path[0]];
        let mut index = 0;
        while index < path.len() - 1 {
            let mut furthest = (index + 6).min(path.len() - 1);
            while furthest > index + 1 {
                let (piece, end) = (&path[index..=furthest], path[furthest]);
                if (!clearance || self.keeps_clearance(piece))
                    && keeps_climb_approach(piece)
                    && !self.crosses(path[index], end, vetoed)
                    && self.dry(path[index], end)
                {
                    break;
                }
                furthest -= 1;
            }
            result.push(path[furthest]);
            index = furthest;
        }
        result
    }
}

/// Identity of one movement request; a new one starts a new path.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Key {
    /// A leg between two gates of a lane, kept in the middle of its corridor.
    Route(usize),
    /// The way onto a lane from wherever the vehicle joined it.
    Join(usize),
    Local(&'static str),
}

pub struct Request {
    pub current: Vec3,
    pub goal: Vec3,
    pub key: Key,
    /// Where the vehicle joined its lane.
    pub anchor: Option<Vec3>,
    pub speed: f64,
    /// False while tactics hold the vehicle; a hold is not a stall.
    pub moving: bool,
}

/// Progress toward one issued target.
#[derive(Clone, Copy)]
struct Progress {
    at: f64,
    position: Vec3,
    target: Vec3,
    /// Path and point which issued the target.
    issued: (u64, usize),
}

struct Contact {
    edge: Edge,
    count: u32,
    first: f64,
    last: f64,
    origin: Vec3,
}

struct Direct {
    key: Key,
    target: Vec3,
    position: Vec3,
    at: f64,
    escape: Option<(Vec3, f64)>,
}

/// Path state of one crew.
pub struct Follower {
    side: f64,
    planned: Option<(Key, Vec3, f64)>,
    request: Option<(Key, Cell)>,
    path: Vec<Vec3>,
    /// Counts installed paths, so equal points of two paths stay distinct.
    serial: u64,
    index: usize,
    failed_until: f64,
    join_failed: Option<(Cell, f64)>,
    last_target: Option<Vec3>,
    /// A shallow target which the planner itself selected.
    ford: Option<Vec3>,
    last_position: Vec3,
    recovery: Option<Vec3>,
    blocked: HashMap<Edge, f64>,
    contact: Option<Contact>,
    contact_until: f64,
    stalled: Option<(Edge, f64)>,
    stall_replan: bool,
    escape: Option<(Vec3, f64)>,
    progress: Option<Progress>,
    direct: Option<Direct>,
}

impl Follower {
    /// `side` is the preferred detour side: 1 or -1.
    pub fn new(side: f64) -> Self {
        Self {
            side,
            planned: None,
            request: None,
            path: Vec::new(),
            serial: 0,
            index: 0,
            failed_until: 0.,
            join_failed: None,
            last_target: None,
            ford: None,
            last_position: Vec3::default(),
            recovery: None,
            blocked: HashMap::new(),
            contact: None,
            contact_until: 0.,
            stalled: None,
            stall_replan: false,
            escape: None,
            progress: None,
            direct: None,
        }
    }

    fn vetoed(&mut self, now: f64) -> Edges {
        self.blocked.retain(|_, until| now < *until);
        self.stalled = self.stalled.filter(|&(_, until)| now < until);
        let blocked = self.blocked.keys().copied();
        blocked.chain(self.stalled.map(|(edge, _)| edge)).collect()
    }

    fn install(&mut self, path: Vec<Vec3>) {
        self.path = path;
        self.serial += 1;
        self.index = 0;
    }

    fn reset_progress(&mut self, current: Vec3, target: Option<Vec3>, now: f64) {
        self.progress = target.map(|target| Progress {
            at: now,
            position: current,
            target,
            issued: (self.serial, self.index),
        });
    }

    fn finish_stall(&mut self) {
        (self.stalled, self.escape, self.recovery) = (None, None, None);
        self.stall_replan = false;
        self.install(Vec::new());
    }

    /// Progress along the issued target, not arbitrary motion.
    fn observe_progress(&mut self, graph: &Graph, request: &Request, now: f64) {
        let (current, target) = (request.current, self.last_target);
        if self.stall_replan && self.escape.is_none() && self.stalled.is_none() {
            self.finish_stall();
            return self.reset_progress(current, target, now);
        }
        let (Some(target), Some(progress)) = (target, self.progress) else {
            return self.reset_progress(current, target, now);
        };
        if distance(current, target) <= ARRIVAL_RADIUS
            || distance(current, request.goal) <= ARRIVAL_RADIUS
            || progress.issued != (self.serial, self.index)
            || distance(progress.target, target) > TARGET_CHANGE
        {
            return self.reset_progress(current, Some(target), now);
        }
        let gained = distance(progress.position, target) - distance(current, target);
        self.progress = Some(Progress { target, ..progress });
        if gained >= STALL_PROGRESS {
            if self.stall_replan {
                self.finish_stall();
            }
            self.reset_progress(current, Some(target), now);
        } else if now - progress.at >= STALL_SECONDS {
            self.start_stall(graph, current, target, now);
        }
    }

    fn start_stall(&mut self, graph: &Graph, current: Vec3, target: Vec3, now: f64) {
        let vetoed = self.vetoed(now);
        let escape = graph.detour(current, target, self.side, &vetoed, ESCAPE_OFFSET);
        let first = graph.edges(current, target).first().copied();
        if escape.is_none() && first.is_none() {
            return;
        }
        self.escape = escape.map(|point| (point, now + ESCAPE_TTL));
        if escape.is_none() {
            self.stalled = first.map(|edge| (edge, now + ESCAPE_TTL));
            self.recovery = Some(current);
        }
        self.stall_replan = true;
        self.ford = None;
        self.failed_until = 0.;
        self.install(Vec::new());
        self.reset_progress(current, Some(target), now);
    }

    fn escape(&mut self, graph: &Graph, current: Vec3, now: f64, vetoed: &Edges) -> Option<Vec3> {
        let (escape, until) = self.escape?;
        (now < until && usable(graph, current, escape, vetoed)).then_some(escape)
    }

    /// The point to steer at now: a short clear approach, else the path.
    pub fn target(&mut self, graph: &Graph, request: &Request, now: f64) -> Vec3 {
        let (current, goal) = (request.current, request.goal);
        if distance(current, goal) <= DIRECT_METRES
            && !graph.crosses(current, goal, &self.vetoed(now))
            && graph.dry(current, goal)
        {
            self.direct_target(graph, request, now)
        } else {
            self.next_target(graph, request, now)
        }
    }

    /// A bounded detour when a clear direct approach makes no progress.
    fn direct_target(&mut self, graph: &Graph, request: &Request, now: f64) -> Vec3 {
        let &Request {
            current, goal, key, ..
        } = request;
        let fresh = Direct {
            key,
            target: goal,
            position: current,
            at: now,
            escape: None,
        };
        let vetoed = self.vetoed(now);
        let Some(direct) = &mut self.direct else {
            self.direct = Some(fresh);
            return goal;
        };
        if let Some((escape, until)) = direct.escape {
            if direct.key == key
                && distance(direct.target, goal) <= TARGET_CHANGE
                && request.moving
                && now < until
                && usable(graph, current, escape, &vetoed)
            {
                return escape;
            }
            *direct = fresh;
            return goal;
        }
        let gained = distance(direct.position, direct.target) - distance(current, direct.target);
        if direct.key != key
            || distance(direct.target, goal) > TARGET_CHANGE
            || !request.moving
            || distance(current, goal) <= ARRIVAL_RADIUS
            || gained >= STALL_PROGRESS
        {
            *direct = fresh;
        } else if now - direct.at >= STALL_SECONDS {
            *direct = fresh;
            if let Some(escape) = graph.detour(current, goal, self.side, &vetoed, ESCAPE_OFFSET) {
                direct.escape = Some((escape, now + ESCAPE_TTL));
                return escape;
            }
        }
        goal
    }

    /// A repeated contact with the same edge vetoes it and replans.
    pub fn report_blocked(&mut self, graph: &Graph, current: Vec3, target: Vec3, now: f64) {
        if self.request.is_none()
            || distance(current, target) <= ARRIVAL_RADIUS
            || now < self.contact_until
        {
            return;
        }
        let Some(&edge) = graph.edges(current, target).first() else {
            return;
        };
        let near = (graph.cell_size() * 0.5).max(1.5);
        match &mut self.contact {
            Some(contact)
                if contact.edge == edge
                    && now - contact.last <= 0.5
                    && distance(current, contact.origin) <= near =>
            {
                contact.count += 1;
                contact.last = now;
            }
            contact => {
                *contact = Some(Contact {
                    edge,
                    count: 1,
                    first: now,
                    last: now,
                    origin: current,
                });
            }
        }
        if self.contact.as_ref().is_some_and(|contact| {
            contact.count >= BLOCKED_VERDICTS && now - contact.first >= BLOCKED_SECONDS
        }) {
            self.finish_stall();
            self.blocked.insert(edge, now + BLOCKED_EDGE_TTL);
            (self.contact, self.contact_until) = (None, now + 2.);
            (self.recovery, self.failed_until) = (Some(current), 0.);
            self.ford = None;
        }
    }

    fn select(&mut self, graph: &Graph, current: Vec3, target: Vec3) -> Vec3 {
        self.last_target = Some(target);
        self.ford = graph.hazardous(current, target, SHALLOW).then_some(target);
        target
    }

    /// Conclusive failure: a short detour, else intent the driver may probe.
    fn fallback(&mut self, graph: &Graph, request: &Request, vetoed: &Edges) -> Vec3 {
        let (current, goal) = (request.current, request.goal);
        self.ford = self.ford.filter(|&ford| {
            distance(current, ford) > ARRIVAL_RADIUS
                && !graph.crosses(current, ford, vetoed)
                && !graph.hazardous(current, ford, DEEP_WATER | EDGE)
                && graph.segment_clear(current, ford)
        });
        let target = graph
            .detour(current, goal, self.side, vetoed, 0.)
            .unwrap_or(if graph.crosses(current, goal, vetoed) {
                current
            } else {
                goal
            });
        self.last_target = Some(target);
        target
    }

    /// Consume a reached point only for the next edge the planner selected.
    fn next_clear(&self, graph: &Graph, current: Vec3, vetoed: &Edges) -> bool {
        let [point, target] = [self.index, self.index + 1].map(|index| self.path[index]);
        (distance(current, point) <= ARRIVAL_RADIUS
            || keeps_climb_approach(&[current, point, target]))
            && !graph.crosses(current, target, vetoed)
            && graph.segment_clear(current, target)
            && (!graph.hazardous(current, target, SHALLOW)
                || graph.hazardous(point, target, SHALLOW))
    }

    /// Whether the followed point is itself a planned ford.
    fn ford_clear(&self, graph: &Graph, current: Vec3, selected: bool) -> bool {
        if self.index == 0 {
            return false;
        }
        let [before, target] = [self.index - 1, self.index].map(|index| self.path[index]);
        (selected || keeps_climb_approach(&[current, before, target]))
            && graph.segment_clear(current, target)
            && graph.hazardous(before, target, SHALLOW)
    }

    fn look_ahead(
        &self,
        graph: &Graph,
        current: Vec3,
        horizon: f64,
        clearance: bool,
        vetoed: &Edges,
    ) -> usize {
        let horizon = horizon.max(graph.cell_size() * 2.);
        let mut ahead = self.index;
        for candidate in self.index + 1..self.path.len().min(self.index + 7) {
            let target = self.path[candidate];
            let mut live = vec![current];
            live.extend(&self.path[self.index..=candidate]);
            if (candidate > self.index + 1 && distance(current, target) > horizon)
                || (clearance && !graph.keeps_clearance(&self.path[self.index..=candidate]))
                || !keeps_climb_approach(&live)
                || graph.crosses(current, target, vetoed)
                || !graph.dry(current, target)
            {
                break;
            }
            ahead = candidate;
        }
        ahead
    }

    fn next_target(&mut self, graph: &Graph, request: &Request, now: f64) -> Vec3 {
        self.direct = None;
        let current = request.current;
        let mut goal = request.goal;
        match self.planned {
            // A moving goal keeps the present plan for a moment.
            Some((key, planned, at))
                if key == request.key
                    && distance(planned, goal) < graph.cell_size() * 2.
                    && now - at < 2. =>
            {
                goal = planned;
            }
            _ => self.planned = Some((request.key, goal, now)),
        }
        let request = &Request { goal, ..*request };
        let identity = (request.key, graph.cell_for(goal));
        if self.request != Some(identity) {
            self.finish_stall();
            self.request = Some(identity);
            (self.last_target, self.ford) = (None, None);
            (self.last_position, self.failed_until) = (current, 0.);
            self.join_failed = None;
            self.reset_progress(current, None, now);
        } else if request.moving {
            self.observe_progress(graph, request, now);
        } else {
            if self.stall_replan {
                self.finish_stall();
            }
            self.reset_progress(current, self.last_target, now);
        }
        let horizon = request.speed.abs() * LOOKAHEAD_SECONDS;
        let vetoed = self.vetoed(now);
        if self.escape.is_some() {
            if let Some(escape) = self.escape(graph, current, now, &vetoed) {
                (self.ford, self.last_target) = (None, Some(escape));
                return escape;
            }
            self.finish_stall();
            self.reset_progress(current, self.last_target, now);
        }
        if !self.stall_replan && distance(current, self.last_position) >= 2. {
            (self.last_position, self.recovery) = (current, None);
        }
        // Only shared lane legs stay centred, never a join or a recovery.
        let clearance = matches!(request.key, Key::Route(_));
        let mut kept = true;
        if self.path.is_empty() || graph.path_crosses(&self.path, &vetoed) {
            kept = false;
            let start = self.recovery.or(request.anchor).unwrap_or(current);
            let path = if now < self.failed_until {
                Vec::new()
            } else if !graph.crosses(start, goal, &vetoed) && graph.dry(start, goal) {
                vec![start, goal]
            } else {
                graph.plan(start, goal, clearance && self.recovery.is_none(), &vetoed)
            };
            if path.is_empty() {
                if now >= self.failed_until {
                    self.failed_until = now + FAILED_PATH_SECONDS;
                }
                self.install(path);
                if graph.dry(current, goal) && !graph.crosses(current, goal, &vetoed) {
                    return self.select(graph, current, goal);
                }
                return self.fallback(graph, request, &vetoed);
            }
            self.install(path);
            let away = |index: &usize| distance(current, self.path[*index]);
            self.index = (0..self.path.len())
                .min_by(|a, b| away(a).total_cmp(&away(b)))
                .unwrap();
        }
        let point = self.path[self.index];
        let selected = kept && self.last_target == Some(point) && self.ford == Some(point);
        if graph.crosses(current, point, &vetoed)
            || !graph.segment_clear(current, point)
            || (graph.hazardous(current, point, SHALLOW)
                && !self.ford_clear(graph, current, selected))
        {
            let cell = graph.cell_for(current);
            let path = match self.join_failed {
                Some((failed, until)) if failed == cell && now < until => Vec::new(),
                _ => graph.plan(current, goal, false, &vetoed),
            };
            if path.is_empty() {
                if self
                    .join_failed
                    .is_none_or(|(failed, until)| failed != cell || now >= until)
                {
                    self.join_failed = Some((cell, now + FAILED_PATH_SECONDS));
                }
                return self.fallback(graph, request, &vetoed);
            }
            self.install(path);
        }
        let reach = (graph.cell_size() * 0.55).clamp(1.5, 10.);
        while self.index + 1 < self.path.len()
            && distance(current, self.path[self.index]) < reach
            && self.next_clear(graph, current, &vetoed)
        {
            self.index += 1;
        }
        let centred = clearance && self.recovery.is_none();
        let mut ahead = self.look_ahead(graph, current, horizon, centred, &vetoed);
        if ahead == self.path.len() - 1
            && distance(current, self.path[ahead]) < reach
            && distance(self.path[ahead], goal) > reach
        {
            // The end of a partial path means planning on from here.
            let path = graph.plan(current, goal, clearance, &vetoed);
            if path.is_empty() {
                return self.fallback(graph, request, &vetoed);
            }
            self.install(path);
            if self.path.len() > 1 && self.next_clear(graph, current, &vetoed) {
                self.index = 1;
            }
            ahead = self.look_ahead(graph, current, horizon, clearance, &vetoed);
        } else if distance(current, self.path[ahead]) <= ARRIVAL_RADIUS
            && distance(current, goal) > 15.
        {
            return self.fallback(graph, request, &vetoed);
        }
        self.index = ahead;
        self.select(graph, current, self.path[ahead])
    }

    /// Admit a heading into shallow water only along the planned ford.
    pub fn admits_ford(&self, graph: &Graph, current: Vec3, yaw: f64) -> bool {
        let Some(target) = self.ford else {
            return false;
        };
        let delta = target - current;
        if delta.0[0].abs() + delta.0[2].abs() < 0.1
            || crate::gunnery::wrap(yaw - delta.0[0].atan2(delta.0[2])).abs() > ESCAPE_OFFSET + 0.03
        {
            return false;
        }
        let (sine, cosine) = yaw.sin_cos();
        let end = current + Vec3([sine, 0., cosine]) * graph.cell_size();
        let fatal = DEEP_WATER | EDGE;
        match (graph.fords(current, target), graph.fords(current, end)) {
            (Some(planned), Some(entered)) => {
                !planned.is_empty()
                    && !graph.hazardous(current, target, fatal)
                    && !graph.hazardous(current, end, fatal)
                    && entered.iter().all(|cell| planned.contains(cell))
            }
            _ => false,
        }
    }
}

fn usable(graph: &Graph, current: Vec3, escape: Vec3, vetoed: &Edges) -> bool {
    distance(current, escape) > ARRIVAL_RADIUS
        && !graph.crosses(current, escape, vetoed)
        && graph.dry(current, escape)
}

#[cfg(test)]
#[path = "navigation_tests.rs"]
pub(crate) mod tests;
