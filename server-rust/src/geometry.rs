//! Two-sided segment queries over explicit collision triangles, accelerated by a BVH.
//! This is geometry, not a claim of parity with BigWorld's collision masks/materials.
use crate::assets::MapIdentity;
use serde::{Deserialize, Serialize};
use std::io::{self, Read};
use std::ops::{Add, Mul, Sub};

const MAX_TRIANGLES: usize = 10_000_000;
const LEAF_SIZE: usize = 8;

#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(transparent)]
pub struct Vec3(pub [f64; 3]);

impl Vec3 {
    pub fn finite(self) -> bool {
        self.0.iter().all(|v| v.is_finite())
    }

    pub fn dot(self, other: Self) -> f64 {
        (0..3).map(|i| self.0[i] * other.0[i]).sum()
    }

    pub fn cross(self, other: Self) -> Self {
        let [x, y, z] = self.0;
        let [a, b, c] = other.0;
        Self([y * c - z * b, z * a - x * c, x * b - y * a])
    }

    pub fn length(self) -> f64 {
        self.dot(self).sqrt()
    }
}

impl Add for Vec3 {
    type Output = Self;
    fn add(self, rhs: Self) -> Self {
        Self(std::array::from_fn(|i| self.0[i] + rhs.0[i]))
    }
}

impl Sub for Vec3 {
    type Output = Self;
    fn sub(self, rhs: Self) -> Self {
        Self(std::array::from_fn(|i| self.0[i] - rhs.0[i]))
    }
}

impl Mul<f64> for Vec3 {
    type Output = Self;
    fn mul(self, rhs: f64) -> Self {
        Self(self.0.map(|v| v * rhs))
    }
}

#[derive(Clone, Copy, Debug)]
pub struct Triangle {
    pub vertices: [Vec3; 3],
    pub instance_id: u32,
    /// Native BSP flags: material kind in the high byte, collision bits below.
    pub material_flags: u32,
}

#[derive(Clone, Copy, Debug, Serialize)]
pub struct Hit {
    pub fraction: f64,
    pub position: Vec3,
    /// Unit geometric normal facing the query origin.
    pub normal: Vec3,
    pub triangle_id: usize,
    pub instance_id: u32,
    pub material_flags: u32,
}

#[derive(Clone, Copy, Debug)]
pub(crate) struct Bounds {
    min: Vec3,
    max: Vec3,
}

impl Bounds {
    pub(crate) fn empty() -> Self {
        Self {
            min: Vec3([f64::INFINITY; 3]),
            max: Vec3([f64::NEG_INFINITY; 3]),
        }
    }

    pub(crate) fn include(&mut self, point: Vec3) {
        for axis in 0..3 {
            self.min.0[axis] = self.min.0[axis].min(point.0[axis]);
            self.max.0[axis] = self.max.0[axis].max(point.0[axis]);
        }
    }

    pub(crate) fn entry(self, origin: Vec3, direction: Vec3, limit: f64) -> Option<f64> {
        let mut lo: f64 = 0.0;
        let mut hi = limit;
        for axis in 0..3 {
            let velocity = direction.0[axis];
            let start = origin.0[axis];
            if velocity == 0.0 {
                if start < self.min.0[axis] || start > self.max.0[axis] {
                    return None;
                }
                continue;
            }
            let first = (self.min.0[axis] - start) / velocity;
            let last = (self.max.0[axis] - start) / velocity;
            lo = lo.max(first.min(last));
            hi = hi.min(first.max(last));
            if lo > hi {
                return None;
            }
        }
        Some(lo)
    }

    /// Lower and upper edge along one axis.
    pub(crate) fn range(self, axis: usize) -> [f64; 2] {
        [self.min.0[axis], self.max.0[axis]]
    }

    fn overlaps(self, other: Self) -> bool {
        (0..3).all(|i| self.min.0[i] <= other.max.0[i] && other.min.0[i] <= self.max.0[i])
    }
}

struct Node {
    bounds: Bounds,
    contents: Contents,
}

