//! Ram damage between two hulls, ported from the working tank_collision.py and
//! the contact-armour probe of battle_runtime.py.
//!
//! Only horizontal closing speed along the first-impact face is impact energy.
//! One impact deals damage once: the episode stays armed until the hulls part.
//! A driver's Controlled Impact counts while his own vehicle moves.
use crate::{
    geometry::Vec3,
    hull_contact::{Body, axes, dot},
    shot_geometry::Pose,
    target::Target,
};
use serde::Serialize;

const KINETIC_FACTOR: f64 = 0.5;
const HE_DAMAGE_FACTOR: f64 = 0.5;
const ARMOR_ABSORPTION_FACTOR: f64 = 1.1;
/// The product's temporary scale on final health loss, as in the source.
const DAMAGE_COEFFICIENT: f64 = 0.25;

/// First horizontal impact face of an overlapping pair, pointing from `b` to
/// `a`. It sweeps the overlap backward; the shortest separation axis can turn
/// from front to side after a deep step.
pub fn impact_normal(a: &Body, b: &Body) -> Option<[f64; 2]> {
    let (axes_a, axes_b) = (axes(a.yaw), axes(b.yaw));
    let delta = [a.position[0] - b.position[0], a.position[2] - b.position[2]];
    let relative = [a.velocity[0] - b.velocity[0], a.velocity[1] - b.velocity[1]];
    let mut best: Option<(f64, [f64; 2])> = None;
    for axis in axes_a.into_iter().chain(axes_b) {
        let radius = [(a.shape, axes_a), (b.shape, axes_b)]
            .into_iter()
            .map(|(shape, own)| {
                shape.half_width * dot(axis, own[0]).abs()
                    + shape.half_length * dot(axis, own[1]).abs()
            })
            .sum::<f64>();
        let distance = dot(delta, axis);
        if radius - distance.abs() <= 0. {
            return None;
        }
        let speed = dot(relative, axis);
        if speed.abs() <= 1e-9 {
            continue;
        }
        let (age, normal) = if speed > 0. {
            ((radius + distance) / speed, axis.map(|value| -value))
        } else {
            ((radius - distance) / -speed, axis)
        };
        if age >= -1e-9 && best.is_none_or(|(first, _)| age < first - 1e-9) {
            best = Some((age.max(0.), normal));
        }
    }
    // Past the other centre the entry side is ambiguous.
    best.map(|(_, normal)| normal)
        .filter(|&normal| dot(normal, delta) > 1e-9)
}

fn corners(body: &Body) -> [[f64; 2]; 4] {
    let [right, forward] = axes(body.yaw);
    [[-1., -1.], [1., -1.], [1., 1.], [-1., 1.]].map(|[x, z]| {
        [0, 1].map(|axis| {
            body.position[axis * 2]
                + x * body.shape.half_width * right[axis]
                + z * body.shape.half_length * forward[axis]
        })
    })
}

/// Mean vertex of the convex overlap of two hull rectangles.
pub fn overlap_point(a: &Body, b: &Body) -> Option<[f64; 2]> {
    let mut polygon = corners(a).to_vec();
    let clip = corners(b);
    for index in 0..4 {
        let (start, end) = (clip[index], clip[(index + 1) % 4]);
        let edge = [end[0] - start[0], end[1] - start[1]];
        let side = |p: [f64; 2]| edge[0] * (p[1] - start[1]) - edge[1] * (p[0] - start[0]);
        let mut previous = *polygon.last()?;
        let mut output = Vec::new();
        for current in polygon {
            let inside = side(current) >= -1e-7;
            if inside != (side(previous) >= -1e-7) {
                let segment = [current[0] - previous[0], current[1] - previous[1]];
                let denominator = segment[0] * edge[1] - segment[1] * edge[0];
                output.push(if denominator.abs() <= 1e-12 {
                    current
                } else {
                    let ratio = ((start[0] - previous[0]) * edge[1]
                        - (start[1] - previous[1]) * edge[0])
                        / denominator;
                    [0, 1].map(|axis| previous[axis] + ratio * segment[axis])
                });
            }
            if inside {
                output.push(current);
            }
            previous = current;
        }
        polygon = output;
    }
    let count = polygon.len() as f64;
    (!polygon.is_empty())
        .then(|| [0, 1].map(|axis| polygon.iter().map(|p| p[axis]).sum::<f64>() / count))
}

