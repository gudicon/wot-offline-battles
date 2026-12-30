//! Track contact acquisition and row production from the reviewed #1513 wheel
//! and TrackChassis owners. Inputs are current native-frame state; a model-space
//! support-probe fraction is never substituted for native contact geometry.
use crate::{
    collision::{CollisionHit, CollisionScene, Trace},
    geometry::Vec3,
    orientation::normalize,
    simulation::Constraint,
    solver::{
        Error, Limits,
        contact::{Tangents, tangents},
        prepare::{Constraint as PairConstraint, Correction},
        surface::SurfaceConstraint,
    },
};

fn finite(values: impl IntoIterator<Item = f32>) -> Result<(), Error> {
    if values.into_iter().all(f32::is_finite) {
        Ok(())
    } else {
        Err(Error::NonFiniteInput)
    }
}

fn dot(a: [f32; 3], b: [f32; 3]) -> f32 {
    ((a[1] * b[1]) + (a[0] * b[0])) + (a[2] * b[2])
}

/// Core control bytes +0x14..+0x20 produced by the common Vehicle/Tank
/// movementSignals owner, in native field order. Forward/backward are raw
/// signal bits 0/1; rotation bits are 2/3. An active core mode masks effective
/// translation, while retaining the original requested translation state.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct MovementSignals {
    pub turn_bit_2: bool,
    pub turn_bit_3: bool,
    pub turning: bool,
    pub forward: bool,
    pub backward: bool,
    pub moving: bool,
    pub turning_without_effective_move: bool,
    pub requested_forward: bool,
    pub requested_backward: bool,
    pub requested_move: bool,
    pub turning_without_requested_move: bool,
    pub requested_move_without_turn: bool,
    pub effective_move_without_turn: bool,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SignalTransition {
    pub signals: MovementSignals,
    pub turn_time: f32,
    /// A genuine motor-idle reset request from 0xf85a45..0xf85ab7.
    /// The motor owner must also refresh its reviewed motion-history fields;
    /// setting only a displayed RPM or a fake external traction force is wrong.
    pub restart_motor_at: Option<f32>,
}

impl MovementSignals {
    /// 0xf85a30..0xf85b93. A changed signal can reset the engine even when the
    /// resulting booleans are unchanged, so preserve the full previous flags.
    /// engine_speed is motor+0x114 and idle_speed is selected engine mode+8.
    pub fn transition(
        previous: u32,
        requested: u32,
        core_mode: u32,
        turn_time: f32,
        engine_speed: f32,
        idle_speed: f32,
    ) -> Result<SignalTransition, Error> {
        finite([turn_time, engine_speed, idle_speed])?;
        let effective = if core_mode > 0 {
            requested & 0xc
        } else {
            requested
        };
        let requested_move = requested & 3 != 0;
        let turning = effective & 0xc != 0;
        let moving = effective & 3 != 0;
        let rotation = |flags: u32| {
            if flags & 4 != 0 {
                -1
            } else {
                ((flags >> 3) & 1) as i32
            }
        };
        Ok(SignalTransition {
            turn_time: if rotation(previous) != rotation(requested) {
                0.
            } else {
                turn_time
            },
            restart_motor_at: if previous != requested && idle_speed > engine_speed {
                Some(idle_speed)
            } else {
                None
            },
            signals: Self {
                turn_bit_2: effective & 4 != 0,
                turn_bit_3: effective & 8 != 0,
                turning,
                forward: effective & 1 != 0,
                backward: effective & 2 != 0,
                moving,
                turning_without_effective_move: !moving && turning,
                requested_forward: requested & 1 != 0,
                requested_backward: requested & 2 != 0,
                requested_move,
                turning_without_requested_move: !requested_move && turning,
                requested_move_without_turn: requested_move && !turning,
                effective_move_without_turn: moving && !turning,
            },
        })
    }

