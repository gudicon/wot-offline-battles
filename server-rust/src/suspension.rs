//! #1513 TrackChassis implicit spring producer, 0x00f87bf0..0x00f87e3c.
//! Mounts and settings use the native physics frame and tonne-based units.
use crate::{
    orientation::FrameState,
    solver::{
        Error, Limits,
        passes::PassSettings,
        prepare::{Constraint, Correction},
    },
    spring::{self, Compression, CompressionGeometry, ConstraintTerms, Spring},
};

fn spring_error(error: spring::Error) -> Error {
    match error {
        spring::Error::NonFiniteInput => Error::NonFiniteInput,
        spring::Error::UndefinedResult => Error::UndefinedResult,
    }
}

/// D3DXVec3Transform's reviewed affine profile. Its SSE grouping is Y+X
/// followed by (Z+translation), unlike TransformNormal followed by translation.
/// No perspective divide or coordinate-frame substitution occurs.
pub fn transform_mount(local: [f32; 3], frame: &FrameState) -> Result<[f32; 3], Error> {
    if !local
        .into_iter()
        .chain(frame.basis.into_iter().flatten())
        .chain(frame.center)
        .all(f32::is_finite)
    {
        return Err(Error::NonFiniteInput);
    }
    let point = std::array::from_fn(|i| {
        ((local[1] * frame.basis[1][i]) + (local[0] * frame.basis[0][i]))
            + ((local[2] * frame.basis[2][i]) + frame.center[i])
    });
    if point.into_iter().all(f32::is_finite) {
        Ok(point)
    } else {
        Err(Error::UndefinedResult)
    }
}

#[derive(Clone, Copy, Debug)]
pub struct SpringMount {
    /// Track +0x338: native COM-relative mount, including its mode-dependent Z.
    pub local_mount: [f32; 3],
    /// Selected chassis mode +0x1b8.
    pub reference_axis: f32,
    /// Track +0x3bc, set by the owning TrackChassis phase.
    pub axis_factor: f32,
    pub penetration: f32,
    pub clearance: f32,
    pub radius: f32,
    /// Track +8, independently composed from the actual static spring load.
    pub rest_compression: f32,
    pub spring: Spring,
    pub damping: f32,
}

#[derive(Clone, Debug)]
pub struct ProducedSpring {
    pub constraint: Constraint,
    pub compression: Compression,
    pub terms: ConstraintTerms,
}

impl SpringMount {
    /// Assemble one spring from the current core frame and wheel center.
    /// The owner retains the returned row's main cache under this spring's
    /// identity; it is not a terrain-normal impulse or a generic load share.
    pub fn produce(
        self,
        core_body: usize,
        wheel_body: usize,
        core_frame: &FrameState,
        wheel_center: [f32; 3],
        cached_impulse: f32,
        settings: PassSettings,
    ) -> Result<ProducedSpring, Error> {
        let anchor = transform_mount(self.local_mount, core_frame)?;
        let up = core_frame.basis[1];
        let geometry = CompressionGeometry {
            mount_axis: self.local_mount[2],
            reference_axis: self.reference_axis,
            axis_factor: self.axis_factor,
            penetration: self.penetration,
            clearance: self.clearance,
            radius: self.radius,
            rest_compression: self.rest_compression,
            anchor,
            wheel_point: wheel_center,
            axis: up,
        };
        let compression = geometry.compression().map_err(spring_error)?;
        let terms = self
            .spring
            .constraint_terms(self.damping, compression.residual, settings.dt())
            .map_err(spring_error)?;
        if !cached_impulse.is_finite() {
            return Err(Error::NonFiniteInput);
        }
        if core_body == wheel_body {
            return Err(Error::SameBody);
        }
        let axis = up.map(|v| -v);
        let delta = std::array::from_fn::<_, 3, _>(|i| anchor[i] - wheel_center[i]);
        let error = (((axis[1] * delta[1]) + (axis[0] * delta[0])) + (axis[2] * delta[2]))
            + compression.offset;
        if !error.is_finite() {
            return Err(Error::UndefinedResult);
        }
        Ok(ProducedSpring {
            constraint: Constraint {
                body_a: core_body,
                body_b: wheel_body,
                axis,
                anchor_a: anchor,
                anchor_b: wheel_center,
                inverse_dt: settings.inverse_dt(),
                softness: terms.inverse,
                cached_impulse,
                correction: Correction::Position {
                    factor: terms.bias,
                    deadzone: 0.,
                    error,
                },
                limits: Limits::Unbounded,
            },
            compression,
            terms,
        })
    }
}