enum Contents {
    Leaf(std::ops::Range<usize>),
    Branch(usize, usize),
}

/// Marks an instance's rubble: present only once the instance is broken.
pub const BROKEN_INSTANCE: u32 = 1 << 31;

pub struct World {
    identity: Option<MapIdentity>,
    /// Broken instances, indexed by id; empty while the map is intact.
    broken: Vec<bool>,
    triangles: Vec<Triangle>,
    order: Vec<usize>,
    nodes: Vec<Node>,
}

impl World {
    pub fn new(triangles: Vec<Triangle>) -> Result<Self, String> {
        if triangles.len() > MAX_TRIANGLES {
            return Err("collision triangle count exceeds the resource limit".into());
        }
        for (index, triangle) in triangles.iter().enumerate() {
            if triangle.vertices.iter().any(|v| !v.finite()) {
                return Err(format!("non-finite vertex in triangle {index}"));
            }
            let [a, b, c] = triangle.vertices;
            let area = (b - a).cross(c - a).length();
            if !area.is_finite() || area == 0.0 {
                return Err(format!("degenerate triangle {index}"));
            }
        }
        let mut world = Self {
            identity: None,
            broken: Vec::new(),
            order: (0..triangles.len()).collect(),
            triangles,
            nodes: Vec::new(),
        };
        if !world.order.is_empty() {
            world.build(0, world.order.len());
        }
        Ok(world)
    }

