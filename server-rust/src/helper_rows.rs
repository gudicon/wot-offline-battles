//! Native Anchor/Rail descriptor production before the intermediate callbacks.
use crate::{
    body::lifecycle::RigidBody,
    solver::{Error, passes::PassSettings, prepare::Correction, surface::SurfaceConstraint},
};

#[derive(Clone, Copy, Debug)]
pub struct YawSettings {
    /// Chassis mode +0x1c0/+0x1c4/+0x1c8/+0x1cc/+0x1d0.
    pub stiffness: f32,
    pub damping: f32,
    pub restitution: f32,
    pub engagement_threshold: f32,
    pub direct_threshold: f32,
}

#[derive(Clone, Copy, Debug)]
pub struct GimletControl {
    pub motor_enabled: bool,
    pub any_brake: bool,
    pub idle_predicate: bool,
    pub core_mode: u32,
    pub requested: u32,
    pub chassis_flag_111: bool,
    pub chassis_yaw: f32,
    pub vehicle_flag_730: bool,
}

#[derive(Clone, Copy, Debug)]
pub struct RotationMaterial {
    pub rotation_factor: f32,
    /// Selected Chassis +0x18 + firmness*4, not cached Chassis +0x14.
    pub category_factor: f32,
}

#[derive(Clone, Copy, Debug)]
pub struct GimletSettings {
    /// Helper +0xc/+0x10, distinct from its thirteen callback coefficients.
    pub push_when_moving: f32,
    pub push_on_spot: f32,
    pub yaw: YawSettings,
    pub full_mass: f32,
    /// Required only in the ordinary branch; aiming bypasses material lookup.
    pub material: Option<RotationMaterial>,
}

/// Gimlet 0xf974c4..0xf97774. Registration immediately invokes its callback;
/// callers must publish those initial bounds before solving this descriptor.
pub fn gimlet(
    core_index: usize,
    core: &RigidBody,
    control: GimletControl,
    selected: GimletSettings,
    cache: f32,
    settings: PassSettings,
) -> Result<Option<crate::solver::mixed::MixedSurfaceConstraint>, Error> {
    use crate::solver::{mixed::MixedSurfaceConstraint, prepare::Correction};
    if !control.motor_enabled
        || control.any_brake
        || control.idle_predicate
        || control.core_mode == 2
    {
        return Ok(None);
    }
    let finite = |values: &[f32]| {
        if values.iter().all(|v| v.is_finite()) {
            Ok(())
        } else {
            Err(Error::NonFiniteInput)
        }
    };
    let aiming = if control.chassis_flag_111 {
        finite(&[control.chassis_yaw, selected.yaw.engagement_threshold])?;
        selected.yaw.engagement_threshold > control.chassis_yaw.abs() && !control.vehicle_flag_730
    } else {
        false
    };
    let (factor, softness, target) = if aiming {
        finite(&[selected.yaw.direct_threshold])?;
        if selected.yaw.direct_threshold > control.chassis_yaw.abs() {
            finite(&[selected.yaw.restitution])?;
            (selected.yaw.restitution, 0., control.chassis_yaw)
        } else {
            finite(&[
                selected.yaw.stiffness,
                selected.yaw.damping,
                selected.full_mass,
            ])?;
            let spring = (selected.yaw.stiffness * selected.full_mass) * settings.dt();
            let damping = selected.yaw.damping * selected.full_mass;
            let softness = 1. / (damping + spring);
            (spring * softness, softness, control.chassis_yaw)
        }
    } else {
        let material = selected.material.ok_or(Error::MissingMaterial)?;
        finite(&[material.rotation_factor, material.category_factor])?;
        let push = if control.requested & 0xc == 0 {
            0.
        } else if control.requested & 3 != 0 {
            selected.push_when_moving
        } else {
            selected.push_on_spot
        };
        finite(&[push])?;
        let mut sign = if control.requested & 2 != 0 { 1. } else { -1. };
        if control.requested & 8 != 0 {
            sign = -sign;
        }
        let rotation = material.rotation_factor * material.category_factor;
        (1., 0., ((rotation * push) * sign) * settings.dt())
    };
    finite(&core.frame.basis[1])?;
    finite(&[cache])?;
    if ![factor, softness, target].into_iter().all(f32::is_finite) {
        return Err(Error::UndefinedResult);
    }
    Ok(Some(MixedSurfaceConstraint {
        body: core_index,
        coefficients: [
            0.,
            0.,
            0.,
            core.frame.basis[1][0],
            core.frame.basis[1][1],
            core.frame.basis[1][2],
        ],
        inverse_dt: settings.inverse_dt(),
        softness,
        cached_impulse: cache,
        correction: Correction::Position {
            factor,
            deadzone: 0.,
            error: -target,
        },
        lower: 0.,
        upper: 0.,
    }))
}