    pub fn native_bytes(self) -> [u8; 13] {
        [
            self.turn_bit_2,
            self.turn_bit_3,
            self.turning,
            self.forward,
            self.backward,
            self.moving,
            self.turning_without_effective_move,
            self.requested_forward,
            self.requested_backward,
            self.requested_move,
            self.turning_without_requested_move,
            self.requested_move_without_turn,
            self.effective_move_without_turn,
        ]
        .map(u8::from)
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ContactRay {
    pub center: [f32; 3],
    pub start: [f32; 3],
    pub direction: [f32; 3],
    pub nominal_end: [f32; 3],
    pub nominal_distance: f32,
    pub query_distance: f32,
}

impl ContactRay {
    /// 0xf7fbe5..0xf7fd9d, after the mount's native affine transform.
    /// radius is track+0x14, query_extension is selected core mode+0xb8.
    /// up is the CURRENT core frame's second basis row, not world [0,1,0].
    pub fn new(
        center: [f32; 3],
        mount: [f32; 3],
        up: [f32; 3],
        radius: f32,
        query_extension: f32,
    ) -> Result<Self, Error> {
        finite(
            center
                .into_iter()
                .chain(mount)
                .chain(up)
                .chain([radius, query_extension]),
        )?;
        let delta = std::array::from_fn::<_, 3, _>(|i| mount[i] - center[i]);
        // This prefix sums X,Y,Z, unlike the later contact projection.
        let projected = (((up[0] * delta[0]) + (up[1] * delta[1])) + (up[2] * delta[2])) + 0.3_f32;
        let lift = if radius > projected {
            radius
        } else {
            projected
        };
        let start = std::array::from_fn(|i| center[i] + (up[i] * lift));
        let nominal_distance = radius + lift;
        let nominal_end = std::array::from_fn(|i| start[i] - (nominal_distance * up[i]));
        let result = Self {
            center,
            start,
            direction: up.map(|v| -v),
            nominal_end,
            nominal_distance,
            query_distance: nominal_distance + query_extension,
        };
        finite(
            result
                .start
                .into_iter()
                .chain(result.nominal_end)
                .chain([result.nominal_distance, result.query_distance]),
        )?;
        if result.query_distance <= 0. {
            return Err(Error::InvalidConstraint);
        }
        Ok(result)
    }

    pub fn end(self) -> Result<[f32; 3], Error> {
        let end =
            std::array::from_fn(|i| self.start[i] + (self.direction[i] * self.query_distance));
        finite(end)?;
        Ok(end)
    }

    /// 0xf7fddd..0xf802cd. A hit in the query extension is proximity-only,
    /// not an active physical contact. The provider's flag must be supplied
    /// from its reviewed contract; it is not inferred from normal steepness.
    pub fn resolve(
        self,
        hit: QueryHit,
        policy: NormalPolicy,
    ) -> Result<Option<NativeContact>, Error> {
        finite(hit.normal.into_iter().chain([hit.distance]))?;
        if hit.distance < 0. || hit.distance > self.query_distance {
            return Err(Error::InvalidConstraint);
        }
        if hit.distance > self.nominal_distance {
            return Ok(None);
        }
        let normal = match policy {
            NormalPolicy::NormalizeSurface => normalize(hit.normal)?,
            NormalPolicy::CoreUp => self.direction.map(|v| -v),
            NormalPolicy::Blend { factor } => {
                finite([factor])?;
                let length = (((hit.normal[0] * hit.normal[0]) + (hit.normal[1] * hit.normal[1]))
                    + (hit.normal[2] * hit.normal[2]))
                    .sqrt();
                if length > 0.0001_f32 {
                    let inverse = 1. / length;
                    std::array::from_fn(|i| {
                        ((hit.normal[i] * inverse) * factor) - (self.direction[i] * (1. - factor))
                    })
                } else {
                    self.direction.map(|v| -v)
                }
            }
        };
        self.resolve_final(QueryHit { normal, ..hit })
    }

    /// Final-normal projection boundary at 0xf800ba. This is also used when
    /// another reviewed provider has already completed normal policy selection.
    pub fn resolve_final(self, hit: QueryHit) -> Result<Option<NativeContact>, Error> {
        finite(hit.normal.into_iter().chain([hit.distance]))?;
        if hit.distance < 0. || hit.distance > self.query_distance {
            return Err(Error::InvalidConstraint);
        }
        if hit.distance > self.nominal_distance {
            return Ok(None);
        }
        let normal = hit.normal;
        let hit_point =
            std::array::from_fn::<_, 3, _>(|i| self.start[i] + (self.direction[i] * hit.distance));
        let negative = normal.map(|v| -v);
        let cast_delta = std::array::from_fn::<_, 3, _>(|i| hit_point[i] - self.start[i]);
        // Native strict positive guard contains backward/degenerate contact.
        if dot(negative, cast_delta) <= 0. {
            return Ok(None);
        }
        let project = |point: [f32; 3]| {
            let delta = std::array::from_fn::<_, 3, _>(|i| point[i] - self.center[i]);
            let distance = dot(negative, delta);
            std::array::from_fn(|i| (distance * negative[i]) + self.center[i])
        };
        let contact = NativeContact {
            point_a: project(self.nominal_end),
            point_b: project(hit_point),
            normal,
            other_body: hit.other_body,
        };
        finite(contact.point_a.into_iter().chain(contact.point_b))?;
        Ok(Some(contact))
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct QueryHit {
    /// Native scalar ray distance, not the CollisionScene fraction.
    pub distance: f32,
    pub normal: [f32; 3],
    pub other_body: Option<usize>,
}

#[derive(Clone, Copy, Debug, PartialEq, serde::Deserialize, serde::Serialize)]
pub enum NormalPolicy {
    /// Provider's true flag: native D3DX normalization, contact class 1.
    NormalizeSurface,
    /// False flag and core+0x61c != 2: use current core up, contact class 2.
    CoreUp,
    /// False flag and core+0x61c == 2; factor is global+0x1a5ba68.
    /// The resulting blended normal is deliberately NOT normalized again.
    Blend { factor: f32 },
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct NativeContact {
    pub point_a: [f32; 3],
    pub point_b: [f32; 3],
    pub normal: [f32; 3],
    pub other_body: Option<usize>,
}

pub struct SceneContact {
    pub hit: CollisionHit,
    pub contact: Option<NativeContact>,
    /// Native +3f8/+408/+414: retained even for proximity-only hits, before
    /// physical-normal policy and nominal-distance admission.
    pub support_plane: crate::additional_rows::Plane,
}

/// Adapt the standalone scene's point ray to the native ray's scalar-distance
/// boundary. #1513 Terrain2SceneFeature sets the normal-provider flag true at
/// 0x6c911a; StaticModelFeature clears it at 0x6c109e. The supplied static policy
/// must therefore be CoreUp or Blend selected by core+0x61c/global+0x1a5ba68.
/// Raw BSP materials are NOT silently mapped to a native material index here.
pub fn cast_scene(
    scene: &CollisionScene,
    ray: ContactRay,
    static_policy: NormalPolicy,
) -> Result<Option<SceneContact>, &'static str> {
    if scene.environment().is_none() {
        return Err("contact_environment_not_loaded");
    }
    if matches!(static_policy, NormalPolicy::NormalizeSurface) {
        return Err("invalid_static_normal_policy");
    }
    let start = Vec3(ray.start.map(f64::from));
    let end = Vec3(ray.end().map_err(|_| "invalid_contact_ray")?.map(f64::from));
    match scene.vehicle_raycast(start, end)? {
        Trace::Clear => Ok(None),
        Trace::UnknownTerrain { .. } => Err("contact_terrain_not_loaded"),
        Trace::Hit { hit } => {
            let (normal, policy) = match hit {
                CollisionHit::AuthoredStatic { hit } => (hit.normal, static_policy),
                CollisionHit::Terrain { hit } => (hit.normal, NormalPolicy::NormalizeSurface),
            };
            let raw = QueryHit {
                distance: (hit.fraction() * f64::from(ray.query_distance)) as f32,
                normal: normal.0.map(|v| v as f32),
                other_body: None,
            };
            Ok(Some(SceneContact {
                hit,
                support_plane: crate::additional_rows::Plane {
                    point: std::array::from_fn(|i| ray.start[i] + ray.direction[i] * raw.distance),
                    normal: raw.normal,
                },
                contact: ray
                    .resolve(raw, policy)
                    .map_err(|_| "invalid_contact_result")?,
            }))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ray(center_y: f32) -> ContactRay {
        ContactRay::new(
            [10., center_y, 10.],
            [10., center_y, 10.],
            [0., 1., 0.],
            0.5,
            0.25,
        )
        .unwrap()
    }

    #[test]
    fn scene_contact_projects_wheel_bottom_and_surface_in_the_current_frame() {
        let scene = crate::collision::tests::flat_scene(-1.);
        let report = cast_scene(&scene, ray(0.25), NormalPolicy::CoreUp)
            .unwrap()
            .unwrap();
        assert!(matches!(report.hit, CollisionHit::Terrain { .. }));
        let contact = report.contact.unwrap();
        // Terrain normal normalization uses the host's RSQRTSS estimate.
        // This cross-CPU scene check tests geometry to one micrometre;
        // native captured bit comparisons remain same-host audit evidence.
        for (actual, expected) in contact
            .point_a
            .into_iter()
            .chain(contact.point_b)
            .zip([10., -0.25, 10., 10., 0., 10.])
        {
            assert!((actual - expected).abs() < 0.000001);
        }
        assert!((contact.normal[1] - 1.).abs() < 0.000001);
    }

    #[test]
    fn query_extension_does_not_fabricate_physical_support() {
        let scene = crate::collision::tests::flat_scene(-1.);
        let report = cast_scene(&scene, ray(0.625), NormalPolicy::CoreUp)
            .unwrap()
            .unwrap();
        assert!(report.contact.is_none());
        assert_eq!(report.support_plane.point, [10., 0., 10.]);
        assert_eq!(report.support_plane.normal, [0., 1., 0.]);
        let contact = ray(0.5)
            .resolve_final(QueryHit {
                distance: 1.,
                normal: [0., 1., 0.],
                other_body: None,
            })
            .unwrap();
        assert!(contact.is_some());
    }

    #[test]
    fn lost_coverage_and_invalid_provider_policy_are_errors() {
        let scene = crate::collision::tests::flat_scene(-1.);
        let mut missing = ray(0.25);
        missing.start[0] = 200.;
        assert_eq!(
            cast_scene(&scene, missing, NormalPolicy::CoreUp).err(),
            Some("contact_terrain_not_loaded")
        );
        assert_eq!(
            cast_scene(&scene, ray(0.25), NormalPolicy::NormalizeSurface).err(),
            Some("invalid_static_normal_policy")
        );
    }

    #[test]
    fn static_normal_blending_retains_nonunit_scale_and_rejects_backfaces() {
        let ray = ray(0.25);
        let hit = QueryHit {
            distance: 0.5,
            normal: [1., 0., 0.],
            other_body: Some(3),
        };
        let contact = ray
            .resolve(hit, NormalPolicy::Blend { factor: 0.5 })
            .unwrap()
            .unwrap();
        assert_eq!(contact.normal, [0.5, 0.5, 0.]);
        assert_eq!(contact.other_body, Some(3));
        assert!(
            ray.resolve_final(QueryHit {
                normal: [0., -1., 0.],
                ..hit
            })
            .unwrap()
            .is_none()
        );
    }

    #[test]
    fn material_selects_split_normal_and_tangent_rows_keep_cache_order() {
        let contact = NativeContact {
            point_a: [0., -0.25, 0.],
            point_b: [0.; 3],
            normal: [0., 1., 0.],
            other_body: None,
        };
        let rows = contact
            .rows(
                2,
                [1., 0., 0.],
                ContactMaterial {
                    correction_factor: 0.8,
                    correction_deadzone: 0.02,
                    split_position: true,
                    lateral_uses_track_axis: false,
                },
                ContactCaches {
                    normal: 1.,
                    tangent_374: 2.,
                    tangent_380: 3.,
                },
            )
            .unwrap();
        let Constraint::SplitSurface(normal) = &rows.constraints[0] else {
            panic!("split normal missing")
        };
        assert_eq!(normal.body, 2);
        assert_eq!(normal.cached_impulse, 1.);
        let Correction::Position { error, .. } = normal.correction else {
            panic!("contact correction missing")
        };
        assert_eq!(error, 0.25);
        let Constraint::Surface(lateral) = &rows.constraints[1] else {
            panic!("lateral row missing")
        };
        let Constraint::Surface(longitudinal) = &rows.constraints[2] else {
            panic!("longitudinal row missing")
        };
        assert_eq!(lateral.cached_impulse, 3.);
        assert_eq!(longitudinal.cached_impulse, 2.);
    }
}

#[derive(Clone, Copy, Debug)]
pub struct ContactMaterial {
    /// Native selected material +0x70/+0x74/+0x78.
    pub correction_factor: f32,
    pub correction_deadzone: f32,
    pub split_position: bool,
    /// Native selected material +0x98 chooses track direction instead of +0x380.
    pub lateral_uses_track_axis: bool,
}

#[derive(Clone, Copy, Debug, serde::Deserialize, serde::Serialize)]
pub struct ContactCaches {
    pub normal: f32,
    pub tangent_374: f32,
    pub tangent_380: f32,
}

pub struct ContactRows {
    /// Normal, tangent+0x380, tangent+0x374 in native producer call order.
    pub constraints: [Constraint; 3],
    pub tangents: Tangents,
}

impl NativeContact {
    /// Ordinary (unlocked) track branch of 0xf881a0 and 0xf87a00.
    /// Tangent bounds start as wide descriptors. The owner must apply 0xf899f0's
    /// warm-cache grip bounds before the first sweep, then the first-boundary
    /// callback updates bounds from newly published normal caches for phase 2.
    /// Locked/braked anchor branches require their separate owner state.
    pub fn rows(
        self,
        body: usize,
        forward: [f32; 3],
        material: ContactMaterial,
        caches: ContactCaches,
    ) -> Result<ContactRows, Error> {
        finite(
            self.point_a
                .into_iter()
                .chain(self.point_b)
                .chain(self.normal)
                .chain(forward)
                .chain([
                    material.correction_factor,
                    material.correction_deadzone,
                    caches.normal,
                    caches.tangent_374,
                    caches.tangent_380,
                ]),
        )?;
        let ts = tangents(forward, self.normal)?;
        let delta = std::array::from_fn::<_, 3, _>(|i| self.point_b[i] - self.point_a[i]);
        let correction = Correction::Position {
            factor: material.correction_factor,
            deadzone: material.correction_deadzone,
            error: dot(self.normal, delta),
        };
        let make = |axis, cache, correction, lower, upper, split| {
            if let Some(other) = self.other_body {
                let row = PairConstraint {
                    body_a: body,
                    body_b: other,
                    axis,
                    anchor_a: self.point_a,
                    anchor_b: self.point_b,
                    inverse_dt: 0.,
                    softness: 0.,
                    cached_impulse: cache,
                    correction,
                    limits: Limits::Bounded { lower, upper },
                };
                if split {
                    Constraint::SplitPair(row)
                } else {
                    Constraint::Pair(row)
                }
            } else {
                let row = SurfaceConstraint {
                    body,
                    axis,
                    anchor: self.point_a,
                    inverse_dt: 0.,
                    softness: 0.,
                    cached_impulse: cache,
                    correction,
                    lower,
                    upper,
                };
                if split {
                    Constraint::SplitSurface(row)
                } else {
                    Constraint::Surface(row)
                }
            }
        };
        let normal = make(
            self.normal.map(|v| -v),
            caches.normal,
            correction,
            0.,
            f32::MAX,
            material.split_position,
        );
        let lateral_axis = if material.lateral_uses_track_axis {
            forward
        } else {
            ts.tangent_380
        };
        let lateral = make(
            lateral_axis,
            caches.tangent_380,
            Correction::None,
            -f32::MAX,
            f32::MAX,
            false,
        );
        let longitudinal = make(
            ts.tangent_374,
            caches.tangent_374,
            Correction::None,
            -f32::MAX,
            f32::MAX,
            false,
        );
        Ok(ContactRows {
            constraints: [normal, lateral, longitudinal],
            tangents: ts,
        })
    }
}