    /// Read the development collision interchange format, not a game resource.
    /// Header: WOTCOLL4 + u64 count + u32 identity JSON length + identity JSON;
    /// each record: 9*f32 + u32 instance + u32 material. Re-export old prototype assets.
    pub fn read(mut source: impl Read) -> io::Result<Self> {
        let mut header = [0u8; 16];
        source.read_exact(&mut header)?;
        if &header[..8] != b"WOTCOLL4" {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "unsupported collision header; re-export with bake_collision_0922.py",
            ));
        }
        let count = u64::from_le_bytes(header[8..].try_into().unwrap());
        if count == 0 || count > MAX_TRIANGLES as u64 {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "invalid triangle count",
            ));
        }
        let mut length = [0u8; 4];
        source.read_exact(&mut length)?;
        let length = u32::from_le_bytes(length) as usize;
        if length == 0 || length > 4096 {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "invalid collision identity length",
            ));
        }
        let mut metadata = vec![0; length];
        source.read_exact(&mut metadata)?;
        let identity: MapIdentity = serde_json::from_slice(&metadata)
            .map_err(|error| io::Error::new(io::ErrorKind::InvalidData, error))?;
        identity
            .validate()
            .map_err(|error| io::Error::new(io::ErrorKind::InvalidData, error))?;
        // Grow only as records are read: a truncated header must not preallocate gigabytes.
        let mut triangles = Vec::new();
        for _ in 0..count {
            let mut record = [0u8; 44];
            source.read_exact(&mut record)?;
            let vertices = std::array::from_fn(|vertex| {
                Vec3(std::array::from_fn(|axis| {
                    let offset = (vertex * 3 + axis) * 4;
                    f32::from_le_bytes(record[offset..offset + 4].try_into().unwrap()) as f64
                }))
            });
            triangles.push(Triangle {
                vertices,
                instance_id: u32::from_le_bytes(record[36..40].try_into().unwrap()),
                material_flags: u32::from_le_bytes(record[40..44].try_into().unwrap()),
            });
        }
        let mut extra = [0];
        if source.read(&mut extra)? != 0 {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "trailing collision data",
            ));
        }
        let mut world = Self::new(triangles)
            .map_err(|error| io::Error::new(io::ErrorKind::InvalidData, error))?;
        world.identity = Some(identity);
        Ok(world)
    }

    pub fn identity(&self) -> Option<&MapIdentity> {
        self.identity.as_ref()
    }

    /// Swap these instances for their rubble.
    pub(crate) fn replace(&mut self, instances: &[u32]) {
        for &instance in instances {
            let index = instance as usize;
            if self.broken.len() <= index {
                self.broken.resize(index + 1, false);
            }
            self.broken[index] = true;
        }
    }

    pub(crate) fn restore(&mut self) {
        self.broken.clear();
    }

    pub(crate) fn instances(&self) -> std::collections::HashSet<u32> {
        self.triangles.iter().map(|face| face.instance_id).collect()
    }

    fn present(&self, face: &Triangle) -> bool {
        let index = (face.instance_id & !BROKEN_INSTANCE) as usize;
        let broken = self.broken.get(index).is_some_and(|broken| *broken);
        broken == (face.instance_id & BROKEN_INSTANCE != 0)
    }

    pub fn triangle_count(&self) -> usize {
        self.triangles.len()
    }

    /// Exact constant-acceleration point flight against static triangles.
    /// Solve each candidate's plane equation, rather than ray-marching a curved path.
    pub fn ballistic(
        &self,
        origin: Vec3,
        velocity: Vec3,
        acceleration: Vec3,
        seconds: f64,
    ) -> Result<Option<(f64, Hit)>, &'static str> {
        self.ballistic_filtered(origin, velocity, acceleration, seconds, |_| true)
    }

    /// Filter metadata before accepting a collision. Rejecting the nearest
    /// triangle must continue traversal, rather than hiding a surface behind it.
    pub fn ballistic_filtered(
        &self,
        origin: Vec3,
        velocity: Vec3,
        acceleration: Vec3,
        seconds: f64,
        accepts: impl Fn(&Triangle) -> bool,
    ) -> Result<Option<(f64, Hit)>, &'static str> {
        if !origin.finite()
            || !velocity.finite()
            || !acceleration.finite()
            || !seconds.is_finite()
            || seconds <= 0.0
        {
            return Err("invalid ballistic interval");
        }
        let point = |t: f64| origin + velocity * t + acceleration * (0.5 * t * t);
        let mut envelope = Bounds::empty();
        envelope.include(origin);
        envelope.include(point(seconds));
        for axis in 0..3 {
            if acceleration.0[axis] != 0.0 {
                let extremum = -velocity.0[axis] / acceleration.0[axis];
                if extremum > 0.0 && extremum < seconds {
                    envelope.include(point(extremum));
                }
            }
        }
        if !envelope.min.finite() || !envelope.max.finite() {
            return Err("ballistic trajectory overflow");
        }
        if self.nodes.is_empty() {
            return Ok(None);
        }
        let mut stack = vec![0];
        let mut best: Option<(f64, Hit)> = None;
        while let Some(index) = stack.pop() {
            let node = &self.nodes[index];
            if !node.bounds.overlaps(envelope) {
                continue;
            }
            match &node.contents {
                Contents::Branch(a, b) => {
                    stack.push(*b);
                    stack.push(*a);
                }
                Contents::Leaf(range) => {
                    for &id in &self.order[range.clone()] {
                        let triangle = self.triangles[id];
                        if !self.present(&triangle) || !accepts(&triangle) {
                            continue;
                        }
                        triangle_crossings(
                            triangle.vertices,
                            origin,
                            velocity,
                            acceleration,
                            seconds,
                            |contact| {
                                let t = contact.time;
                                if best.as_ref().is_some_and(|(old, hit)| {
                                    t > *old || (t == *old && id >= hit.triangle_id)
                                }) {
                                    return;
                                }
                                best = Some((
                                    t,
                                    Hit {
                                        fraction: t / seconds,
                                        position: contact.position,
                                        normal: contact.normal,
                                        triangle_id: id,
                                        instance_id: triangle.instance_id,
                                        material_flags: triangle.material_flags,
                                    },
                                ));
                            },
                        );
                    }
                }
            }
        }
        Ok(best)
    }

    /// Whether an accepted face's box reaches `bounds`. Never misses a face, so
    /// a false answer makes any ray inside `bounds` unnecessary.
    pub(crate) fn reaches(&self, bounds: Bounds, accepts: impl Fn(&Triangle) -> bool) -> bool {
        let mut stack = Vec::new();
        if !self.nodes.is_empty() {
            stack.push(0);
        }
        while let Some(index) = stack.pop() {
            let node = &self.nodes[index];
            if !node.bounds.overlaps(bounds) {
                continue;
            }
            match &node.contents {
                Contents::Branch(a, b) => stack.extend([*a, *b]),
                Contents::Leaf(range) => {
                    for &id in &self.order[range.clone()] {
                        let face = &self.triangles[id];
                        let mut extent = Bounds::empty();
                        face.vertices
                            .into_iter()
                            .for_each(|vertex| extent.include(vertex));
                        if extent.overlaps(bounds) && self.present(face) && accepts(face) {
                            return true;
                        }
                    }
                }
            }
        }
        false
    }

    fn build(&mut self, start: usize, end: usize) -> usize {
        let mut bounds = Bounds::empty();
        let mut centers = Bounds::empty();
        for &index in &self.order[start..end] {
            let triangle = &self.triangles[index];
            for vertex in triangle.vertices {
                bounds.include(vertex);
            }
            centers.include(
                triangle
                    .vertices
                    .into_iter()
                    .fold(Vec3::default(), |a, b| a + b)
                    * (1.0 / 3.0),
            );
        }
        let node = self.nodes.len();
        self.nodes.push(Node {
            bounds,
            contents: Contents::Leaf(start..end),
        });
        if end - start > LEAF_SIZE {
            let axis = (0..3)
                .max_by(|&a, &b| {
                    (centers.max.0[a] - centers.min.0[a])
                        .total_cmp(&(centers.max.0[b] - centers.min.0[b]))
                })
                .unwrap();
            let triangles = &self.triangles;
            let middle = (end - start) / 2;
            self.order[start..end].select_nth_unstable_by(middle, |&a, &b| {
                let center =
                    |i: usize| triangles[i].vertices.iter().map(|v| v.0[axis]).sum::<f64>();
                center(a).total_cmp(&center(b)).then(a.cmp(&b))
            });
            let left = self.build(start, start + middle);
            let right = self.build(start + middle, end);
            self.nodes[node].contents = Contents::Branch(left, right);
        }
        node
    }

    pub fn raycast(&self, start: Vec3, end: Vec3) -> Result<Option<Hit>, &'static str> {
        if !start.finite() || !end.finite() {
            return Err("non-finite ray endpoint");
        }
        let direction = end - start;
        let length = direction.length();
        if !length.is_finite() || length == 0.0 {
            return Err("ray must have a finite nonzero length");
        }
        if self.nodes.is_empty() {
            return Ok(None);
        }
        let mut best: Option<Hit> = None;
        let mut stack = vec![0];
        while let Some(index) = stack.pop() {
            let limit = best.as_ref().map_or(1.0, |hit| hit.fraction);
            let node = &self.nodes[index];
            if node.bounds.entry(start, direction, limit).is_none() {
                continue;
            }
            match &node.contents {
                Contents::Leaf(range) => {
                    for &id in &self.order[range.clone()] {
                        if let Some(hit) = self.intersect(id, start, direction) {
                            if best.as_ref().is_none_or(|old| {
                                hit.fraction < old.fraction
                                    || (hit.fraction == old.fraction && id < old.triangle_id)
                            }) {
                                best = Some(hit);
                            }
                        }
                    }
                }
                Contents::Branch(left, right) => {
                    let a = self.nodes[*left].bounds.entry(start, direction, limit);
                    let b = self.nodes[*right].bounds.entry(start, direction, limit);
                    match (a, b) {
                        (Some(a), Some(b)) if a <= b => {
                            stack.push(*right);
                            stack.push(*left);
                        }
                        (Some(_), Some(_)) => {
                            stack.push(*left);
                            stack.push(*right);
                        }
                        (Some(_), None) => stack.push(*left),
                        (None, Some(_)) => stack.push(*right),
                        _ => {}
                    }
                }
            }
        }
        Ok(best)
    }

    fn intersect(&self, id: usize, start: Vec3, direction: Vec3) -> Option<Hit> {
        let triangle = self.triangles[id];
        let [a, b, c] = triangle.vertices;
        let edge1 = b - a;
        let edge2 = c - a;
        let p = direction.cross(edge2);
        let determinant = edge1.dot(p);
        // Relative precision threshold; units of a segment or mesh must not determine sidedness.
        let tolerance = f64::EPSILON * 32.0 * edge1.length() * p.length();
        if determinant.abs() <= tolerance {
            return None;
        }
        let inverse = 1.0 / determinant;
        let t = start - a;
        let u = t.dot(p) * inverse;
        let q = t.cross(edge1);
        let v = direction.dot(q) * inverse;
        let fraction = edge2.dot(q) * inverse;
        if u < 0.0 || v < 0.0 || u + v > 1.0 || !(0.0..=1.0).contains(&fraction) {
            return None;
        }
        let normal = edge1.cross(edge2);
        let normal = normal
            * (if normal.dot(direction) > 0.0 {
                -1.0
            } else {
                1.0
            } / normal.length());
        Some(Hit {
            fraction,
            position: start + direction * fraction,
            normal,
            triangle_id: id,
            instance_id: triangle.instance_id,
            material_flags: triangle.material_flags,
        })
    }
}

