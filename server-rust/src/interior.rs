//! Interior module and crew surfaces, ported from the working adapter's
//! internal_mesh.py and the cone search of internal_hit_layouts.py.
//!
//! Faces define every ray, distance and cone hit. An open surface has surface
//! hits but no interior; no hull or box is invented for it. The meshes are tiny,
//! so the source's acceleration tree is not needed.
use crate::critical::Extra;
use crate::geometry::Vec3;
use serde::{Deserialize, Serialize};

const EPSILON: f64 = 1e-8;
/// Tangent of the cone's 45 degree half angle.
const TANGENT: f64 = 1.;
/// Axial depth to rim distance of a 45 degree cone.
const RIM: f64 = std::f64::consts::SQRT_2;

/// One edge-connected surface in component-local metres.
#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Piece {
    vertices: Vec<Vec3>,
    triangles: Vec<[usize; 3]>,
    /// Consistent face signs of a closed surface; null leaves it open.
    orientations: Option<Vec<i8>>,
}

/// Every surface of one device or crewman inside one component.
#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Zone {
    pub extra: Extra,
    pub component: Part,
    /// Chance to be hit by a projectile and by an explosion.
    pub chances: [f64; 2],
    pieces: Vec<Piece>,
}

/// Component order of #1513 Vehicle.getComponents.
#[derive(Clone, Copy, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Part {
    Chassis,
    Hull,
    Turret,
    Gun,
}

struct Crossing {
    at: f64,
    entering: bool,
    leaving: bool,
}

impl Piece {
    fn valid(&self) -> bool {
        !self.triangles.is_empty()
            && self.vertices.iter().all(|vertex| vertex.finite())
            && self
                .triangles
                .iter()
                .flatten()
                .all(|&index| index < self.vertices.len())
            && self.orientations.as_ref().is_none_or(|signs| {
                signs.len() == self.triangles.len() && signs.iter().all(|sign| sign.abs() == 1)
            })
    }

    fn face(&self, face: usize) -> [Vec3; 3] {
        self.triangles[face].map(|index| self.vertices[index])
    }

    /// Crossings of one line, with coincident ones joined.
    fn crossings(&self, start: Vec3, delta: Vec3) -> Vec<Crossing> {
        let mut hits: Vec<(f64, bool)> = (0..self.triangles.len())
            .filter_map(|face| {
                let (at, positive) = line_triangle(start, delta, self.face(face))?;
                let reversed = self.orientations.as_ref().is_some_and(|s| s[face] < 0);
                Some((at, positive != reversed))
            })
            .collect();
        hits.sort_by(|a, b| a.0.total_cmp(&b.0));
        let mut joined: Vec<Crossing> = Vec::new();
        for (at, positive) in hits {
            match joined.last_mut() {
                Some(last) if (at - last.at).abs() <= 1e-9 => {
                    last.entering |= positive;
                    last.leaving |= !positive;
                }
                _ => joined.push(Crossing {
                    at,
                    entering: positive,
                    leaving: !positive,
                }),
            }
        }
        joined
    }

    /// First occupied fraction of one segment.
    fn entry(&self, start: Vec3, delta: Vec3) -> Option<f64> {
        let crossings = self.crossings(start, delta);
        let on_segment = |at: f64| (0. ..=1.).contains(&at);
        if self.orientations.is_none() {
            return crossings
                .iter()
                .map(|crossing| crossing.at)
                .find(|at| (-EPSILON..=1. + EPSILON).contains(at))
                .map(|at| at.clamp(0., 1.));
        }
        let mut first: Option<f64> = None;
        let mut keep = |at: f64| first = Some(first.map_or(at, |old| old.min(at)));
        let mut inside: Option<f64> = None;
        for crossing in crossings {
            // Both signs at one edge or vertex touch the surface, not enter it.
            if crossing.entering && crossing.leaving {
                if on_segment(crossing.at) {
                    keep(crossing.at);
                }
                continue;
            }
            match inside.take() {
                None => inside = Some(crossing.at),
                Some(from) => {
                    let (low, high) = (from.max(0.), crossing.at.min(1.));
                    if low <= high {
                        keep(low);
                    }
                }
            }
        }
        first
    }

