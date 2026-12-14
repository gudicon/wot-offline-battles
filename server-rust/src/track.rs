//! Track-element body update at #1513 0x00f80430..0x00f80608.
//! The first basis row is the current track direction, not a cached spawn axis.
use crate::{
    body::{MotionTerms, lifecycle::RigidBody},
    orientation::{FrameState, axis_quaternion, multiply, quaternion_matrix},
    solver::Error,
};

/// Post-integration alignment with the current core body's first basis row.
/// `squared_threshold` is the effective runtime global at 0x01a5ba40. It is
/// explicit because PE initial values do not establish later configuration.
/// Native rotation angle is the cross-product magnitude, not asin/atan2 of it.
/// The row-vector rotation preserves the integrated center and physical
/// velocities; it does not consume another body timestep or history slot.
pub fn aligned_frame(
    frame: &FrameState,
    core_axis: [f32; 3],
    squared_threshold: f32,
) -> Result<FrameState, Error> {
    if !core_axis
        .into_iter()
        .chain([squared_threshold])
        .all(f32::is_finite)
    {
        return Err(Error::NonFiniteInput);
    }
    if squared_threshold < 0. {
        return Err(Error::InvalidLimits);
    }
    // Validate the full frame even when the alignment branch does not run.
    frame.world_inverse_inertia()?;
    let track_axis = frame.basis[0];
    let cross = [
        track_axis[1] * core_axis[2] - track_axis[2] * core_axis[1],
        core_axis[0] * track_axis[2] - track_axis[0] * core_axis[2],
        track_axis[0] * core_axis[1] - core_axis[0] * track_axis[1],
    ];
    let square = ((cross[1] * cross[1]) + (cross[0] * cross[0])) + (cross[2] * cross[2]);
    if !square.is_finite() {
        return Err(Error::UndefinedResult);
    }
    let mut candidate = frame.clone();
    if square > squared_threshold {
        let angle = square.sqrt();
        let inverse = 1. / angle;
        let axis = cross.map(|v| v * inverse);
        let rotation = quaternion_matrix(axis_quaternion(axis, angle)?)?;
        candidate.basis = multiply(candidate.basis, rotation)?;
    }
    candidate.world_inverse_inertia()?;
    Ok(candidate)
}

/// Compose accepted generic body motion and the track-specific alignment.
/// The core axis must be read after the core body integrates this substep.
/// A failure preserves body pose, history, velocities and force buffers.
pub fn advance(
    body: &mut RigidBody,
    dt: f32,
    core_axis: [f32; 3],
    squared_threshold: f32,
) -> Result<MotionTerms, Error> {
    let mut candidate = body.clone();
    let motion = candidate.advance(dt)?;
    candidate.frame = aligned_frame(&candidate.frame, core_axis, squared_threshold)?;
    *body = candidate;
    Ok(motion)
}

#[cfg(test)]
mod tests {
    use super::*;
    fn body() -> RigidBody {
        let identity = [[1., 0., 0.], [0., 1., 0.], [0., 0., 1.]];
        RigidBody::new(
            FrameState {
                basis: identity,
                center: [1., 2., 3.],
                local_inverse_inertia: identity,
                normalization_count: 10,
            },
            1.,
            [0.; 3],
            [0.; 3],
            true,
        )
        .unwrap()
    }

    #[test]
    fn alignment_preserves_translation_and_history_and_uses_cross_magnitude_angle() {
        let mut body = body();
        let core = [0., 1., 0.];
        advance(&mut body, 0.01, core, 0.).unwrap();
        assert_eq!(body.frame.center, [1., 2., 3.]);
        assert_eq!(body.linear_velocity, [0.; 3]);
        assert_eq!(body.angular_velocity, [0.; 3]);
        assert_eq!(body.history().unwrap().next_slot(), 1);
        assert_eq!(body.frame.normalization_count, 9);
        // A 90-degree cross has length one: the native correction is one
        // radian, not the complete 90-degree alignment.
        assert!((body.frame.basis[0][0] - 1_f32.cos()).abs() < 2e-6);
        assert!((body.frame.basis[0][1] - 1_f32.sin()).abs() < 2e-6);
    }

    #[test]
    fn exact_threshold_and_parallel_or_opposite_axes_do_not_rotate() {
        let frame = body().frame;
        for core in [[1., 0., 0.], [-1., 0., 0.], [0., 0., 0.]] {
            assert_eq!(aligned_frame(&frame, core, 0.).unwrap(), frame);
        }
        assert_eq!(aligned_frame(&frame, [0., 1., 0.], 1.).unwrap(), frame);
    }

    #[test]
    fn invalid_alignment_rolls_back_an_already_integrated_candidate() {
        let mut body = body();
        body.buffers.force = [1., 2., 3.];
        let before = body.clone();
        assert_eq!(
            advance(&mut body, 0.1, [f32::NAN, 0., 0.], 0.),
            Err(Error::NonFiniteInput)
        );
        assert_eq!(body, before);
    }
}
