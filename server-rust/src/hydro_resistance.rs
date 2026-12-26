//! Vehicle f84090: unreported hydrodynamic rows before Tank motor work.
use crate::{
    body::lifecycle::RigidBody,
    simulation::Constraint,
    solver::{
        Error, mixed::MixedSurfaceConstraint, passes::PassSettings, prepare::Correction,
        surface::SurfaceConstraint,
    },
};

/// Current native hydroResistanceFactor / hydroResistanceRotFactor properties.
/// Angular admission uses angular, but its bound also consumes linear.
#[derive(Clone, Copy, Debug, PartialEq, serde::Deserialize, serde::Serialize)]
pub struct Parameters {
    pub linear: f32,
    pub angular: f32,
}

fn finite(values: impl IntoIterator<Item = f32>) -> Result<(), Error> {
    if values.into_iter().all(f32::is_finite) {
        Ok(())
    } else {
        Err(Error::NonFiniteInput)
    }
}
fn speed(v: [f32; 3]) -> Result<(f32, f32), Error> {
    finite(v)?;
    let square = ((v[0] * v[0]) + (v[1] * v[1])) + (v[2] * v[2]);
    if !square.is_finite() {
        return Err(Error::UndefinedResult);
    }
    Ok((square, square.sqrt()))
}
fn bound(value: f32) -> Result<f32, Error> {
    if !value.is_finite() {
        Err(Error::UndefinedResult)
    } else if value < 0. {
        Err(Error::InvalidLimits)
    } else {
        Ok(value)
    }
}

/// Preserve native linear-then-angular order, strict speed gates, ordinary
/// reciprocal-sqrt normalization and zero warm caches. The linear anchor is
/// current full-vehicle COM (+620), prepared before f84090, not core center.
pub fn rows(
    body: usize,
    core: &RigidBody,
    hull_size: [f32; 3],
    parameters: Parameters,
    center: [f32; 3],
    settings: PassSettings,
) -> Result<Vec<Constraint>, Error> {
    finite([parameters.linear, parameters.angular])?;
    let mut result = Vec::new();
    if parameters.linear > 0. {
        let (square, magnitude) = speed(core.linear_velocity)?;
        if magnitude > f32::from_bits(0x38d1b717) {
            finite([hull_size[0], hull_size[2]])?;
            let anchor = center;
            finite(anchor)?;
            let reciprocal = 1. / magnitude;
            let axis = core.linear_velocity.map(|v| v * reciprocal);
            let limit = bound(((hull_size[2] * hull_size[0]) * parameters.linear) * square)?;
            result.push(Constraint::Surface(SurfaceConstraint {
                body,
                axis,
                anchor,
                inverse_dt: settings.inverse_dt(),
                softness: 0.,
                cached_impulse: 0.,
                correction: Correction::None,
                lower: -limit,
                upper: limit,
            }));
        }
    }
    if parameters.angular > 0. {
        let (_, magnitude) = speed(core.angular_velocity)?;
        if magnitude > f32::from_bits(0x38d1b717) {
            finite([hull_size[0], hull_size[2]])?;
            let reciprocal = 1. / magnitude;
            let axis = core.angular_velocity.map(|v| v * reciprocal);
            let base = (((hull_size[2] * hull_size[0]) * 0.5) * parameters.linear) * magnitude;
            let limit = bound((parameters.angular * base) * base)?;
            result.push(Constraint::MixedSurface(MixedSurfaceConstraint {
                body,
                coefficients: [0., 0., 0., axis[0], axis[1], axis[2]],
                inverse_dt: settings.inverse_dt(),
                softness: 0.,
                cached_impulse: 0.,
                correction: Correction::None,
                lower: -limit,
                upper: limit,
            }));
        }
    }
    Ok(result)
}
