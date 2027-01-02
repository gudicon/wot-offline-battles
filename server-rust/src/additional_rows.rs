//! Fresh SwayCompensator rows: f8e5f0/f8ebd0 and f8e34e translation locks.
use crate::{
    body::lifecycle::RigidBody,
    orientation,
    simulation::Constraint,
    solver::{
        Error, mixed::MixedSurfaceConstraint, passes::PassSettings, prepare::Correction,
        surface::SurfaceConstraint,
    },
    suspension::SpringMount,
};

#[derive(Clone, Copy, Debug)]
pub struct Settings {
    /// Effective Vehicle mode +b8..+d0, independent of the Python projection.
    pub collision_extend: f32,
    pub stiffness0: f32,
    pub stiffness1: f32,
    pub damping: f32,
    pub max_pitch: f32,
    pub max_roll: f32,
    pub restitution: f32,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Plane {
    pub point: [f32; 3],
    pub normal: [f32; 3],
}

fn dot(a: [f32; 3], b: [f32; 3]) -> f32 {
    ((a[1] * b[1]) + (a[0] * b[0])) + (a[2] * b[2])
}
fn cross(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}
fn angle(y: f32, x: f32) -> Result<f32, Error> {
    if y.abs() < 0.0001 && x.abs() < 0.0001 {
        Ok(0.)
    } else {
        Ok(-orientation::atan2_profile(y, x)?)
    }
}

/// Return native cache identities alongside rows; absent pitch/roll identities
/// must publish zero at acceptance instead of retaining old impulses.
pub fn angular(
    body: usize,
    core: &RigidBody,
    helper: &RigidBody,
    config: Settings,
    caches: [f32; 3],
    settings: PassSettings,
) -> Result<Vec<(usize, Constraint)>, Error> {
    let mut rows = Vec::with_capacity(3);
    let mut append = |slot: usize, axis: [f32; 3], correction, lower, upper| {
        rows.push((
            slot,
            Constraint::MixedSurface(MixedSurfaceConstraint {
                body,
                coefficients: [0., 0., 0., axis[0], axis[1], axis[2]],
                inverse_dt: settings.inverse_dt(),
                softness: 0.,
                cached_impulse: caches[slot],
                correction,
                lower,
                upper,
            }),
        ));
    };
    append(
        0,
        helper.frame.basis[1],
        Correction::None,
        -f32::MAX,
        f32::MAX,
    );
    let pitch = angle(
        dot(helper.frame.basis[2], core.frame.basis[1]),
        dot(helper.frame.basis[2], core.frame.basis[2]),
    )?;
    let roll = angle(
        dot(helper.frame.basis[1], core.frame.basis[0]),
        dot(helper.frame.basis[1], core.frame.basis[1]),
    )?;
    for (slot, angle, threshold, axis) in [
        (1, pitch, config.max_pitch, helper.frame.basis[0]),
        (2, roll, config.max_roll, helper.frame.basis[2]),
    ] {
        if ![angle, threshold, config.restitution]
            .into_iter()
            .all(f32::is_finite)
        {
            return Err(Error::NonFiniteInput);
        }
        if angle.abs() > threshold {
            append(
                slot,
                axis,
                Correction::Position {
                    factor: config.restitution,
                    deadzone: 0.,
                    error: -(dot(core.angular_velocity, axis) * settings.dt()),
                },
                if angle > 0. { 0. } else { -f32::MAX },
                if angle > 0. { f32::MAX } else { 0. },
            );
        }
    }
    Ok(rows)
}

#[derive(Clone, Copy, Debug)]
pub struct Wheel {
    pub center: [f32; 3],
    pub mount: SpringMount,
    pub plane: Option<Plane>,
    pub cache: f32,
}

pub fn spring(
    body: usize,
    core: &RigidBody,
    helper: &RigidBody,
    wheel: Wheel,
    config: Settings,
    settings: PassSettings,
) -> Result<SurfaceConstraint, Error> {
    let Wheel {
        center: wheel_center,
        mount,
        plane,
        cache,
    } = wheel;
    let up = helper.frame.basis[1];
    let anchor = crate::suspension::transform_mount(mount.local_mount, &helper.frame)?;
    let plane = plane.unwrap_or_else(|| Plane {
        point: std::array::from_fn(|i| {
            wheel_center[i] - core.frame.basis[1][i] * (config.collision_extend + mount.radius)
        }),
        normal: core.frame.basis[1],
    });
    let alignment = dot(plane.normal, up);
    let normal = if alignment >= f32::from_bits(0x3f3504f3) {
        plane.normal
    } else if alignment < f32::from_bits(0xbf7fbe77) {
        up
    } else {
        let c = cross(plane.normal, up);
        let c = cross(up, c);
        orientation::normalize(std::array::from_fn(|i| up[i] + c[i]))?
    };
    let delta = std::array::from_fn(|i| plane.point[i] - anchor[i]);
    let distance = dot(normal, delta) / dot(normal, up);
    let intersection: [f32; 3] = std::array::from_fn(|i| anchor[i] + up[i] * distance);
    let displacement = std::array::from_fn(|i| anchor[i] - intersection[i]);
    let desired =
        (mount.rest_compression + (mount.penetration + mount.clearance)) + config.collision_extend;
    let residual = desired - dot(up, displacement);
    let stiffness = if residual > 0. {
        (((config.stiffness1 * mount.spring.stiffness1) * residual)
            + (config.stiffness0 * mount.spring.stiffness0))
            * mount.spring.factor
    } else {
        (mount.spring.factor * config.stiffness0) * mount.spring.stiffness0
    };
    let spring_dt = settings.dt() * stiffness;
    let softness = 1. / (spring_dt + (config.damping * mount.damping));
    let axis = up.map(|v| -v);
    let error = ((axis[0] * displacement[0]) + (axis[1] * displacement[1]))
        + (axis[2] * displacement[2])
        + desired;
    let factor = spring_dt * softness;
    if !normal
        .into_iter()
        .chain(anchor)
        .chain([softness, error, factor, cache])
        .all(f32::is_finite)
    {
        return Err(Error::UndefinedResult);
    }
    Ok(SurfaceConstraint {
        body,
        axis,
        anchor,
        inverse_dt: settings.inverse_dt(),
        softness,
        cached_impulse: cache,
        correction: Correction::Position {
            factor,
            deadzone: 0.,
            error,
        },
        lower: -f32::MAX,
        upper: f32::MAX,
    })
}

pub fn translation(
    body: usize,
    helper: &RigidBody,
    caches: [f32; 3],
    settings: PassSettings,
) -> [Constraint; 3] {
    std::array::from_fn(|i| {
        Constraint::Surface(SurfaceConstraint {
            body,
            axis: helper.frame.basis[i],
            anchor: helper.frame.center,
            inverse_dt: settings.inverse_dt(),
            softness: 0.,
            cached_impulse: caches[i],
            correction: Correction::None,
            lower: -f32::MAX,
            upper: f32::MAX,
        })
    })
}
