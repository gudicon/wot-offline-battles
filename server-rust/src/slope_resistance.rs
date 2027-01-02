//! Current-wheel contact contributions to Chassis's shared forward row.
//! Native 0xf874f9..0xf87649, 0xf969d0, 0xf86bb0 and wheel COM 0xf82150.
use crate::solver::{Error, passes::PassSettings, prepare::Correction, surface::SurfaceConstraint};
use serde::Deserialize;

#[derive(Clone, Copy, Debug, Deserialize)]
pub struct Parameters {
    /// Selected chassis mode +0x16c + 12*n: no guessed material-ID mapping.
    pub gain: f32,
    pub up_y_limit: f32,
    pub minimum_slope: f32,
}

#[derive(Clone, Copy, Debug)]
pub struct Input {
    pub contact: bool,
    pub core_up_y: f32,
    pub core_velocity: [f32; 3],
    pub core_forward: [f32; 3],
    pub wheel_axis: [f32; 3],
    pub contact_normal: [f32; 3],
    pub normal_cache: f32,
}

/// Native mass-weighted center of current wheel bodies, not core-frame center.
/// Original body mass is explicit; inversion of rounded inverse mass is wrong.
pub fn wheel_center(wheels: &[(f32, [f32; 3])]) -> Result<[f32; 3], Error> {
    let mut mass_sum = 0.;
    let mut weighted = [0.; 3];
    for &(mass, center) in wheels {
        if !center.into_iter().chain([mass]).all(f32::is_finite) {
            return Err(Error::NonFiniteInput);
        }
        mass_sum += mass;
        for i in 0..3 {
            weighted[i] += center[i] * mass;
        }
    }
    if !mass_sum.is_finite() || mass_sum == 0. || !weighted.into_iter().all(f32::is_finite) {
        return Err(Error::UndefinedResult);
    }
    let inverse_mass = 1. / mass_sum;
    let center = weighted.map(|v| v * inverse_mass);
    if !center.into_iter().all(f32::is_finite) {
        return Err(Error::UndefinedResult);
    }
    Ok(center)
}

impl Parameters {
    /// None skips row creation. Some([0,0]) still requires the native row.
    pub fn contribution(self, input: Input) -> Result<Option<[f32; 2]>, Error> {
        if !input.contact {
            return Ok(None);
        }
        if ![
            self.gain,
            self.up_y_limit,
            self.minimum_slope,
            input.core_up_y,
            input.normal_cache,
        ]
        .into_iter()
        .chain(input.core_velocity)
        .chain(input.core_forward)
        .chain(input.wheel_axis)
        .chain(input.contact_normal)
        .all(f32::is_finite)
        {
            return Err(Error::NonFiniteInput);
        }
        let speed = ((input.core_velocity[1] * input.core_forward[1])
            + (input.core_velocity[0] * input.core_forward[0]))
            + (input.core_velocity[2] * input.core_forward[2]);
        let slope = (input.wheel_axis[2] * input.contact_normal[0])
            - (input.contact_normal[2] * input.wheel_axis[0]);
        let signed_slope = if speed < 0. { -slope } else { slope };
        if !speed.is_finite() || !signed_slope.is_finite() {
            return Err(Error::UndefinedResult);
        }
        if self.up_y_limit <= input.core_up_y || signed_slope <= self.minimum_slope {
            return Ok(None);
        }
        let coefficient = (f64::from(self.gain) * f64::from(signed_slope)) as f32;
        if !coefficient.is_finite() {
            return Err(Error::UndefinedResult);
        }
        if coefficient <= 0. {
            return Ok(None);
        }
        let load = input.normal_cache.abs() * coefficient;
        if !load.is_finite() {
            return Err(Error::UndefinedResult);
        }
        Ok(Some(if speed < 0. { [-load, 0.] } else { [0., load] }))
    }
}

pub fn add_bounds(old: [f32; 2], contribution: [f32; 2]) -> Result<[f32; 2], Error> {
    let bounds = [old[0] + contribution[0], old[1] + contribution[1]];
    if !old
        .into_iter()
        .chain(contribution)
        .chain(bounds)
        .all(f32::is_finite)
        || bounds[0] > bounds[1]
    {
        return Err(Error::InvalidLimits);
    }
    Ok(bounds)
}

pub fn row(
    body: usize,
    axis: [f32; 3],
    anchor: [f32; 3],
    cached_impulse: f32,
    settings: PassSettings,
) -> Result<SurfaceConstraint, Error> {
    if !axis
        .into_iter()
        .chain(anchor)
        .chain([cached_impulse])
        .all(f32::is_finite)
    {
        return Err(Error::NonFiniteInput);
    }
    Ok(SurfaceConstraint {
        body,
        axis,
        anchor,
        cached_impulse,
        inverse_dt: settings.inverse_dt(),
        softness: 0.,
        correction: Correction::None,
        lower: 0.,
        upper: 0.,
    })
}
