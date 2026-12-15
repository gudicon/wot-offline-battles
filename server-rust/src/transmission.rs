//! Vehicle motor/wheel coupling at 0xf8de60, called after chassis constraints
//! at 0xf91870..0xf91877. Planner control records are explicit inputs.
use crate::solver::{
    Error, Limits,
    mixed::{MixedPairConstraint, MixedSurfaceConstraint},
    passes::PassSettings,
    prepare::Correction,
};

#[derive(Clone, Copy, Debug)]
pub struct Control {
    /// Native side record +0. Exact zero disconnects this wheel.
    pub ratio: f32,
    /// Native side record +4. The descriptor carries +/- this value, while
    /// its explicit storage flag 2 dispatches an unbounded ordinary pair row.
    pub torque_limit: f32,
    pub brake: f32,
    pub brake_flag: bool,
}

/// 0xf8738d..0xf87448: brake resistance couples the wheel axle to the core.
/// The numeric brake field is distinct from the record's persistent flag.
pub fn brake_row(
    core: usize,
    wheel: Wheel,
    control: Control,
    cached_impulse: f32,
    settings: PassSettings,
) -> Result<Option<MixedPairConstraint>, Error> {
    if ![control.brake, cached_impulse]
        .into_iter()
        .chain(wheel.axis)
        .all(f32::is_finite)
    {
        return Err(Error::NonFiniteInput);
    }
    if control.brake <= 0. {
        return Ok(None);
    }
    if core == wheel.body {
        return Err(Error::SameBody);
    }
    let mut coefficients = [0.; 12];
    coefficients[3..6].copy_from_slice(&wheel.axis);
    coefficients[9..12].copy_from_slice(&wheel.axis);
    Ok(Some(MixedPairConstraint {
        body_a: core,
        body_b: wheel.body,
        coefficients,
        inverse_dt: settings.inverse_dt(),
        softness: 0.,
        cached_impulse,
        correction: Correction::None,
        limits: Limits::Bounded {
            lower: -control.brake,
            upper: control.brake,
        },
    }))
}

/// 0xf87452..0xf874e0: alternative to a positive core/wheel brake.
/// The static angular row starts with zero limits; 0xf899f0 subsequently
/// replaces them only for a contacting wheel with an exactly zero brake.
pub fn lock_row(
    wheel: Wheel,
    control: Control,
    frame: crate::drive_frame::Flags,
    force_lock: bool,
    cached_impulse: f32,
    settings: PassSettings,
) -> Result<Option<MixedSurfaceConstraint>, Error> {
    if !control.brake.is_finite() {
        return Err(Error::NonFiniteInput);
    }
    if control.brake > 0. || !(frame.turning || frame.low_forward_speed || force_lock) {
        return Ok(None);
    }
    if !wheel
        .axis
        .into_iter()
        .chain([cached_impulse])
        .all(f32::is_finite)
    {
        return Err(Error::NonFiniteInput);
    }
    let mut coefficients = [0.; 6];
    coefficients[3..].copy_from_slice(&wheel.axis);
    Ok(Some(MixedSurfaceConstraint {
        body: wheel.body,
        coefficients,
        inverse_dt: settings.inverse_dt(),
        softness: 0.,
        cached_impulse,
        correction: Correction::None,
        lower: 0.,
        upper: 0.,
    }))
}

#[derive(Clone, Debug)]
pub struct Plan {
    pub motor_body: usize,
    /// Captured by the Tank pre-step owner before control planning.
    pub frame: crate::drive_frame::Flags,
    pub controls: Vec<Control>,
    /// Selected chassis mode +0x99: both wheels must touch before coupling.
    pub require_both_contacts: bool,
}

#[derive(Clone, Copy, Debug)]
pub struct Wheel {
    pub body: usize,
    pub control: usize,
    pub contact: bool,
    pub axis: [f32; 3],
    pub cached_impulse: f32,
}

#[derive(Clone, Debug)]
pub struct Link {
    pub wheel: usize,
    pub descriptor_bounds: [f32; 2],
    pub constraint: MixedPairConstraint,
}

impl Plan {
    /// Wheels retain native axle-pair order. Disabled axles publish no handle;
    /// their owner clears the old cache at native post-solver publication.
    pub fn rows(&self, wheels: &[Wheel], settings: PassSettings) -> Result<Vec<Link>, Error> {
        if wheels.len() % 2 != 0 {
            return Err(Error::InvalidConstraint);
        }
        let mut rows = Vec::new();
        for (axle, pair) in wheels.chunks_exact(2).enumerate() {
            if self.require_both_contacts && !pair.iter().all(|wheel| wheel.contact) {
                continue;
            }
            for (side, wheel) in pair.iter().enumerate() {
                let control = self
                    .controls
                    .get(wheel.control)
                    .ok_or(Error::InvalidConstraint)?;
                if ![control.ratio, control.torque_limit, wheel.cached_impulse]
                    .into_iter()
                    .chain(wheel.axis)
                    .all(f32::is_finite)
                {
                    return Err(Error::NonFiniteInput);
                }
                if control.torque_limit < 0. {
                    return Err(Error::InvalidLimits);
                }
                if control.ratio == 0. {
                    continue;
                }
                if self.motor_body == wheel.body {
                    return Err(Error::SameBody);
                }
                let mut coefficients = [0.; 12];
                coefficients[3] = control.ratio;
                coefficients[9..12].copy_from_slice(&wheel.axis);
                rows.push(Link {
                    wheel: axle * 2 + side,
                    descriptor_bounds: [-control.torque_limit, control.torque_limit],
                    constraint: MixedPairConstraint {
                        body_a: self.motor_body,
                        body_b: wheel.body,
                        coefficients,
                        inverse_dt: settings.inverse_dt(),
                        softness: 0.,
                        cached_impulse: wheel.cached_impulse,
                        correction: Correction::None,
                        limits: Limits::Unbounded,
                    },
                });
            }
        }
        Ok(rows)
    }
}
