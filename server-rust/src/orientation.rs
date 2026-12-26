//! Reviewed D3DX9_43 math profile: SSE transform/normalization and PC53 x87
//! quaternion construction. No DLL dependency at runtime. Captured-profile
//! arithmetic is separate from acceptance of the stock game's loaded modules.
use crate::body::BodyInput;
use crate::solver::Error;

pub type Mat3 = [[f32; 3]; 3];

fn finite(values: impl IntoIterator<Item = f32>) -> Result<(), Error> {
    if values.into_iter().all(f32::is_finite) {
        Ok(())
    } else {
        Err(Error::NonFiniteInput)
    }
}
fn output<const N: usize>(values: [f32; N]) -> Result<[f32; N], Error> {
    if values.into_iter().all(f32::is_finite) {
        Ok(values)
    } else {
        Err(Error::UndefinedResult)
    }
}

/// D3DXVec3TransformNormal SSE profile, using native row-major matrix lanes.
pub fn transform_normal(vector: [f32; 3], matrix: Mat3) -> Result<[f32; 3], Error> {
    finite(vector.into_iter().chain(matrix.into_iter().flatten()))?;
    output(std::array::from_fn(|i| {
        ((vector[1] * matrix[1][i]) + (vector[0] * matrix[0][i])) + (vector[2] * matrix[2][i])
    }))
}

/// D3DXVec3Normalize SSE profile. Its native small-vector branch returns zero.
pub fn normalize(vector: [f32; 3]) -> Result<[f32; 3], Error> {
    finite(vector)?;
    let square = ((vector[0] * vector[0]) + (vector[1] * vector[1])) + (vector[2] * vector[2]);
    if !square.is_finite() {
        return Err(Error::UndefinedResult);
    }
    if square < f32::from_bits(0x28800000) {
        return Ok([0.; 3]);
    }
    #[cfg(target_arch = "x86_64")]
    {
        use std::arch::x86_64::{_mm_cvtss_f32, _mm_rsqrt_ss, _mm_set_ss};
        // SAFETY: SSE is guaranteed on x86_64; no pointers or memory operands.
        let estimate = unsafe { _mm_cvtss_f32(_mm_rsqrt_ss(_mm_set_ss(square))) };
        let product = (estimate * square) * estimate;
        let scale = (3. - product) * (estimate * 0.5);
        output(vector.map(|v| v * scale))
    }
    #[cfg(not(target_arch = "x86_64"))]
    {
        Err(Error::UnsupportedArchitecture)
    }
}

/// D3DXMatrixScaling followed by D3DXMatrixInverse (installed SSE profile at
/// d3dx9_43 +0x1bcb61), reduced to the upper block of a scaling matrix. The
/// determinant reciprocal is the host RCPSS estimate refined by one Newton
/// step, so results are not ordinary divisions. A zero or unordered
/// determinant makes the native call return NULL without writing its output.
pub fn scaling_inverse(scale: [f32; 3]) -> Result<Mat3, Error> {
    finite(scale)?;
    let [x, y, z] = scale;
    let minors = [y * z, x * z, x * y];
    let determinant = x * minors[0];
    if !determinant.is_finite() || determinant == 0. {
        return Err(Error::UndefinedResult);
    }
    let estimate = crate::solver::native_reciprocal(determinant)?;
    let reciprocal = (estimate + estimate) - (determinant * (estimate * estimate));
    // Zero cofactors are multiplied too, so they take the reciprocal's sign.
    let zero = 0. * reciprocal;
    let mut inverse = [[zero; 3]; 3];
    for (axis, minor) in minors.into_iter().enumerate() {
        inverse[axis][axis] = minor * reciprocal;
    }
    finite(inverse.into_iter().flatten())?;
    Ok(inverse)
}