    fn contains(&self, point: Vec3) -> bool {
        if self.orientations.is_none() {
            return false;
        }
        // Not axis-aligned, so box-shaped surfaces are rarely coplanar with it.
        let delta = Vec3([1., 0.3713906763541037, 0.52999894000318]);
        let mut ahead = 0;
        for crossing in self.crossings(point, delta) {
            if crossing.at.abs() <= EPSILON {
                return true;
            }
            ahead += usize::from(crossing.at > 0. && crossing.entering != crossing.leaving);
        }
        ahead % 2 == 1
    }

    fn distance(&self, point: Vec3) -> f64 {
        if self.contains(point) {
            return 0.;
        }
        (0..self.triangles.len())
            .map(|face| (point - closest(point, self.face(face))).length())
            .fold(f64::INFINITY, f64::min)
    }

    fn touches_cone(&self, apex: Vec3, axis: Vec3, depth: f64) -> bool {
        self.contains(apex)
            || (0..self.triangles.len())
                .any(|face| triangle_in_cone(self.face(face), apex, axis, depth))
    }

    /// First axial depth at which the growing cone touches this surface.
    fn cone_entry(&self, apex: Vec3, axis: Vec3, depth: f64) -> Option<f64> {
        let distance = self.distance(apex);
        if distance > depth * RIM + 0.0001 || !self.touches_cone(apex, axis, depth) {
            return None;
        }
        if distance <= 1e-7 {
            return Some(0.);
        }
        let (mut low, mut high) = (0., depth);
        for _ in 0..14 {
            let middle = (low + high) * 0.5;
            if self.touches_cone(apex, axis, middle) {
                high = middle;
            } else {
                low = middle;
            }
        }
        Some(high)
    }
}

impl Zone {
    pub fn validate(&self) -> Result<(), &'static str> {
        let chance = |value: &f64| (0. ..=1.).contains(value);
        (!self.pieces.is_empty()
            && self.pieces.iter().all(Piece::valid)
            && self.chances.iter().all(chance))
        .then_some(())
        .ok_or("invalid interior zone")
    }

    /// Fraction of one component-local segment at which it enters this zone.
    pub fn entry(&self, start: Vec3, delta: Vec3) -> Option<f64> {
        first(self.pieces.iter().filter_map(|p| p.entry(start, delta)))
    }

    /// Axial depth at which a burst cone enters this zone. `axis` is a unit
    /// vector in the component's space.
    pub fn cone_entry(&self, apex: Vec3, axis: Vec3, depth: f64) -> Option<f64> {
        first(
            self.pieces
                .iter()
                .filter_map(|p| p.cone_entry(apex, axis, depth)),
        )
    }
}

fn first(values: impl Iterator<Item = f64>) -> Option<f64> {
    values.min_by(f64::total_cmp)
}

fn line_triangle(start: Vec3, delta: Vec3, [a, b, c]: [Vec3; 3]) -> Option<(f64, bool)> {
    let (first, second) = (b - a, c - a);
    let p = delta.cross(second);
    let determinant = first.dot(p);
    if determinant.abs() <= 1e-14 {
        return None;
    }
    let t = start - a;
    let u = t.dot(p) / determinant;
    let q = t.cross(first);
    let v = delta.dot(q) / determinant;
    if !(-EPSILON..=1. + EPSILON).contains(&u) || v < -EPSILON || u + v > 1. + EPSILON {
        return None;
    }
    Some((second.dot(q) / determinant, determinant > 0.))
}

