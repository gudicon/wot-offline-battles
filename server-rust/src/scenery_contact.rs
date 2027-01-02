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
    geometry::{Bounds, Triangle, Vec3},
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
pub(crate) const RECOVERY: f64 = 0.01;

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

impl Body {
    fn point(&self, x: f64, y: f64, z: f64) -> Vec3 {
        self.origin + self.basis[0] * x + self.basis[1] * y + self.basis[2] * z
    }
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

/// What can reach the probe volume at all.
#[derive(Clone, Copy)]
struct Near {
    authored: bool,
    terrain: bool,
}

/// Open ground is the usual case and needs no ray.
fn near(scene: &CollisionScene, body: &Body) -> Near {
    let Extents {
        half_width,
        back,
        front,
    } = body.extents;
    let [low, high] = [PROBE_HEIGHTS[0], PROBE_HEIGHTS[PROBE_HEIGHTS.len() - 1]];
    let mut volume = Bounds::empty();
    for x in [-half_width, half_width] {
        for z in [-back, front] {
            for height in [low, high] {
                volume.include(body.point(x, height, z));
            }
        }
    }
    Near {
        authored: scene
            .world()
            .reaches(volume, |face| stops_vehicle(face.material_flags)),
        terrain: scene.environment().is_some_and(|environment| {
            !environment.lies_below(volume, body.point(0., low, 0.), body.basis[1])
        }),
    }
}

/// First obstructing hit as a ray fraction and a normal facing the ray start.
/// A failed or missing query is no evidence of a wall; wheel contacts own the
/// terminal report for uncovered terrain.
fn obstruction(scene: &CollisionScene, near: Near, start: Vec3, end: Vec3) -> Option<(f64, Vec3)> {
    let delta = end - start;
    let blocks = |face: &Triangle| {
        let [a, b, c] = face.vertices;
        let normal = (b - a).cross(c - a);
        let normal = normal * (1. / normal.length());
        let facing = if normal.dot(delta) > 0. { -1. } else { 1. };
        stops_vehicle(face.material_flags) && !drivable(normal * facing, delta)
    };
    let mut authored = None;
    if near.authored {
        authored = scene
            .world()
            .ballistic_filtered(start, delta, Vec3::default(), 1., blocks)
            .ok()
            .flatten()
            .map(|(_, hit)| (hit.fraction, hit.normal));
    }
    if let Some(environment) = scene.environment().filter(|_| near.terrain) {
        if let Ok(TerrainTrace::Hit { hit }) = environment.raycast(start, end) {
            // Geometry behind the ground surface is buried, not in front of a hull.
            if authored.is_none_or(|(first, _)| hit.fraction < first) {
                return (!drivable(hit.normal, delta)).then_some((hit.fraction, hit.normal));
            }
        }
    }
    authored
}

fn contacts(scene: &CollisionScene, body: &Body, near: Near) -> Vec<Contact> {
    if !near.authored && !near.terrain {
        return Vec::new();
    }
    let Extents {
        half_width,
        back,
        front,
    } = body.extents;
    let mut found = Vec::new();
    for height in PROBE_HEIGHTS {
        let point = |x: f64, z: f64| body.point(x, height, z);
        // Returns the free part of the lane, from its start to its hull edge.
        let mut probe = |from: [f64; 2], to: [f64; 2]| {
            let (start, end) = (point(from[0], from[1]), point(to[0], to[1]));
            let Some((fraction, normal)) = obstruction(scene, near, start, end) else {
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

/// Slope which the source's direction probe still accepts.
const MAX_PROBE_SLOPE: f64 = 0.55;

/// Whether the hull, turned on the spot by `turn`, could advance by `reach`:
/// no wall before its front edge and no drop or climb at the end.
pub fn path_clear(scene: &CollisionScene, body: &Body, turn: f64, reach: f64) -> bool {
    let (sine, cosine) = turn.sin_cos();
    let [right, up, forward] = body.basis;
    let body = Body {
        basis: [
            right * cosine - forward * sine,
            up,
            right * sine + forward * cosine,
        ],
        extents: Extents {
            back: 0.,
            front: body.extents.front + reach,
            ..body.extents
        },
        ..*body
    };
    let Extents {
        half_width, front, ..
    } = body.extents;
    let near = near(scene, &body);
    let walled = (near.authored || near.terrain)
        && PROBE_HEIGHTS.iter().any(|&height| {
            lanes([-half_width, half_width]).any(|x| {
                let ends = [0., front].map(|z| body.point(x, height, z));
                obstruction(scene, near, ends[0], ends[1]).is_some()
            })
        });
    let end = body.point(0., 0., reach);
    let slope = scene
        .environment()
        .and_then(|environment| environment.query(end.0[0], end.0[2]).ok()?.terrain)
        .map(|ground| (ground.height - body.origin.0[1]) / reach);
    !walled && slope.is_some_and(|slope| slope.abs() <= MAX_PROBE_SLOPE)
}

/// Separation from the scenery after one step of `seconds`, or None when clear.
pub fn resolve(scene: &CollisionScene, body: &Body, seconds: f64) -> Option<Response> {
    let mut contacts = contacts(scene, body, near(scene, body));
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::shot_geometry::Pose;

    #[test]
    fn the_open_ground_shortcut_never_changes_a_contact() {
        // One large authored face at Y = 1.5 and flat terrain at Y = 0.
        let scene = crate::collision::tests::flat_scene(1.5);
        let everything = Near {
            authored: true,
            terrain: true,
        };
        let mut seed = 7_u64;
        let mut random = |low: f64, high: f64| {
            seed = seed
                .wrapping_mul(6_364_136_223_846_793_005)
                .wrapping_add(1_442_695_040_888_963_407);
            low + (high - low) * (seed >> 40) as f64 / (1_u64 << 24) as f64
        };
        let (mut skipped, mut touched) = (0, 0);
        for _ in 0..2_000 {
            let pose = Pose {
                position: Vec3([random(20., 80.), random(-1.5, 3.), random(20., 80.)]),
                yaw: random(-3., 3.),
                pitch: random(-1.2, 1.2),
                roll: random(-1.2, 1.2),
                turret_yaw: 0.,
                gun_pitch: 0.,
            };
            let body = Body {
                origin: pose.position,
                basis: [[1., 0., 0.], [0., 1., 0.], [0., 0., 1.]]
                    .map(|axis| pose.vector(Vec3(axis))),
                velocity: [0.; 2],
                yaw_rate: 0.,
                extents: Extents {
                    half_width: 0.9,
                    back: 1.6,
                    front: 1.9,
                },
            };
            let near = near(&scene, &body);
            let summary = |near| {
                contacts(&scene, &body, near)
                    .into_iter()
                    .map(|contact| (contact.normal, contact.depth))
                    .collect::<Vec<_>>()
            };
            let full = summary(everything);
            assert_eq!(summary(near), full, "{pose:?}");
            skipped += usize::from(!near.authored || !near.terrain);
            touched += usize::from(!full.is_empty());
        }
        assert!(skipped > 200 && touched > 200, "{skipped} {touched}");
    }
}