#[derive(Clone, Copy, Debug)]
pub struct RailGeometry {
    pub clearance: f32,
    pub penetration: f32,
    pub com_friction_y_offset: f32,
}

impl RailGeometry {
    pub fn read(mode: &serde_json::Value) -> Result<Self, Error> {
        use crate::engine_settings::scalar;
        let chassis = mode.get("chassis").ok_or(Error::MissingMaterial)?;
        Ok(Self {
            clearance: scalar(chassis, "clearance")?,
            penetration: scalar(chassis, "wheelPenetration")?,
            com_friction_y_offset: scalar(mode, "comFrictionYOffs")?,
        })
    }
}

/// Rail 0xf977f0..0xf97911. The current full-vehicle COM is the anchor origin;
/// the native +0x610 flag skips all selected offset fields when set.
pub fn rail(
    core_index: usize,
    core: &RigidBody,
    center_of_mass: [f32; 3],
    flag_610: bool,
    geometry: RailGeometry,
    cache: f32,
    settings: PassSettings,
) -> Result<SurfaceConstraint, Error> {
    let mut anchor = center_of_mass;
    if !flag_610 {
        if ![
            geometry.clearance,
            geometry.penetration,
            geometry.com_friction_y_offset,
        ]
        .into_iter()
        .all(f32::is_finite)
        {
            return Err(Error::NonFiniteInput);
        }
        let distance = geometry.penetration + geometry.clearance;
        for (coordinate, up) in anchor.iter_mut().zip(core.frame.basis[1]) {
            *coordinate -= (up * distance) * geometry.com_friction_y_offset;
        }
    }
    let row = SurfaceConstraint {
        body: core_index,
        axis: core.frame.basis[0],
        anchor,
        inverse_dt: settings.inverse_dt(),
        softness: 0.,
        cached_impulse: cache,
        correction: Correction::None,
        lower: -f32::MAX,
        upper: f32::MAX,
    };
    if !row
        .axis
        .into_iter()
        .chain(row.anchor)
        .chain([cache])
        .all(f32::is_finite)
    {
        return Err(Error::NonFiniteInput);
    }
    Ok(row)
}

#[derive(Clone, Copy, Debug)]
pub struct AnchorControl {
    pub motor_enabled: bool,
    pub motor_power_factor: f32,
    pub core_mode: u32,
    pub requested: u32,
    /// Result of Vehicle virtual +0x34, independent of the raw input bits.
    pub idle_predicate: bool,
}

pub fn anchor_active(control: AnchorControl) -> Result<bool, Error> {
    let effective = if control.core_mode > 0 {
        control.requested & 0xc
    } else {
        control.requested
    };
    if control.motor_enabled && !control.motor_power_factor.is_finite() {
        return Err(Error::NonFiniteInput);
    }
    Ok(!control.motor_enabled
        || control.motor_power_factor < 0.001_f32
        || effective == 0
        || control.idle_predicate)
}