/// Health loss of both vehicles for one closing speed and contact armour.
/// `bonuses` are the drivers' shares; each weakens the own loss and adds to the other.
pub fn damage(closing: f64, masses_kg: [f64; 2], armor: [f64; 2], bonuses: [f64; 2]) -> [u32; 2] {
    let tonnes = masses_kg.map(|mass| mass * 0.001);
    let combined = tonnes[0] + tonnes[1];
    if combined <= 0. || closing <= 0. {
        return [0; 2];
    }
    let potential = KINETIC_FACTOR * combined * closing * closing;
    [0, 1].map(|body| {
        let share = potential * (tonnes[1 - body] / combined);
        let raw = HE_DAMAGE_FACTOR * share - ARMOR_ABSORPTION_FACTOR * armor[body];
        let skill = (1. - bonuses[body]) * (1. + bonuses[1 - body]);
        (raw.max(0.) * skill * DAMAGE_COEFFICIENT) as u32
    })
}

/// Two hulls touching after one physical step, before their response.
#[derive(Clone, Copy, Debug)]
pub struct Touch {
    pub bodies: [Body; 2],
    pub poses: [Pose; 2],
}

#[derive(Clone, Copy, Debug, Serialize)]
pub struct Loss {
    pub vehicle_id: u32,
    pub armor: f64,
    pub damage: u32,
    pub health: u32,
    pub revision: u64,
}

#[derive(Clone, Debug, Serialize)]
pub struct Ram {
    pub closing_speed: f64,
    pub position: Vec3,
    pub vehicles: [Loss; 2],
}

/// One pair's damaging contact, armed until the hulls separate.
#[derive(Clone, Copy, Debug, Default)]
pub struct Episode {
    armed: bool,
}

impl Episode {
    /// Observe one physical step. `touch` is absent once the hulls are apart.
    pub fn observe(&mut self, touch: Option<Touch>, vehicles: [&mut Target; 2]) -> Option<Ram> {
        let Some(Touch { bodies, poses }) = touch else {
            self.armed = false;
            return None;
        };
        // An infinite mass is a faulted hull which no session integrates.
        if self.armed
            || vehicles.iter().any(|vehicle| !vehicle.alive())
            || bodies.iter().any(|body| !body.mass.is_finite())
        {
            return None;
        }
        let [a, b] = &bodies;
        let normal = impact_normal(a, b)?;
        let closing = -dot(
            [a.velocity[0] - b.velocity[0], a.velocity[1] - b.velocity[1]],
            normal,
        );
        let [x, z] = overlap_point(a, b)?;
        let low = (a.position[1] + a.shape.lower).max(b.position[1] + b.shape.lower);
        let high = (a.position[1] + a.shape.upper).min(b.position[1] + b.shape.upper);
        let position = Vec3([x, (low + high) * 0.5, z]);
        // Without a structural plate at the contact there is nothing to weigh
        // the blow against. The source refuses to guess one.
        let armor = [
            vehicles[0].contact_armor(poses[0], position, normal)?,
            vehicles[1].contact_armor(poses[1], position, normal.map(|axis| -axis))?,
        ];
        let bonuses = [0, 1].map(|index| {
            if bodies[index].velocity == [0.; 2] {
                0.
            } else {
                vehicles[index].ram_bonus()
            }
        });
        let lined = [0, 1].map(|index| armor[index] * vehicles[index].spall());
        let losses = damage(closing, [a.mass, b.mass], lined, bonuses);
        if losses == [0; 2] {
            return None;
        }
        self.armed = true;
        let [first, second] = vehicles;
        Some(Ram {
            closing_speed: closing,
            position,
            vehicles: [
                first.rammed(losses[0], armor[0]),
                second.rammed(losses[1], armor[1]),
            ],
        })
    }
}