/// FSINCOS with the observed x86 helper's masked, nearest, PC53 profile.
/// The caller's control word is restored and the x87 stack remains balanced.
fn sin_cos_profile(angle: f32) -> Result<(f32, f32), Error> {
    finite([angle])?;
    #[cfg(target_arch = "x86_64")]
    {
        use std::arch::asm;
        let mut saved = 0_u16;
        // SAFETY: valid local output; FNSTCW does not change the x87 stack.
        unsafe {
            asm!("fnstcw word ptr [{saved}]", saved=in(reg)&mut saved, options(nostack));
        }
        if saved & 0x0c3f != 0x003f {
            return Err(Error::UnsupportedFpuState);
        }
        let profile = (saved & !0x0300) | 0x0200;
        let mut sine = 0_f32;
        let mut cosine = 0_f32;
        let accepted: u32;
        // SAFETY: all memory operands point to live local values. Both paths
        // pop exactly the values pushed; C2 range failure leaves one operand.
        // Control word is restored on both paths. SSE-only Rust owns no live
        // x87 temporaries here; no code pointers or external calls are used.
        unsafe {
            asm!(
                "fldcw word ptr [{profile}]", "fld dword ptr [{angle}]", "fsincos",
                "fnstsw ax", "test ax, 0x400", "jnz 2f",
                "fstp dword ptr [{cosine}]", "fstp dword ptr [{sine}]",
                "mov {accepted:e}, 1", "jmp 3f",
                "2:", "fstp st(0)", "xor {accepted:e}, {accepted:e}",
                "3:", "fldcw word ptr [{saved}]",
                profile=in(reg)&profile, angle=in(reg)&angle, sine=in(reg)&mut sine,
                cosine=in(reg)&mut cosine, saved=in(reg)&saved,
                out("ax") _, accepted=out(reg)accepted, options(nostack),
            );
        }
        if accepted == 0 {
            return Err(Error::UndefinedResult);
        }
        output([sine, cosine]).map(|v| (v[0], v[1]))
    }
    #[cfg(not(target_arch = "x86_64"))]
    {
        Err(Error::UnsupportedArchitecture)
    }
}

/// D3DXQuaternionRotationAxis: normalizes even an already unit-sized axis.
pub fn axis_quaternion(axis: [f32; 3], angle: f32) -> Result<[f32; 4], Error> {
    finite(axis.into_iter().chain([angle]))?;
    let axis = normalize(axis)?;
    let (sine, cosine) = sin_cos_profile(angle * 0.5)?;
    output([axis[0] * sine, axis[1] * sine, axis[2] * sine, cosine])
}

/// Native FPATAN with float32 operands and the reviewed nearest PC53 profile.
pub fn atan2_profile(y: f32, x: f32) -> Result<f32, Error> {
    finite([y, x])?;
    #[cfg(target_arch = "x86_64")]
    {
        use std::arch::asm;
        let mut saved = 0_u16;
        // SAFETY: live local output, and no x87 stack change.
        unsafe {
            asm!("fnstcw word ptr [{saved}]", saved=in(reg)&mut saved, options(nostack));
        }
        if saved & 0x0c3f != 0x003f {
            return Err(Error::UnsupportedFpuState);
        }
        let profile = (saved & !0x0300) | 0x0200;
        let mut result = 0_f32;
        // SAFETY: operands refer to live locals. FPATAN consumes the two loads
        // and FSTP removes its result; the caller's control word is restored.
        unsafe {
            asm!("fldcw word ptr [{profile}]", "fld dword ptr [{y}]", "fld dword ptr [{x}]",
                "fpatan", "fstp dword ptr [{result}]", "fldcw word ptr [{saved}]",
                profile=in(reg)&profile, y=in(reg)&y, x=in(reg)&x,
                result=in(reg)&mut result, saved=in(reg)&saved, options(nostack));
        }
        output([result]).map(|v| v[0])
    }
    #[cfg(not(target_arch = "x86_64"))]
    {
        Err(Error::UnsupportedArchitecture)
    }
}

