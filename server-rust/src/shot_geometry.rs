//! Port of the working #1513 adapter's shot_geometry.py transforms.
//! Inputs are explicit descriptor mounts and the current stabilised model pose,
//! not the physical COM or a guessed muzzle offset. This does not admit a shot.
use crate::geometry::Vec3;
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Mounts {
    pub hull_position: Vec3,
    pub turret_positions: Vec<Vec3>,
    pub gun_position: Vec3,
}

#[derive(Clone, Copy, Debug, Default, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Pose {
    pub position: Vec3,
    /// Hull yaw, pitch and roll, followed by relative turret yaw and gun pitch.
    /// BigWorld gun pitch is negative when raising the barrel.
    pub yaw: f64,
    pub pitch: f64,
    pub roll: f64,
    pub turret_yaw: f64,
    pub gun_pitch: f64,
}

pub(crate) fn rotate_x(v: Vec3, angle: f64) -> Vec3 {
    let (s, c) = angle.sin_cos();
    Vec3([v.0[0], c * v.0[1] - s * v.0[2], s * v.0[1] + c * v.0[2]])
}

pub(crate) fn rotate_y(v: Vec3, angle: f64) -> Vec3 {
    let (s, c) = angle.sin_cos();
    Vec3([c * v.0[0] + s * v.0[2], v.0[1], -s * v.0[0] + c * v.0[2]])
}

fn rotate_z(v: Vec3, angle: f64) -> Vec3 {
    let (s, c) = angle.sin_cos();
    Vec3([c * v.0[0] - s * v.0[1], s * v.0[0] + c * v.0[1], v.0[2]])
}

impl Pose {
    fn validate(self) -> Result<(), &'static str> {
        if !self.position.finite()
            || ![
                self.yaw,
                self.pitch,
                self.roll,
                self.turret_yaw,
                self.gun_pitch,
            ]
            .iter()
            .all(|v| v.is_finite())
        {
            return Err("non-finite gun pose");
        }
        Ok(())
    }

    /// Hull angles of BigWorld right/up/forward rows; the gun stays centred.
    pub(crate) fn from_basis(position: Vec3, basis: [[f32; 3]; 3]) -> Self {
        let [right, up, forward] = basis.map(|row| row.map(f64::from));
        Self {
            position,
            yaw: forward[0].atan2(forward[2]),
            pitch: (-forward[1]).atan2(forward[0].hypot(forward[2])),
            roll: right[1].atan2(up[1]),
            turret_yaw: 0.,
            gun_pitch: 0.,
        }
    }

    pub fn vector(self, v: Vec3) -> Vec3 {
        rotate_y(rotate_x(rotate_z(v, self.roll), self.pitch), self.yaw)
    }

    pub(crate) fn inverse_vector(self, v: Vec3) -> Vec3 {
        rotate_z(rotate_x(rotate_y(v, -self.yaw), -self.pitch), -self.roll)
    }

    /// Inverse Ry * Rx * Rz, matching the existing server's aiming geometry.
    pub fn local_angles(self, direction: Vec3) -> Result<[f64; 2], &'static str> {
        self.validate()?;
        let local = self.inverse_vector(direction);
        let length = local.length();
        if !local.finite() || !length.is_finite() || length <= 1e-12 {
            return Err("invalid world gun direction");
        }
        let v = Vec3(local.0.map(|value| value / length));
        let horizontal = (v.0[0] * v.0[0] + v.0[2] * v.0[2]).sqrt();
        Ok([v.0[0].atan2(v.0[2]), -v.0[1].atan2(horizontal.max(1e-12))])
    }
}

impl Mounts {
    fn offsets(&self, index: usize) -> Result<Vec3, &'static str> {
        let turret = self
            .turret_positions
            .get(index)
            .ok_or("missing turret mount")?;
        if !self.hull_position.finite() || !turret.finite() || !self.gun_position.finite() {
            return Err("non-finite gun mount");
        }
        Ok(self.hull_position + *turret)
    }

    /// Physical pivot always uses turretPositions[0], independently of the
    /// active mount used by computeBarrelLocalPoint's barrel-water contract.
    pub fn shot(&self, pose: Pose) -> Result<(Vec3, Vec3), &'static str> {
        pose.validate()?;
        let offset = self.offsets(0)?;
        let origin =
            pose.position + pose.vector(offset + rotate_y(self.gun_position, pose.turret_yaw));
        let direction = pose.vector(rotate_y(
            rotate_x(Vec3([0., 0., 1.]), pose.gun_pitch),
            pose.turret_yaw,
        ));
        if !origin.finite() || !direction.finite() {
            return Err("non-finite gun transform");
        }
        Ok((origin, direction))
    }

    /// Endpoint uses explicit gun hit-tester bbox maximum Z, not a launch origin.
    pub fn barrel(
        &self,
        pose: Pose,
        active_mount: usize,
        maximum_z: f64,
    ) -> Result<Vec3, &'static str> {
        pose.validate()?;
        self.offsets(active_mount)?;
        if !maximum_z.is_finite() {
            return Err("non-finite barrel bound");
        }
        let local = rotate_x(Vec3([0., 0., maximum_z]), pose.gun_pitch) + self.gun_position;
        let local = (rotate_y(local, pose.turret_yaw) + self.turret_positions[active_mount])
            + self.hull_position;
        let world = pose.position + pose.vector(local);
        if !world.finite() {
            return Err("non-finite barrel transform");
        }
        Ok(world)
    }
}
