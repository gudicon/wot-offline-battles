//! Hull contact with buildings, rocks and terrain cliffs.
//!
//! The probe follows world_collision.py: the footprint of the chassis box and
//! the mounted hull, rays from 0.6 to 1.6 m in the posed hull, and the same
//! gradient bounds that leave a drivable slope to the wheels. That source tests
//! a proposed pose before moving. This owner has already moved, so rays end at
//! the hull edge and a hit is a penetration. The response is `hull_contact`'s
//! with an immovable partner: separate and cancel the closing normal velocity,
//! without friction, contact torque or lift.
use crate::{
    collision::{CollisionScene, stops_vehicle},
    environment::TerrainTrace,
    geometry::Vec3,
    hull_contact::Response,
    vehicle_modes::DescriptorGeometry,
};

/// The source's 0.6, 1.1 and 1.6 m rays with their gaps halved, for the same
/// reason as `LANE_SPACING`: an aircraft wing fits between the original ones.
const PROBE_HEIGHTS: [f64; 5] = [0.6, 0.85, 1.1, 1.35, 1.6];
const MAX_DRIVABLE_GRADIENT: f64 = 1.28;
const MAX_DESCENDING_GRADIENT: f64 = 1.75;
/// Keeps a side lane in front of the surface which its own side touches.
const LANE_CLEARANCE: f64 = 0.02;
/// The source sweeps three lanes, which lets a post up to half a hull wide (an
/// anti-tank tooth) pass between them. Close that gap across the whole hull.
const LANE_SPACING: f64 = 0.3;
/// Separation allowed per step beyond the hull's own travel in that step.
const RECOVERY: f64 = 0.01;

/// `_vehicle_motion_extents`: footprint around the model origin.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Extents {
    pub half_width: f64,
    pub back: f64,
    pub front: f64,
}

impl Extents {
    pub fn from_geometry(geometry: &DescriptorGeometry) -> Result<Self, String> {
        let edge = |side: usize, axis: usize| {
            let chassis = f64::from(geometry.chassis_bounds[side][axis]);
            let hull = f64::from(geometry.hull_bounds[side][axis])
                + f64::from(geometry.hull_position[axis]);
            if side == 0 {
                chassis.min(hull)
            } else {
                chassis.max(hull)
            }
        };
        let extents = Self {
            half_width: edge(0, 0).abs().max(edge(1, 0).abs()),
            back: -edge(0, 2),
            front: edge(1, 2),
        };
        if [extents.half_width, extents.back, extents.front]
            .iter()
            .any(|value| !value.is_finite() || *value <= LANE_CLEARANCE)
        {
            return Err("invalid hull footprint".into());
        }
        Ok(extents)
    }
}

#[derive(Clone, Copy, Debug)]
pub struct Body {
    pub origin: Vec3,
    /// World directions of the hull's right, up and forward axes.
    pub basis: [Vec3; 3],
    /// Horizontal X/Z velocity.
    pub velocity: [f64; 2],
    pub yaw_rate: f64,
    pub extents: Extents,
}

#[derive(Clone, Copy, Debug)]
struct Contact {
    /// Horizontal unit normal away from the obstacle.
    normal: [f64; 2],
    depth: f64,
}

fn dot(a: [f64; 2], b: [f64; 2]) -> f64 {
    a[0] * b[0] + a[1] * b[1]
}

/// A floor which the wheels climb or descend along `direction`.
fn drivable(normal: Vec3, direction: Vec3) -> bool {
    let along = normal.0[0] * direction.0[0] + normal.0[2] * direction.0[2];
    let limit = if along > 0. {
        MAX_DESCENDING_GRADIENT
    } else {
        MAX_DRIVABLE_GRADIENT
    };
    normal.0[1] >= 1. / (1. + limit * limit).sqrt()
}

/// Evenly spaced lanes including both edges.
fn lanes([first, last]: [f64; 2]) -> impl Iterator<Item = f64> {
    let gaps = ((last - first).abs() / LANE_SPACING).ceil().max(1.) as u32;
    (0..=gaps).map(move |lane| first + (last - first) * f64::from(lane) / f64::from(gaps))
}