/// Anchor 0xf96f46..0xf97085. The callback factor receives current absolute
/// forward speed only when a row is admitted; an inactive helper keeps it.
pub fn anchor(
    core_index: usize,
    core: &RigidBody,
    center_of_mass: [f32; 3],
    control: AnchorControl,
    cache: f32,
    settings: PassSettings,
) -> Result<Option<(SurfaceConstraint, f32)>, Error> {
    if !anchor_active(control)? {
        return Ok(None);
    }
    let v = core.linear_velocity;
    let axis = core.frame.basis[2];
    if !v.into_iter().chain(axis).all(f32::is_finite) {
        return Err(Error::NonFiniteInput);
    }
    let speed = (((v[1] * axis[1]) + (v[0] * axis[0])) + (v[2] * axis[2])).abs();
    if !speed.is_finite() {
        return Err(Error::UndefinedResult);
    }
    if speed <= 0.0001_f32 {
        return Ok(None);
    }
    if !center_of_mass
        .into_iter()
        .chain([cache])
        .all(f32::is_finite)
    {
        return Err(Error::NonFiniteInput);
    }
    Ok(Some((
        SurfaceConstraint {
            body: core_index,
            axis,
            anchor: center_of_mass,
            inverse_dt: settings.inverse_dt(),
            softness: 0.,
            cached_impulse: cache,
            correction: Correction::None,
            lower: -f32::MAX,
            upper: f32::MAX,
        },
        speed,
    )))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::orientation::FrameState;

    fn core() -> RigidBody {
        RigidBody::new(
            FrameState {
                basis: [[1., 0., 0.], [0., 1., 0.], [0., 0., 1.]],
                center: [0.; 3],
                local_inverse_inertia: [[1., 0., 0.], [0., 1., 0.], [0., 0., 1.]],
                normalization_count: 0,
            },
            1.,
            [0., 0., 2.],
            [0.; 3],
            false,
        )
        .unwrap()
    }

    #[test]
    fn inactive_paths_do_not_read_unowned_numeric_fields() {
        let pass = PassSettings::from_owner(0.02, 1, 2).unwrap();
        let body = core();
        let mut control = AnchorControl {
            motor_enabled: true,
            motor_power_factor: 1.,
            core_mode: 0,
            requested: 1,
            idle_predicate: false,
        };
        assert!(
            anchor(0, &body, [f32::NAN; 3], control, f32::NAN, pass)
                .unwrap()
                .is_none()
        );
        control.motor_enabled = false;
        control.motor_power_factor = f32::NAN;
        assert!(
            anchor(0, &body, [0.; 3], control, 0., pass)
                .unwrap()
                .is_some()
        );
        let skipped = RailGeometry {
            clearance: f32::NAN,
            penetration: f32::NAN,
            com_friction_y_offset: f32::NAN,
        };
        assert_eq!(
            rail(0, &body, [3., 4., 5.], true, skipped, 0., pass)
                .unwrap()
                .anchor,
            [3., 4., 5.]
        );
        assert!(rail(0, &body, [0.; 3], false, skipped, 0., pass).is_err());
    }

    #[test]
    fn gimlet_reads_only_the_admitted_branch_resources() {
        let pass = PassSettings::from_owner(0.02, 1, 2).unwrap();
        let body = core();
        let mut control = GimletControl {
            motor_enabled: false,
            any_brake: false,
            idle_predicate: false,
            core_mode: 0,
            requested: 4,
            chassis_flag_111: false,
            chassis_yaw: f32::NAN,
            vehicle_flag_730: false,
        };
        let mut selected = GimletSettings {
            push_when_moving: f32::NAN,
            push_on_spot: f32::NAN,
            yaw: YawSettings {
                stiffness: f32::NAN,
                damping: f32::NAN,
                restitution: 0.5,
                engagement_threshold: 0.2,
                direct_threshold: 0.1,
            },
            full_mass: f32::NAN,
            material: None,
        };
        assert!(
            gimlet(0, &body, control, selected, f32::NAN, pass)
                .unwrap()
                .is_none()
        );
        control.motor_enabled = true;
        assert!(matches!(
            gimlet(0, &body, control, selected, 0., pass),
            Err(Error::MissingMaterial)
        ));
        control.chassis_flag_111 = true;
        control.chassis_yaw = 0.05;
        assert!(
            gimlet(0, &body, control, selected, 0., pass)
                .unwrap()
                .is_some()
        );
        control.chassis_yaw = 0.15;
        selected.full_mass = 1.;
        selected.yaw.stiffness = 0.;
        selected.yaw.damping = 0.;
        assert!(matches!(
            gimlet(0, &body, control, selected, 0., pass),
            Err(Error::UndefinedResult)
        ));
    }
}
