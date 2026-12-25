//! Reviewed parent-preparation arithmetic, before Tank planning.
//! Helper dispatch and phase identity remain the orchestration owner's job.
use crate::{body::lifecycle::RigidBody, solver::Error};

/// Vehicle 0xf858a1..0xf8596f: current core and wheel centers, weighted by
/// original masses and divided by selected fullMass. Do not invert rounded
/// inverse masses or replace the selected denominator with a recomputed sum.
pub fn center_of_mass(
    core: &RigidBody,
    core_mass: f32,
    wheels: &[RigidBody; 10],
    wheel_masses: [f32; 10],
    full_mass: f32,
) -> Result<[f32; 3], Error> {
    if !core
        .frame
        .center
        .into_iter()
        .chain([core_mass, full_mass])
        .chain(wheel_masses)
        .chain(wheels.iter().flat_map(|wheel| wheel.frame.center))
        .all(f32::is_finite)
    {
        return Err(Error::NonFiniteInput);
    }
    let mut weighted = core.frame.center.map(|coordinate| coordinate * core_mass);
    for (wheel, mass) in wheels.iter().zip(wheel_masses) {
        for (sum, coordinate) in weighted.iter_mut().zip(wheel.frame.center) {
            *sum += coordinate * mass;
        }
    }
    let inverse = 1. / full_mass;
    let result = weighted.map(|sum| sum * inverse);
    if !inverse.is_finite() || !result.into_iter().all(f32::is_finite) {
        return Err(Error::UndefinedResult);
    }
    Ok(result)
}

/// TrackChassis 0xf8969e..0xf89701: nonzero release timers consume solver dt
/// and clamp only below zero. Return a staged pair so either failure is local.
pub fn release_timers(timers: [f32; 2], dt: f32) -> Result<[f32; 2], Error> {
    if !timers.into_iter().chain([dt]).all(f32::is_finite) {
        return Err(Error::NonFiniteInput);
    }
    let next = timers.map(|timer| {
        if timer == 0. {
            timer
        } else {
            let remaining = timer - dt;
            if remaining < 0. { 0. } else { remaining }
        }
    });
    if !next.into_iter().all(f32::is_finite) {
        return Err(Error::UndefinedResult);
    }
    Ok(next)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn timers_cross_zero_and_preserve_inactive_signed_zero() {
        assert_eq!(release_timers([0.25, 0.01], 0.02).unwrap(), [0.23, 0.]);
        assert_eq!(
            release_timers([-0., 0.], 0.02).unwrap()[0].to_bits(),
            (-0_f32).to_bits()
        );
        assert_eq!(
            release_timers([1., f32::NAN], 0.02),
            Err(Error::NonFiniteInput)
        );
    }
}