/// D3DXMatrixRotationQuaternion PC53 profile. Products are narrowed to float32;
/// the diagonal's two subtractions retain the reviewed wider intermediate.
/// The input quaternion is not silently renormalized.
pub fn quaternion_matrix(q: [f32; 4]) -> Result<Mat3, Error> {
    finite(q)?;
    let [x, y, z, w] = q;
    let [dx, dy, dz] = [x * 2., y * 2., z * 2.];
    let [xx, xy, xz, yy, yz, zz, wx, wy, wz] = [
        x * dx,
        x * dy,
        x * dz,
        y * dy,
        y * dz,
        z * dz,
        w * dx,
        w * dy,
        w * dz,
    ];
    let diagonal = |a: f32, b: f32| ((1_f64 - f64::from(a)) - f64::from(b)) as f32;
    let matrix = [
        [diagonal(yy, zz), xy + wz, xz - wy],
        [xy - wz, diagonal(xx, zz), yz + wx],
        [xz + wy, yz - wx, diagonal(xx, yy)],
    ];
    if matrix.into_iter().flatten().all(f32::is_finite) {
        Ok(matrix)
    } else {
        Err(Error::UndefinedResult)
    }
}

/// Client 0x00f705c0: three native row-major lanes, preserving SSE Y+X then Z.
pub fn multiply(a: Mat3, b: Mat3) -> Result<Mat3, Error> {
    finite(a.into_iter().flatten().chain(b.into_iter().flatten()))?;
    let result = std::array::from_fn(|i| {
        std::array::from_fn(|j| ((a[i][1] * b[1][j]) + (a[i][0] * b[0][j])) + (a[i][2] * b[2][j]))
    });
    if result.into_iter().flatten().all(f32::is_finite) {
        Ok(result)
    } else {
        Err(Error::UndefinedResult)
    }
}

pub fn transpose(matrix: Mat3) -> Mat3 {
    std::array::from_fn(|i| std::array::from_fn(|j| matrix[j][i]))
}

#[derive(Clone, Debug, PartialEq)]
pub struct FrameState {
    /// Native row-major rotation basis; translation is held separately.
    pub basis: Mat3,
    pub center: [f32; 3],
    pub local_inverse_inertia: Mat3,
    /// Source body field +0x1d8. Zero schedules native re-orthonormalization.
    pub normalization_count: u32,
}

impl FrameState {
    fn validate(&self) -> Result<(), Error> {
        finite(
            self.basis
                .into_iter()
                .flatten()
                .chain(self.center)
                .chain(self.local_inverse_inertia.into_iter().flatten()),
        )
    }

    /// Client 0x00f6ffc7: transpose basis, then two ordered native products.
    /// This intentionally uses transpose, not a general matrix inverse.
    pub fn world_inverse_inertia(&self) -> Result<Mat3, Error> {
        self.validate()?;
        multiply(
            multiply(transpose(self.basis), self.local_inverse_inertia)?,
            self.basis,
        )
    }

    /// Compose the prior body arithmetic's torque response through the reviewed
    /// D3DX SSE math profile, without loading a DLL into the Rust server.
    pub fn body_input(
        &self,
        inverse_mass: f32,
        linear_velocity: [f32; 3],
        angular_velocity: [f32; 3],
        force: [f32; 3],
        torque: [f32; 3],
    ) -> Result<BodyInput, Error> {
        finite(
            [inverse_mass]
                .into_iter()
                .chain(linear_velocity)
                .chain(angular_velocity)
                .chain(force),
        )?;
        let inverse_inertia = self.world_inverse_inertia()?;
        let torque_response = transform_normal(torque, inverse_inertia)?;
        Ok(BodyInput {
            center: self.center,
            inverse_mass,
            inverse_inertia,
            linear_velocity,
            angular_velocity,
            force,
            torque_response,
        })
    }

