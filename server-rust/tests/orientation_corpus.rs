//! Installed-system D3DX profile, not stock-game loader acceptance.
use serde::Deserialize;
use std::fs::File;
use wot_offline_server::orientation;

#[derive(Deserialize)]
struct Transform {
    vector: [f32; 3],
    matrix: [f32; 16],
    result_bits: [u32; 3],
}
#[derive(Deserialize)]
struct Normalize {
    vector: [f32; 3],
    result_bits: [u32; 3],
}
#[derive(Deserialize)]
struct Quaternion {
    axis: [f32; 3],
    angle: f32,
    result_bits: [u32; 4],
}
#[derive(Deserialize)]
struct Matrix {
    quaternion: [f32; 4],
    result_bits: [u32; 16],
}
#[derive(Deserialize)]
struct ScalingInverse {
    scale: [f32; 3],
    result_bits: [u32; 16],
}
#[derive(Deserialize)]
struct References {
    format: String,
    profile: Vec<String>,
    transforms: Vec<Transform>,
    normalizations: Vec<Normalize>,
    quaternions: Vec<Quaternion>,
    matrices: Vec<Matrix>,
    scaling_inverses: Vec<ScalingInverse>,
}

#[test]
#[ignore = "requires WOT_0922_D3DX_CORPUS generated on this host with the x86 math oracle"]
fn installed_d3dx_profile_bits() {
    let path = std::env::var_os("WOT_0922_D3DX_CORPUS").expect("set WOT_0922_D3DX_CORPUS");
    let references: References = serde_json::from_reader(File::open(path).unwrap()).unwrap();
    assert_eq!(references.format, "wot-d3dx-profile-reference-v1");
    assert_eq!(references.profile[0], "fpcw 639");
    assert_eq!(references.profile[1], "mxcsr_control 8064");
    assert!(!references.transforms.is_empty());
    assert!(!references.normalizations.is_empty());
    assert!(!references.quaternions.is_empty());
    assert!(!references.matrices.is_empty());
    for (i, case) in references.transforms.iter().enumerate() {
        let matrix = std::array::from_fn(|r| std::array::from_fn(|c| case.matrix[r * 4 + c]));
        assert_eq!(
            orientation::transform_normal(case.vector, matrix)
                .unwrap()
                .map(f32::to_bits),
            case.result_bits,
            "transform {i}"
        );
    }
    for (i, case) in references.normalizations.iter().enumerate() {
        assert_eq!(
            orientation::normalize(case.vector)
                .unwrap()
                .map(f32::to_bits),
            case.result_bits,
            "normalize {i}"
        );
    }
    for (i, case) in references.quaternions.iter().enumerate() {
        assert_eq!(
            orientation::axis_quaternion(case.axis, case.angle)
                .unwrap()
                .map(f32::to_bits),
            case.result_bits,
            "axis quaternion {i}"
        );
    }
    for (i, case) in references.matrices.iter().enumerate() {
        let matrix = orientation::quaternion_matrix(case.quaternion).unwrap();
        let actual: Vec<_> = matrix.into_iter().flatten().map(f32::to_bits).collect();
        let expected: Vec<_> = (0..3)
            .flat_map(|r| (0..3).map(move |c| case.result_bits[r * 4 + c]))
            .collect();
        assert_eq!(actual, expected, "quaternion matrix {i}");
    }
    assert!(!references.scaling_inverses.is_empty());
    for (i, case) in references.scaling_inverses.iter().enumerate() {
        let matrix = orientation::scaling_inverse(case.scale).unwrap();
        let actual: Vec<_> = matrix.into_iter().flatten().map(f32::to_bits).collect();
        let expected: Vec<_> = (0..3)
            .flat_map(|r| (0..3).map(move |c| case.result_bits[r * 4 + c]))
            .collect();
        assert_eq!(actual, expected, "scaling inverse {i} {:?}", case.scale);
    }
    eprintln!(
        "Validated {} transforms, {} normalizations, {} axis quaternions, {} matrices and {} scaling inverses",
        references.transforms.len(),
        references.normalizations.len(),
        references.quaternions.len(),
        references.matrices.len(),
        references.scaling_inverses.len()
    );
}
