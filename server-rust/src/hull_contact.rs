//! Hull-to-hull response ported from the working adapter's tank_collision.py.
//! Bodies are yaw-aware horizontal boxes with a vertical interval. A contact
//! separates by inverse mass and cancels the closing normal velocity (e = 0).
//! As in that source there is no tangential friction, contact torque or lift.
//! `ram` owns the damage of the same contact.

const POSITION_SLOP: f64 = 0.01;
const POSITION_PERCENT: f64 = 0.95;
const VERTICAL_SLOP: f64 = 0.02;

/// `chassis_shape`: chassis hit-tester box around the model origin, extended
/// upward to contain the mounted hull.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Shape {
    pub half_width: f64,
    pub half_length: f64,
    pub lower: f64,
    pub upper: f64,
}

impl Shape {
    /// Descriptor boxes in chassis and hull space, and the chassis hull mount.
    pub fn from_boxes(chassis: [[f64; 3]; 2], hull_top: f64, hull_mount_y: f64) -> Self {
        let extent = |axis: usize| chassis[0][axis].abs().max(chassis[1][axis].abs());
        Self {
            half_width: extent(0).max(0.8),
            half_length: extent(2).max(1.0),
            lower: chassis[0][1],
            upper: chassis[1][1].max(hull_mount_y + hull_top),
        }
    }
}

#[derive(Clone, Copy, Debug)]
pub struct Body {
    /// Model origin; Y is only used for the vertical overlap test.
    pub position: [f64; 3],
    pub yaw: f64,
    /// Horizontal X/Z velocity.
    pub velocity: [f64; 2],
    /// Infinite for a hull which no session integrates.
    pub mass: f64,
    pub shape: Shape,
}

/// Horizontal X/Z translation and velocity change of one body.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Response {
    pub correction: [f64; 2],
    pub delta_velocity: [f64; 2],
}

pub(crate) fn axes(yaw: f64) -> [[f64; 2]; 2] {
    let (sine, cosine) = yaw.sin_cos();
    [[cosine, -sine], [sine, cosine]]
}

pub(crate) fn dot(a: [f64; 2], b: [f64; 2]) -> f64 {
    a[0] * b[0] + a[1] * b[1]
}

/// Minimum-overlap SAT axis, pointing from `b` to `a`, and its penetration.
fn overlap(a: &Body, b: &Body) -> Option<([f64; 2], f64)> {
    let low = (a.position[1] + a.shape.lower).max(b.position[1] + b.shape.lower);
    let high = (a.position[1] + a.shape.upper).min(b.position[1] + b.shape.upper);
    if high - low <= VERTICAL_SLOP {
        return None;
    }
    let delta = [a.position[0] - b.position[0], a.position[2] - b.position[2]];
    let (axes_a, axes_b) = (axes(a.yaw), axes(b.yaw));
    let radius = |shape: Shape, own: [[f64; 2]; 2], axis| {
        shape.half_width * dot(axis, own[0]).abs() + shape.half_length * dot(axis, own[1]).abs()
    };
    let mut best: Option<([f64; 2], f64)> = None;
    for axis in axes_a.into_iter().chain(axes_b) {
        let distance = dot(delta, axis);
        let depth = radius(a.shape, axes_a, axis) + radius(b.shape, axes_b, axis) - distance.abs();
        if depth <= 0. {
            return None;
        }
        if best.is_none_or(|(_, smallest)| depth < smallest) {
            let sign = if distance < 0. { -1. } else { 1. };
            best = Some((axis.map(|value| value * sign), depth));
        }
    }
    best
}

/// Reciprocal responses of one overlapping pair, or None without contact.
pub fn resolve(a: &Body, b: &Body) -> Option<[Response; 2]> {
    let (normal, depth) = overlap(a, b)?;
    let inverse = [1. / a.mass, 1. / b.mass];
    let sum = inverse[0] + inverse[1];
    if sum <= 0. {
        return None;
    }
    let correction = (depth - POSITION_SLOP).max(0.) * POSITION_PERCENT / sum;
    let closing = dot(
        [a.velocity[0] - b.velocity[0], a.velocity[1] - b.velocity[1]],
        normal,
    );
    let impulse = (-closing).max(0.) / sum;
    Some(std::array::from_fn(|body| {
        let share = if body == 0 { inverse[0] } else { -inverse[1] };
        Response {
            correction: normal.map(|axis| axis * correction * share),
            delta_velocity: normal.map(|axis| axis * impulse * share),
        }
    }))
}
