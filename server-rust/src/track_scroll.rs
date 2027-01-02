//! #1513 TrackChassis belt-speed publication, 0xf897b0..0xf89869.
//!
//! Five pair-major wheel bodies contribute their physical axle speed. This is
//! independent of hull translation, grip/contact admission and commanded speed.

pub fn speeds(axis: [f32; 3], angular_velocities: [[f32; 3]; 10], radius: f32) -> [f32; 2] {
    std::array::from_fn(|side| {
        let mut total = 0_f32;
        for pair in 0..5 {
            let velocity = angular_velocities[pair * 2 + side];
            let projected =
                ((velocity[0] * axis[0]) + (velocity[1] * axis[1])) + (velocity[2] * axis[2]);
            total += projected * radius;
        }
        total / 5.
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn physical_wheels_keep_sides_signs_and_airborne_spin() {
        let velocities = std::array::from_fn(|i| [if i % 2 == 0 { 10. } else { -5. }, 20., 30.]);
        assert_eq!(speeds([1., 0., 0.], velocities, 0.4), [4., -2.]);
        assert_eq!(speeds([0., 1., 0.], velocities, 0.4), [8., 8.]);
    }
}