/// Closest point of a closed triangle, its edges and vertices included.
fn closest(point: Vec3, [a, b, c]: [Vec3; 3]) -> Vec3 {
    let (ab, ac, ap) = (b - a, c - a, point - a);
    let (d1, d2) = (ab.dot(ap), ac.dot(ap));
    if d1 <= 0. && d2 <= 0. {
        return a;
    }
    let bp = point - b;
    let (d3, d4) = (ab.dot(bp), ac.dot(bp));
    if d3 >= 0. && d4 <= d3 {
        return b;
    }
    let vc = d1 * d4 - d3 * d2;
    if vc <= 0. && d1 >= 0. && d3 <= 0. {
        return a + ab * (d1 / (d1 - d3));
    }
    let cp = point - c;
    let (d5, d6) = (ab.dot(cp), ac.dot(cp));
    if d6 >= 0. && d5 <= d6 {
        return c;
    }
    let vb = d5 * d2 - d1 * d6;
    if vb <= 0. && d2 >= 0. && d6 <= 0. {
        return a + ac * (d2 / (d2 - d6));
    }
    let va = d3 * d6 - d5 * d4;
    if va <= 0. && d4 - d3 >= 0. && d5 - d6 >= 0. {
        return b + (c - b) * ((d4 - d3) / ((d4 - d3) + (d5 - d6)));
    }
    let scale = 1. / (va + vb + vc);
    a + ab * (vb * scale) + ac * (vc * scale)
}

/// Keep the part of a polygon on one side of a plane across the axis.
fn clip(polygon: Vec<Vec3>, axis: Vec3, limit: f64, above: bool) -> Vec<Vec3> {
    let mut result = Vec::new();
    let Some(&last) = polygon.last() else {
        return result;
    };
    let kept = |side: f64| if above { side >= 0. } else { side <= 0. };
    let (mut previous, mut before) = (last, last.dot(axis) - limit);
    for current in polygon {
        let now = current.dot(axis) - limit;
        if kept(before) != kept(now) {
            result.push(previous + (current - previous) * (before / (before - now)));
        }
        if kept(now) {
            result.push(current);
        }
        (previous, before) = (current, now);
    }
    result
}

/// Minimise the cone quadratic over a triangle clipped to the axial slab, so a
/// face is found even when all its vertices miss the cone.
fn triangle_in_cone(face: [Vec3; 3], apex: Vec3, axis: Vec3, depth: f64) -> bool {
    const TOLERANCE: f64 = 1e-10;
    let [a, b, c] = face.map(|vertex| vertex - apex);
    let polygon = clip(clip(vec![a, b, c], axis, 0., true), axis, depth, false);
    let k = 1. + TANGENT * TANGENT;
    let quadratic = |p: Vec3, q: Vec3| p.dot(q) - k * p.dot(axis) * q.dot(axis);
    for (index, &p) in polygon.iter().enumerate() {
        let value = quadratic(p, p);
        if value <= TOLERANCE {
            return true;
        }
        let edge = polygon[(index + 1) % polygon.len()] - p;
        let (square, slope) = (quadratic(edge, edge), quadratic(p, edge));
        if square > 0. {
            let t = (-slope / square).clamp(0., 1.);
            if value + 2. * t * slope + t * t * square <= TOLERANCE {
                return true;
            }
        }
    }
    if polygon.is_empty() {
        return false;
    }
    let (e1, e2) = (b - a, c - a);
    let (aa, bb, cc) = (quadratic(e1, e1), quadratic(e1, e2), quadratic(e2, e2));
    let determinant = aa * cc - bb * bb;
    if aa <= 0. || determinant <= 1e-18 {
        return false;
    }
    let (l1, l2) = (quadratic(a, e1), quadratic(a, e2));
    let u = (bb * l2 - cc * l1) / determinant;
    let v = (bb * l1 - aa * l2) / determinant;
    if u < -EPSILON || v < -EPSILON || u + v > 1. + EPSILON {
        return false;
    }
    let point = a + e1 * u + e2 * v;
    (-EPSILON..=depth + EPSILON).contains(&point.dot(axis)) && quadratic(point, point) <= TOLERANCE
}