    /// Accepted-motion frame candidate. Native body flags/history, force-buffer
    /// lifecycle and world phase ownership remain external. Does not mutate self.
    pub fn advance(
        &self,
        angular_velocity: [f32; 3],
        center_candidate: [f32; 3],
        dt: f32,
    ) -> Result<Self, Error> {
        self.validate()?;
        finite(angular_velocity.into_iter().chain(center_candidate))?;
        if !dt.is_finite() || dt <= 0. {
            return Err(Error::InvalidTimeStep);
        }
        let square = ((angular_velocity[0] * angular_velocity[0])
            + (angular_velocity[1] * angular_velocity[1]))
            + (angular_velocity[2] * angular_velocity[2]);
        let magnitude = square.sqrt();
        if magnitude >= 10_000. {
            return Err(Error::NativeMotionLimit);
        }
        let mut basis = self.basis;
        // Native 0x00f70377 compares against float32 1e-6 before making the
        // divided axis, then D3DXQuaternionRotationAxis normalizes it again.
        if magnitude > f32::from_bits(0x358637bd) {
            let inverse = 1. / magnitude;
            let axis = angular_velocity.map(|v| v * inverse);
            let angle = dt * magnitude;
            let delta = quaternion_matrix(axis_quaternion(axis, angle)?)?;
            basis = multiply(basis, delta)?;
        }
        let normalization_count = if self.normalization_count == 0 {
            // Native 0x00f70483: normalize row 2, rebuild/normalize row 0,
            // then rebuild row 1. The reset value is 200, not a modulo policy.
            basis[2] = normalize(basis[2])?;
            basis[0] = normalize(cross(basis[1], basis[2]))?;
            basis[1] = cross(basis[2], basis[0]);
            200
        } else {
            self.normalization_count - 1
        };
        finite(basis.into_iter().flatten()).map_err(|_| Error::UndefinedResult)?;
        Ok(Self {
            basis,
            center: center_candidate,
            local_inverse_inertia: self.local_inverse_inertia,
            normalization_count,
        })
    }
}

fn cross(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}

#[cfg(test)]
mod tests {
    use super::*;
    const IDENTITY: Mat3 = [[1., 0., 0.], [0., 1., 0.], [0., 0., 1.]];
    fn frame() -> FrameState {
        FrameState {
            basis: IDENTITY,
            center: [0.; 3],
            local_inverse_inertia: IDENTITY,
            normalization_count: 1,
        }
    }

    #[test]
    #[cfg(target_arch = "x86_64")]
    fn profile_normalization_and_trig_range_failure_keep_the_host_control_word() {
        fn control() -> u16 {
            let mut value = 0_u16;
            // SAFETY: valid local output and no x87 stack modification.
            unsafe {
                std::arch::asm!("fnstcw word ptr [{}]",in(reg)&mut value,options(nostack));
            }
            value
        }
        let before = control();
        assert_eq!(normalize([0.; 3]), Ok([0.; 3]));
        assert_eq!(normalize([1e-10, 0., 0.]), Ok([0.; 3]));
        let unit = normalize([3., 4., 0.]).unwrap();
        assert!((unit[0] - 0.6).abs() <= f32::EPSILON && (unit[1] - 0.8).abs() <= f32::EPSILON);
        assert_eq!(
            axis_quaternion([1., 0., 0.], f32::MAX),
            Err(Error::UndefinedResult)
        );
        assert_eq!(axis_quaternion([1., 0., 0.], 0.).unwrap(), [0., 0., 0., 1.]);
        assert_eq!(control(), before);
    }

    #[test]
    fn quaternion_matrix_retains_the_captured_scalar_profile_bits() {
        let q = [0x3f6dd4d4, 0xbe29a04d, 0xbd5ded27, 0xbe159310].map(f32::from_bits);
        let expected = [
            1064333976, 3197467589, 3189285990, 3198529813, 3208341577, 3196175543, 3176538781,
            1049896519, 3209163811,
        ];
        let actual: Vec<_> = quaternion_matrix(q)
            .unwrap()
            .into_iter()
            .flatten()
            .map(f32::to_bits)
            .collect();
        assert_eq!(actual.as_slice(), expected);
    }

