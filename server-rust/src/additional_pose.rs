//! Native additional helper-body prefix f8e085..f8e34e, before fresh rows.
use crate::{body::lifecycle::RigidBody, orientation, solver::Error};

fn dot(a: [f32; 3], b: [f32; 3]) -> f32 {
    ((a[1] * b[1]) + (a[0] * b[0])) + (a[2] * b[2])
}

/// Explicit effective 0x21538b4 vector. No image default or gameplay value is
/// inferred. The final helper keeps its old up axis while aligning yaw to core.
pub fn prepare(
    core: &RigidBody,
    helper: &mut RigidBody,
    zero_vector: [f32; 3],
) -> Result<(), Error> {
    let right = helper.frame.basis[0];
    let up = helper.frame.basis[1];
    let a = dot(right, core.frame.basis[0]);
    let b = dot(right, core.frame.basis[2]);
    if ![a, b].into_iter().all(f32::is_finite) {
        return Err(Error::NonFiniteInput);
    }
    let angle = if a.abs() < 0.0001 && b.abs() < 0.0001 {
        // Image word 0x14b095c is NEGATIVE zero.
        -0.0_f32
    } else {
        orientation::atan2_profile(b, a)?
    };
    let rotation = orientation::quaternion_matrix(orientation::axis_quaternion(up, angle)?)?;
    let basis = orientation::multiply(helper.frame.basis, rotation)?;
    // f705c0 writes the frame scratch in place. The following projection reads
    // its NEW up row; even an axis-preserving rotation may change its last bits.
    let projection = dot(basis[1], helper.angular_velocity);
    let angular = std::array::from_fn(|i| helper.angular_velocity[i] - (basis[1][i] * projection));
    helper.reset_motion_with_history(basis, core.frame.center, zero_vector, angular)
}