pub(crate) fn roots(a: f64, b: f64, c: f64) -> [Option<f64>; 2] {
    if a == 0.0 {
        return [if b == 0.0 { None } else { Some(-c / b) }, None];
    }
    let discriminant = b * b - 4.0 * a * c;
    if discriminant < 0.0 {
        return [None, None];
    }
    let q = -0.5 * (b + discriminant.sqrt().copysign(b));
    if q == 0.0 {
        [Some(-b / (2.0 * a)), None]
    } else {
        [Some(q / a), Some(c / q)]
    }
}

#[derive(Clone, Copy, Debug)]
pub(crate) struct TriangleContact {
    pub time: f64,
    pub position: Vec3,
    pub normal: Vec3,
}

/// Allocation-free crossings, shared by static BSP and generated terrain faces.
/// Report all plane roots: a hole can reject the first crossing but not the second.
pub(crate) fn triangle_crossings(
    vertices: [Vec3; 3],
    origin: Vec3,
    velocity: Vec3,
    acceleration: Vec3,
    seconds: f64,
    mut visit: impl FnMut(TriangleContact),
) {
    triangle_crossings_range(
        vertices,
        origin,
        velocity,
        acceleration,
        0.0,
        seconds,
        &mut visit,
    );
}

pub(crate) fn triangle_crossings_range(
    vertices: [Vec3; 3],
    origin: Vec3,
    velocity: Vec3,
    acceleration: Vec3,
    begin: f64,
    seconds: f64,
    mut visit: impl FnMut(TriangleContact),
) {
    let [a, b, c] = vertices;
    let edge1 = b - a;
    let edge2 = c - a;
    let normal = edge1.cross(edge2);
    let nn = normal.dot(normal);
    let qa = 0.5 * normal.dot(acceleration);
    let qb = normal.dot(velocity);
    let qc = normal.dot(origin - a);
    let mut times = [None; 8];
    if qa == 0.0 && qb == 0.0 && qc == 0.0 {
        let coefficients = |direction: Vec3| {
            [
                direction.cross(edge2).dot(normal) / nn,
                edge1.cross(direction).dot(normal) / nn,
            ]
        };
        let [u0, v0] = coefficients(origin - a);
        let [u1, v1] = coefficients(velocity);
        let [u2, v2] = coefficients(acceleration * 0.5);
        times[0] = Some(begin);
        times[7] = Some(seconds);
        for (i, (p2, p1, p0)) in [
            (u2, u1, u0),
            (v2, v1, v0),
            (u2 + v2, u1 + v1, u0 + v0 - 1.0),
        ]
        .into_iter()
        .enumerate()
        {
            times[1 + i * 2..3 + i * 2].copy_from_slice(&roots(p2, p1, p0));
        }
    } else {
        times[..2].copy_from_slice(&roots(qa, qb, qc));
    }
    for t in times.into_iter().flatten() {
        if !(begin..=seconds).contains(&t) {
            continue;
        }
        let position = origin + velocity * t + acceleration * (0.5 * t * t);
        let relative = position - a;
        let u = relative.cross(edge2).dot(normal) / nn;
        let v = edge1.cross(relative).dot(normal) / nn;
        let tolerance = f64::EPSILON * 64.0;
        if u < -tolerance || v < -tolerance || u + v > 1.0 + tolerance {
            continue;
        }
        let facing = if normal.dot(velocity + acceleration * t) > 0.0 {
            -1.0
        } else {
            1.0
        };
        visit(TriangleContact {
            time: t,
            position,
            normal: normal * (facing / normal.length()),
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    pub fn wall(z: f64) -> Triangle {
        Triangle {
            vertices: [
                Vec3([-5.0, -5.0, z]),
                Vec3([5.0, -5.0, z]),
                Vec3([0.0, 5.0, z]),
            ],
            instance_id: z as u32,
            material_flags: 7,
        }
    }

    #[test]
    fn nearest_hit_on_both_sides_preserves_identity() {
        let world = World::new((1..40).rev().map(|i| wall(i as f64)).collect()).unwrap();
        let hit = world
            .raycast(Vec3([0.0; 3]), Vec3([0.0, 0.0, 50.0]))
            .unwrap()
            .unwrap();
        assert_eq!(hit.instance_id, 1);
        assert_eq!(hit.material_flags, 7);
        assert_eq!(hit.position, Vec3([0.0, 0.0, 1.0]));
        assert_eq!(hit.normal, Vec3([0.0, 0.0, -1.0]));
        let hit = world
            .raycast(Vec3([0.0, 0.0, 50.0]), Vec3([0.0; 3]))
            .unwrap()
            .unwrap();
        assert_eq!(hit.instance_id, 39);
        assert_eq!(hit.normal, Vec3([0.0, 0.0, 1.0]));
    }

    #[test]
    fn bvh_matches_brute_force_for_deterministic_ray_corpus() {
        let world = World::new((1..100).map(|i| wall(i as f64)).collect()).unwrap();
        for x in -20..20 {
            for y in -20..20 {
                let start = Vec3([x as f64 / 2.0, y as f64 / 2.0, 0.0]);
                let end = Vec3([0.0, 0.0, 110.0]);
                let brute = (0..world.triangles.len())
                    .filter_map(|id| world.intersect(id, start, end - start))
                    .min_by(|a, b| {
                        a.fraction
                            .total_cmp(&b.fraction)
                            .then(a.triangle_id.cmp(&b.triangle_id))
                    });
                let fast = world.raycast(start, end).unwrap();
                assert_eq!(fast.map(|v| v.triangle_id), brute.map(|v| v.triangle_id));
            }
        }
    }

    #[test]
    fn rejects_invalid_geometry_and_truncated_assets() {
        let mut triangle = wall(1.0);
        triangle.vertices[0].0[0] = f64::NAN;
        assert!(World::new(vec![triangle]).is_err());
        assert!(World::read(&b"WOTCOLL1\x01\0\0\0\0\0\0\0"[..]).is_err());
        let world = World::new(vec![wall(1.0)]).unwrap();
        assert!(world.raycast(Vec3::default(), Vec3::default()).is_err());
        assert!(
            world
                .raycast(Vec3::default(), Vec3([f64::INFINITY, 0.0, 0.0]))
                .is_err()
        );
    }

    #[test]
    fn binary_asset_contract_preserves_raw_material_and_rejects_trailing_data() {
        let mut bytes = b"WOTCOLL4".to_vec();
        bytes.extend_from_slice(&1u64.to_le_bytes());
        let metadata = serde_json::to_vec(&crate::assets::MapIdentity {
            client_build: crate::CLIENT_BUILD.into(),
            map: "06_ensk".into(),
        })
        .unwrap();
        bytes.extend_from_slice(&(metadata.len() as u32).to_le_bytes());
        bytes.extend_from_slice(&metadata);
        for value in [-5f32, -5., 1., 5., -5., 1., 0., 5., 1.] {
            bytes.extend_from_slice(&value.to_le_bytes());
        }
        bytes.extend_from_slice(&19u32.to_le_bytes());
        bytes.extend_from_slice(&18816u32.to_le_bytes());
        let world = World::read(bytes.as_slice()).unwrap();
        let hit = world
            .raycast(Vec3::default(), Vec3([0., 0., 2.]))
            .unwrap()
            .unwrap();
        assert_eq!(hit.instance_id, 19);
        assert_eq!(hit.material_flags, 18816);
        bytes.push(0);
        assert!(World::read(bytes.as_slice()).is_err());
    }

    #[test]
    fn misses_parallel_and_outside_rays_but_includes_endpoints() {
        let world = World::new(vec![wall(1.0)]).unwrap();
        assert!(
            world
                .raycast(Vec3([0.0; 3]), Vec3([1.0, 0.0, 0.0]))
                .unwrap()
                .is_none()
        );
        assert!(
            world
                .raycast(Vec3([20.0, 0.0, 0.0]), Vec3([20.0, 0.0, 2.0]))
                .unwrap()
                .is_none()
        );
        assert_eq!(
            world
                .raycast(Vec3([0.0; 3]), Vec3([0.0, 0.0, 1.0]))
                .unwrap()
                .unwrap()
                .fraction,
            1.0
        );
    }

    #[test]
    fn ballistic_finds_curved_hit_that_a_chord_misses() {
        let triangle = Triangle {
            vertices: [
                Vec3([-1.0, 4.0, 5.0]),
                Vec3([1.0, 4.0, 5.0]),
                Vec3([0.0, 6.0, 5.0]),
            ],
            instance_id: 8,
            material_flags: 2,
        };
        let world = World::new(vec![triangle]).unwrap();
        let start = Vec3([0.0; 3]);
        let velocity = Vec3([0.0, 10.0, 5.0]);
        let acceleration = Vec3([0.0, -10.0, 0.0]);
        assert!(
            world
                .raycast(start, Vec3([0.0, 0.0, 10.0]))
                .unwrap()
                .is_none()
        );
        let (t, hit) = world
            .ballistic(start, velocity, acceleration, 2.0)
            .unwrap()
            .unwrap();
        assert!((t - 1.0).abs() < 1e-12);
        assert_eq!(hit.position, Vec3([0.0, 5.0, 5.0]));
    }

    #[test]
    fn ballistic_checks_both_plane_crossings_and_apex_bounds() {
        let triangle = Triangle {
            vertices: [
                Vec3([-1.0, 4.0, 5.0]),
                Vec3([1.0, 4.0, 5.0]),
                Vec3([0.0, 4.0, 7.0]),
            ],
            instance_id: 1,
            material_flags: 0,
        };
        let world = World::new(vec![triangle]).unwrap();
        // The ascending plane crossing is outside the triangle; the descending one hits it.
        let (t, _) = world
            .ballistic(
                Vec3([0.0; 3]),
                Vec3([0.0, 10.0, 3.5]),
                Vec3([0.0, -10.0, 0.0]),
                2.0,
            )
            .unwrap()
            .unwrap();
        assert!((t - (1.0 + 0.2f64.sqrt())).abs() < 1e-12);
    }

    #[test]
    fn coplanar_ballistic_path_enters_at_a_triangle_edge() {
        let world = World::new(vec![wall(1.0)]).unwrap();
        let (t, hit) = world
            .ballistic(
                Vec3([0.0, -10.0, 1.0]),
                Vec3([0.0, 5.0, 0.0]),
                Vec3::default(),
                4.0,
            )
            .unwrap()
            .unwrap();
        assert_eq!(t, 1.0);
        assert_eq!(hit.position, Vec3([0.0, -5.0, 1.0]));
    }
}