/// First obstructing hit as a ray fraction and a normal facing the ray start.
/// A failed or missing query is no evidence of a wall; wheel contacts own the
/// terminal report for uncovered terrain.
fn obstruction(scene: &CollisionScene, start: Vec3, end: Vec3) -> Option<(f64, Vec3)> {
    let delta = end - start;
    let authored = scene
        .world()
        .ballistic_filtered(start, delta, Vec3::default(), 1., |face| {
            let [a, b, c] = face.vertices;
            let normal = (b - a).cross(c - a);
            let normal = normal * (1. / normal.length());
            let facing = if normal.dot(delta) > 0. { -1. } else { 1. };
            stops_vehicle(face.material_flags) && !drivable(normal * facing, delta)
        })
        .ok()
        .flatten()
        .map(|(_, hit)| (hit.fraction, hit.normal));
    let terrain =
        scene
            .environment()
            .and_then(|environment| match environment.raycast(start, end) {
                Ok(TerrainTrace::Hit { hit }) => Some((hit.fraction, hit.normal)),
                _ => None,
            });
    match terrain {
        // Geometry behind the ground surface is buried, not in front of a hull.
        Some((fraction, normal)) if authored.is_none_or(|(first, _)| fraction < first) => {
            (!drivable(normal, delta)).then_some((fraction, normal))
        }
        _ => authored,
    }
}

fn contacts(scene: &CollisionScene, body: &Body) -> Vec<Contact> {
    let Extents {
        half_width,
        back,
        front,
    } = body.extents;
    let mut found = Vec::new();
    for height in PROBE_HEIGHTS {
        let point = |x: f64, z: f64| {
            body.origin + body.basis[0] * x + body.basis[1] * height + body.basis[2] * z
        };
        // Returns the free part of the lane, from its start to its hull edge.
        let mut probe = |from: [f64; 2], to: [f64; 2]| {
            let (start, end) = (point(from[0], from[1]), point(to[0], to[1]));
            let Some((fraction, normal)) = obstruction(scene, start, end) else {
                return 1.;
            };
            let past = (end - start) * (1. - fraction);
            let past = [past.0[0], past.0[2]];
            let flat = normal.0[0].hypot(normal.0[2]);
            let normal = if flat > 1e-3 {
                [normal.0[0] / flat, normal.0[2] / flat]
            } else {
                // The underside of a beam: back out along the lane.
                let length = past[0].hypot(past[1]).max(f64::MIN_POSITIVE);
                past.map(|axis| -axis / length)
            };
            found.push(Contact {
                normal,
                depth: -dot(past, normal),
            });
            fraction
        };
        let ends = [front, -back].map(|z| z * probe([0., 0.], [0., z]));
        let sides = [half_width, -half_width].map(|x| x * probe([0., 0.], [x, 0.]));
        // Start the parallel lanes in the free space found by the two centre lanes.
        let inside = |reach: f64| reach.signum() * (reach.abs() - LANE_CLEARANCE).max(0.);
        for x in lanes(sides.map(inside)) {
            probe([x, 0.], [x, front]);
            probe([x, 0.], [x, -back]);
        }
        for z in lanes(ends.map(inside)) {
            probe([0., z], [half_width, z]);
            probe([0., z], [-half_width, z]);
        }
    }
    found
}

/// Separation from the scenery after one step of `seconds`, or None when clear.
pub fn resolve(scene: &CollisionScene, body: &Body, seconds: f64) -> Option<Response> {
    let mut contacts = contacts(scene, body);
    if contacts.is_empty() {
        return None;
    }
    contacts.sort_by(|a, b| b.depth.total_cmp(&a.depth));
    let mut response = Response::default();
    for Contact { normal, depth } in contacts {
        let rest = depth - dot(response.correction, normal);
        let velocity = [0, 1].map(|axis| body.velocity[axis] + response.delta_velocity[axis]);
        let closing = -dot(velocity, normal);
        for (axis, direction) in normal.into_iter().enumerate() {
            response.correction[axis] += direction * rest.max(0.);
            response.delta_velocity[axis] += direction * closing.max(0.);
        }
    }
    // Something thinner than the lane spacing can appear deep inside the hull.
    // Leave it over several steps instead of teleporting the vehicle.
    let Extents {
        half_width,
        back,
        front,
    } = body.extents;
    let reach = half_width.hypot(back.max(front));
    let travel = body.velocity[0].hypot(body.velocity[1]) + body.yaw_rate.abs() * reach;
    let limit = travel * seconds + RECOVERY;
    let length = response.correction[0].hypot(response.correction[1]);
    if length > limit {
        response.correction = response.correction.map(|axis| axis * limit / length);
    }
    Some(response)
}
