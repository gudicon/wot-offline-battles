//! Track contact tangent construction at #1513 0x00f8839c..0x00f884a5.
//! Contact acquisition and body/row ownership are supplied by the caller.
use super::Error;
use crate::orientation::normalize;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Tangents {
    /// Track +0x374: normalized cross of forward and the negated normal.
    pub tangent_374: [f32; 3],
    /// Track +0x380: cross of +0x374 and negated normal, without normalization.
    pub tangent_380: [f32; 3],
}

/// Inputs are track +0x15c and +0x3e4 in the same native physics frame.
/// Retains the reviewed system-D3DX normalization profile. A parallel/zero
/// cross product produces zero tangents; no substitute direction is invented.
pub fn tangents(forward: [f32; 3], normal: [f32; 3]) -> Result<Tangents, Error> {
    if !forward.into_iter().chain(normal).all(f32::is_finite) {
        return Err(Error::NonFiniteInput);
    }
    let n = normal.map(|value| -value);
    let tangent_374 = normalize([
        n[2] * forward[1] - n[1] * forward[2],
        n[0] * forward[2] - n[2] * forward[0],
        n[1] * forward[0] - n[0] * forward[1],
    ])?;
    let tangent_380 = [
        tangent_374[1] * n[2] - tangent_374[2] * n[1],
        tangent_374[2] * n[0] - n[2] * tangent_374[0],
        n[1] * tangent_374[0] - tangent_374[1] * n[0],
    ];
    if !tangent_380.into_iter().all(f32::is_finite) {
        return Err(Error::UndefinedResult);
    }
    Ok(Tangents {
        tangent_374,
        tangent_380,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn preserves_normal_scale_in_second_tangent() {
        let result = tangents([0., 0., 1.], [0., 2., 0.]).unwrap();
        assert!((result.tangent_374[0] - 1.).abs() < 0.000001);
        assert!((result.tangent_380[2] + 2.).abs() < 0.000001);
    }
    #[test]
    fn rejects_invalid_inputs() {
        assert_eq!(
            tangents([f32::NAN, 0., 0.], [0.; 3]),
            Err(Error::NonFiniteInput)
        );
    }
}