    #[test]
    fn native_tensor_rotation_and_torque_transform_share_the_same_matrix_lanes() {
        let mut frame = frame();
        frame.basis = [[0., 1., 0.], [-1., 0., 0.], [0., 0., 1.]];
        frame.local_inverse_inertia = [[2., 0., 0.], [0., 4., 0.], [0., 0., 8.]];
        assert_eq!(
            frame.world_inverse_inertia().unwrap(),
            [[4., 0., 0.], [0., 2., 0.], [0., 0., 8.]]
        );
        let body = frame
            .body_input(1., [0.; 3], [0.; 3], [0.; 3], [1., 2., 3.])
            .unwrap();
        assert_eq!(body.torque_response, [4., 4., 24.]);
        assert_eq!(body.inverse_inertia, frame.world_inverse_inertia().unwrap());
    }

    #[test]
    #[cfg(target_arch = "x86_64")]
    fn native_normalization_counter_resets_then_decrements_without_modulo() {
        let mut frame = FrameState {
            normalization_count: 0,
            ..frame()
        };
        frame = frame.advance([0.; 3], [0.; 3], 0.1).unwrap();
        assert_eq!(frame.normalization_count, 200);
        for _ in 0..200 {
            frame = frame.advance([0.; 3], [0.; 3], 0.1).unwrap();
        }
        assert_eq!(frame.normalization_count, 0);
        frame = frame.advance([0.; 3], [0.; 3], 0.1).unwrap();
        assert_eq!(frame.normalization_count, 200);
    }

    #[test]
    #[cfg(target_arch = "x86_64")]
    fn frame_candidate_composes_motion_rotation_and_inertia_without_mutating_input() {
        use crate::{body::StepBodies, solver::BodyAccumulator};
        let frame = frame();
        let step = StepBodies::new(0.5).unwrap();
        let body = frame
            .body_input(1., [0.; 3], [0.; 3], [0., -2., 0.], [0., 0., 1.])
            .unwrap();
        let zero = BodyAccumulator {
            linear: [0.; 3],
            angular: [0.; 3],
        };
        let motion = step.motion_terms(&body, zero, zero).unwrap();
        let next = step.frame_candidate(&frame, &motion).unwrap();
        assert_eq!(next.center, [0., -0.5, 0.]);
        assert!(next.basis[0][1] > 0. && next.basis[1][0] < 0.);
        assert_eq!(next.normalization_count, 0);
        assert_eq!(
            frame,
            FrameState {
                basis: IDENTITY,
                center: [0.; 3],
                local_inverse_inertia: IDENTITY,
                normalization_count: 1
            }
        );
        assert!(
            next.world_inverse_inertia()
                .unwrap()
                .into_iter()
                .flatten()
                .all(f32::is_finite)
        );
    }

    #[test]
    fn malformed_orientation_and_arithmetic_fail_without_a_substitute_frame() {
        assert_eq!(normalize([f32::NAN, 0., 0.]), Err(Error::NonFiniteInput));
        assert_eq!(
            quaternion_matrix([f32::MAX; 4]),
            Err(Error::UndefinedResult)
        );
        assert_eq!(
            transform_normal([f32::MAX; 3], [[f32::MAX; 3]; 3]),
            Err(Error::UndefinedResult)
        );
        let input = frame();
        assert_eq!(
            input.advance([0.; 3], [0.; 3], 0.),
            Err(Error::InvalidTimeStep)
        );
        assert_eq!(
            input.advance([10_000., 0., 0.], [0.; 3], 0.1),
            Err(Error::NativeMotionLimit)
        );
        let broken = FrameState {
            basis: [[f32::NAN; 3]; 3],
            ..input
        };
        assert_eq!(broken.world_inverse_inertia(), Err(Error::NonFiniteInput));
    }
}
