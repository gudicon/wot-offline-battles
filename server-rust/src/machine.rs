//! One explicit-settings Vehicle core and ten track bodies coupled to a map.
//! Engine, locked-wheel joints and optional helper eligibility have mandatory
//! producer interfaces; an absent implementation cannot masquerade as driving.
use crate::{
    body::lifecycle::RigidBody,
    chassis::{self, ContactCaches, ContactMaterial, ContactRay, NativeContact, NormalPolicy},
    collision::{CollisionHit, CollisionScene},
    simulation::{Constraint, StepReport},
    solver::{
        self,
        callbacks::{ImpulseSource, ReportGroup, TrackChassis},
        gimlet::Gimlet,
        helpers::Anchor,
        owner::{BodyRole, FrameReport, OwnerPhase, OwnerTimeSteps, PhaseInput, PhaseProducer},
        passes::{PassSettings, TrackPhaseState},
        rail::Rail,
    },
    suspension::{SpringMount, transform_mount},
    transmission::{self, Plan as Transmission},
    wheel_joint::{SlidingJoint, axle_rows},
};

pub const WHEEL_COUNT: usize = 10;
pub const CORE_BODY: usize = 0;

#[derive(Clone, Debug, PartialEq)]
pub enum Error {
    Physics(solver::Error),
    InvalidLayout,
    Contact { wheel: usize, code: &'static str },
    MissingMaterial { wheel: usize },
    MissingDynamics(&'static str),
}
impl From<solver::Error> for Error {
    fn from(error: solver::Error) -> Self {
        Self::Physics(error)
    }
}

#[derive(Clone, Copy, Debug)]
pub struct WheelSettings {
    pub spring: SpringMount,
    pub query_extension: f32,
    /// Native wheel +0 used by the lower-travel bound at 0xf876ea.
    pub joint_offset: f32,
    /// Runtime 0x1a5b9d4, not inferred from an initial-image value.
    pub joint_limit_deadzone: f32,
    /// Native wheel +0x3b8, distinct from contact report group +0x3b4.
    pub joint_report_group: usize,
    /// Native wheel +0x348; selects the current side control record.
    pub drive_control: usize,
}

#[derive(Clone, Debug)]
pub struct Settings {
    pub wheels: [WheelSettings; WHEEL_COUNT],
    /// Exact phase-owner forces, already converted to native tonne-based units.
    /// No mass/weight or gravity coefficient is reconstructed by this adapter.
    pub gravity_forces: Vec<[f32; 3]>,
    pub auxiliary_roles: Vec<BodyRole>,
    pub squared_alignment_threshold: f32,
    pub static_normal_policy: NormalPolicy,
    /// Selected native fields. Track row/group indices are rebound each phase.
    pub chassis: TrackChassis,
    pub report_group_count: usize,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ContactIdentity {
    Static {
        instance: u32,
        triangle: usize,
        material: u32,
    },
    Terrain {
        chunk: [i32; 2],
        cell: [usize; 2],
        triangle: u8,
    },
}
impl ContactIdentity {
    fn from_hit(hit: CollisionHit) -> Self {
        match hit {
            CollisionHit::AuthoredStatic { hit } => Self::Static {
                instance: hit.instance_id,
                triangle: hit.triangle_id,
                material: hit.material_index,
            },
            CollisionHit::Terrain { hit } => Self::Terrain {
                chunk: hit.chunk,
                cell: hit.cell,
                triangle: hit.triangle,
            },
        }
    }
}

#[derive(Clone, Copy, Debug)]
pub struct WheelMemory {
    pub contact: Option<ContactIdentity>,
    pub contact_caches: ContactCaches,
    pub spring_cache: f32,
    pub joint_caches: [f32; 3],
    pub axle_caches: [f32; 2],
    pub drive_cache: f32,
    pub friction: [f32; 2],
}

#[derive(Clone, Debug)]
pub struct State {
    /// Core at zero; wheel i at i+1; supplied engine/helper bodies after ten.
    pub bodies: Vec<RigidBody>,
    pub wheels: [WheelMemory; WHEEL_COUNT],
    pub accepted_frames: u64,
}

#[derive(Clone, Copy, Debug)]
pub struct Material {
    pub contact: ContactMaterial,
    pub longitudinal_scale: f32,
    pub lateral_scale: f32,
}

/// Maps actual hit metadata through selected native material resources.
/// There is no authored-BSP-index -> native-ID or terrain-material fallback.
pub trait Materials: Clone {
    fn resolve(&self, wheel: usize, hit: CollisionHit) -> Result<Material, Error>;
}

#[derive(Clone, Debug)]
pub struct Helpers {
    pub anchors: Vec<Anchor>,
    pub gimlet: Option<Gimlet>,
    pub rail: Option<Rail>,
    pub transmission: Transmission,
}

pub struct PrimaryContext<'a> {
    pub substep: u32,
    pub bodies: &'a mut [RigidBody],
    pub settings: PassSettings,
    pub chassis: &'a mut TrackChassis,
}

pub struct WheelContext<'a> {
    pub wheel: usize,
    pub bodies: &'a mut [RigidBody],
    pub contact: Option<NativeContact>,
    /// Index at which the returned native wheel joint/drive rows will begin.
    pub first_constraint: usize,
    pub settings: PassSettings,
}

/// Required native dynamics owner. Implementations apply engine/control forces,
/// produce lock/drive rows in native call order, and explicitly
/// establish the additional helper phase. No implementation is supplied here
/// that returns empty work for an unknown native operation.
pub trait Dynamics: Clone {
    fn begin_primary(&mut self, context: PrimaryContext<'_>) -> Result<(), Error>;
    fn wheel_rows(&mut self, context: WheelContext<'_>) -> Result<Vec<Constraint>, Error>;
    fn finish_primary(
        &mut self,
        bodies: &mut [RigidBody],
        settings: PassSettings,
        constraints: &mut Vec<Constraint>,
        chassis: &mut TrackChassis,
    ) -> Result<Helpers, Error>;
    fn additional(
        &mut self,
        bodies: &mut [RigidBody],
        settings: PassSettings,
    ) -> Result<Option<PhaseInput>, Error>;
    fn accept(
        &mut self,
        phase: OwnerPhase,
        bodies: &[RigidBody],
        input: &PhaseInput,
        report: &StepReport,
    ) -> Result<(), Error>;
}

#[derive(Clone)]
struct Producer<'a, D, M> {
    scene: &'a CollisionScene,
    config: &'a Settings,
    dynamics: D,
    materials: M,
    wheels: [WheelMemory; WHEEL_COUNT],
    contacts: [Option<[usize; 3]>; WHEEL_COUNT],
    springs: [usize; WHEEL_COUNT],
    joints: [[usize; 2]; WHEEL_COUNT],
    joint_limits: [Option<usize>; WHEEL_COUNT],
    axles: [[usize; 2]; WHEEL_COUNT],
    drives: [Option<usize>; WHEEL_COUNT],
}

impl<D: Dynamics, M: Materials> PhaseProducer for Producer<'_, D, M> {
    type Error = Error;

    fn produce(
        &mut self,
        phase: OwnerPhase,
        bodies: &mut [RigidBody],
        settings: PassSettings,
    ) -> Result<Option<PhaseInput>, Error> {
        let OwnerPhase::Primary { substep } = phase else {
            return self.dynamics.additional(bodies, settings);
        };
        for (body, &force) in bodies.iter_mut().zip(&self.config.gravity_forces) {
            body.buffers.clear_forces_and_main();
            body.buffers.force = force;
        }
        let mut chassis = self.config.chassis.clone();
        for (track, memory) in chassis.tracks.iter_mut().zip(&self.wheels) {
            track.friction = memory.friction;
        }
        self.dynamics.begin_primary(PrimaryContext {
            substep,
            bodies,
            settings,
            chassis: &mut chassis,
        })?;
        let mut constraints = Vec::new();
        let mut groups = vec![
            ReportGroup {
                constraints: vec![]
            };
            self.config.report_group_count
        ];
        self.contacts = [None; WHEEL_COUNT];
        for wheel in 0..WHEEL_COUNT {
            let body_index = wheel + 1;
            let wheel_settings = self.config.wheels[wheel];
            let mount =
                transform_mount(wheel_settings.spring.local_mount, &bodies[CORE_BODY].frame)?;
            let ray = ContactRay::new(
                bodies[body_index].frame.center,
                mount,
                bodies[CORE_BODY].frame.basis[1],
                wheel_settings.spring.radius,
                wheel_settings.query_extension,
            )?;
            let scene_contact =
                chassis::cast_scene(self.scene, ray, self.config.static_normal_policy)
                    .map_err(|code| Error::Contact { wheel, code })?;
            let mut native_contact = None;
            let track = &mut chassis.tracks[wheel];
            track.active = false;
            track.impulse = ImpulseSource::Constant(0.);
            if let Some(scene_contact) = scene_contact {
                if let Some(contact) = scene_contact.contact {
                    let identity = ContactIdentity::from_hit(scene_contact.hit);
                    let material = self.materials.resolve(wheel, scene_contact.hit)?;
                    let caches = if self.wheels[wheel].contact == Some(identity) {
                        self.wheels[wheel].contact_caches
                    } else {
                        ContactCaches {
                            normal: 0.,
                            tangent_374: 0.,
                            tangent_380: 0.,
                        }
                    };
                    let rows = contact.rows(
                        body_index,
                        bodies[body_index].frame.basis[0],
                        material.contact,
                        caches,
                    )?;
                    let first = constraints.len();
                    constraints.extend(rows.constraints);
                    let group = groups
                        .get_mut(track.report_group)
                        .ok_or(Error::InvalidLayout)?;
                    group.constraints.push(first);
                    track.active = true;
                    track.impulse = ImpulseSource::Constraint(first);
                    track.longitudinal_constraint = first + 2;
                    track.lateral_constraint = first + 1;
                    track.longitudinal_scale = material.longitudinal_scale;
                    track.lateral_scale = material.lateral_scale;
                    self.contacts[wheel] = Some([first, first + 1, first + 2]);
                    self.wheels[wheel].contact = Some(identity);
                    native_contact = Some(contact);
                }
            }
            if !track.active {
                self.wheels[wheel].contact = None;
                self.wheels[wheel].contact_caches = ContactCaches {
                    normal: 0.,
                    tangent_374: 0.,
                    tangent_380: 0.,
                };
            }
            constraints.extend(self.dynamics.wheel_rows(WheelContext {
                wheel,
                bodies,
                contact: native_contact,
                first_constraint: constraints.len(),
                settings,
            })?);
            // 0xf87649..0xf877cf: the ordinary sliding joint follows drive rows and
            // precedes the two angular axle rows and the spring producer.
            let lower_travel = -(((wheel_settings.spring.penetration
                + wheel_settings.spring.clearance)
                - wheel_settings.spring.radius)
                + wheel_settings.joint_offset);
            let joint = SlidingJoint {
                body_a: CORE_BODY,
                body_b: body_index,
                mount,
                wheel: bodies[body_index].frame.center,
                slide_axis: bodies[CORE_BODY].frame.basis[1],
                transverse_axes: [
                    bodies[CORE_BODY].frame.basis[0],
                    bodies[CORE_BODY].frame.basis[2],
                ],
                lower_travel,
                upper_travel: f32::MAX,
                correction_factor: 0.9,
                transverse_deadzone: 0.,
                limit_deadzone: wheel_settings.joint_limit_deadzone,
                caches: self.wheels[wheel].joint_caches,
            }
            .rows(settings)?;
            let first = constraints.len();
            self.joints[wheel] = [first, first + 1];
            self.joint_limits[wheel] = (joint.len() == 3).then_some(first + 2);
            groups
                .get_mut(wheel_settings.joint_report_group)
                .ok_or(Error::InvalidLayout)?
                .constraints
                .extend([first, first + 1]);
            constraints.extend(joint);
            let first = constraints.len();
            constraints.extend(axle_rows(
                CORE_BODY,
                body_index,
                &bodies[CORE_BODY].frame,
                &bodies[body_index].frame,
                self.wheels[wheel].axle_caches,
                settings,
            )?);
            self.axles[wheel] = [first, first + 1];
            let spring = wheel_settings.spring.produce(
                CORE_BODY,
                body_index,
                &bodies[CORE_BODY].frame,
                bodies[body_index].frame.center,
                self.wheels[wheel].spring_cache,
                settings,
            )?;
            self.springs[wheel] = constraints.len();
            constraints.push(Constraint::Pair(spring.constraint));
        }
        let helpers =
            self.dynamics
                .finish_primary(bodies, settings, &mut constraints, &mut chassis)?;
        let drive = &helpers.transmission;
        if drive.motor_body <= WHEEL_COUNT
            || drive.motor_body >= bodies.len()
            || !matches!(
                self.config
                    .auxiliary_roles
                    .get(drive.motor_body - WHEEL_COUNT - 1),
                Some(BodyRole::Vehicle)
            )
            || self
                .config
                .wheels
                .iter()
                .any(|wheel| wheel.drive_control >= drive.controls.len())
        {
            return Err(Error::InvalidLayout);
        }
        let wheels: [transmission::Wheel; WHEEL_COUNT] =
            std::array::from_fn(|wheel| transmission::Wheel {
                body: wheel + 1,
                control: self.config.wheels[wheel].drive_control,
                contact: self.contacts[wheel].is_some(),
                axis: bodies[wheel + 1].frame.basis[0],
                cached_impulse: self.wheels[wheel].drive_cache,
            });
        self.drives = [None; WHEEL_COUNT];
        for link in drive.rows(&wheels, settings)? {
            self.drives[link.wheel] = Some(constraints.len());
            constraints.push(Constraint::MixedPair(link.constraint));
        }
        let callbacks = TrackPhaseState {
            groups,
            chassis: vec![chassis],
            report_sums: vec![],
            track_loads: vec![],
            anchors: vec![helpers.anchors],
            gimlets: vec![helpers.gimlet],
            rails: vec![helpers.rail],
        };
        let mut roles = vec![BodyRole::Vehicle];
        roles.extend((0..WHEEL_COUNT).map(|_| BodyRole::Track {
            core: CORE_BODY,
            squared_threshold: self.config.squared_alignment_threshold,
        }));
        roles.extend_from_slice(&self.config.auxiliary_roles);
        Ok(Some(PhaseInput {
            constraints,
            roles,
            callbacks: Some(callbacks),
        }))
    }

    fn accept(
        &mut self,
        phase: OwnerPhase,
        bodies: &[RigidBody],
        input: &PhaseInput,
        report: &StepReport,
    ) -> Result<(), Error> {
        if matches!(phase, OwnerPhase::Primary { .. }) {
            let callbacks = input.callbacks.as_ref().ok_or(Error::InvalidLayout)?;
            let chassis = callbacks.chassis.first().ok_or(Error::InvalidLayout)?;
            for wheel in 0..WHEEL_COUNT {
                let impulse = |index: usize| {
                    report
                        .rows
                        .get(index)
                        .map(|row| row.impulse())
                        .ok_or(Error::InvalidLayout)
                };
                self.wheels[wheel].spring_cache = impulse(self.springs[wheel])?;
                for (slot, index) in self.joints[wheel].into_iter().enumerate() {
                    self.wheels[wheel].joint_caches[slot] = impulse(index)?;
                }
                if let Some(index) = self.joint_limits[wheel] {
                    self.wheels[wheel].joint_caches[2] = impulse(index)?;
                }
                for (slot, index) in self.axles[wheel].into_iter().enumerate() {
                    self.wheels[wheel].axle_caches[slot] = impulse(index)?;
                }
                if let Some(index) = self.drives[wheel] {
                    self.wheels[wheel].drive_cache = impulse(index)?;
                }
                if let Some([normal, lateral, longitudinal]) = self.contacts[wheel] {
                    self.wheels[wheel].contact_caches = ContactCaches {
                        normal: impulse(normal)?,
                        tangent_374: impulse(longitudinal)?,
                        tangent_380: impulse(lateral)?,
                    };
                }
                self.wheels[wheel].friction = chassis
                    .tracks
                    .get(wheel)
                    .ok_or(Error::InvalidLayout)?
                    .friction;
            }
        }
        self.dynamics.accept(phase, bodies, input, report)
    }
}

impl State {
    /// Advance all substeps against the same immutable map. Contact queries use
    /// updated core/wheel poses on every substep. Failures preserve the complete
    /// machine, controller/cache state and accepted-frame identity.
    pub fn advance<D: Dynamics, M: Materials>(
        &mut self,
        scene: &CollisionScene,
        config: &Settings,
        dynamics: &mut D,
        materials: &M,
        timing: OwnerTimeSteps,
        budgets: Budgets,
    ) -> Result<FrameReport, Error> {
        let count = 1 + WHEEL_COUNT + config.auxiliary_roles.len();
        if self.bodies.len() != count
            || config.gravity_forces.len() != count
            || config.chassis.tracks.len() != WHEEL_COUNT
            || config.report_group_count == 0
            || config
                .wheels
                .iter()
                .any(|wheel| wheel.joint_report_group >= config.report_group_count)
            || config
                .chassis
                .tracks
                .iter()
                .any(|track| track.report_group >= config.report_group_count)
        {
            return Err(Error::InvalidLayout);
        }
        let next_frame = self
            .accepted_frames
            .checked_add(1)
            .ok_or(Error::InvalidLayout)?;
        let mut bodies = self.bodies.clone();
        let mut producer = Producer {
            scene,
            config,
            dynamics: dynamics.clone(),
            materials: materials.clone(),
            wheels: self.wheels,
            contacts: [None; WHEEL_COUNT],
            springs: [0; WHEEL_COUNT],
            joints: [[0; 2]; WHEEL_COUNT],
            joint_limits: [None; WHEEL_COUNT],
            axles: [[0; 2]; WHEEL_COUNT],
            drives: [None; WHEEL_COUNT],
        };
        let report = timing.advance_frame(
            &mut bodies,
            &mut producer,
            budgets.phases,
            budgets.channel_updates,
        )?;
        self.bodies = bodies;
        self.wheels = producer.wheels;
        self.accepted_frames = next_frame;
        *dynamics = producer.dynamics;
        Ok(report)
    }
}

#[derive(Clone, Copy, Debug)]
pub struct Budgets {
    pub phases: u32,
    pub channel_updates: u64,
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{orientation::FrameState, solver::callbacks::Track, spring::Spring};

    // These explicit synthetic settings exercise transaction ownership only.
    // They do not stand in for a selected retail vehicle or its drivetrain.
    fn fixture() -> (State, Settings) {
        let identity = [[1., 0., 0.], [0., 1., 0.], [0., 0., 1.]];
        let body = RigidBody::new(
            FrameState {
                basis: identity,
                center: [10., 0.6, 10.],
                local_inverse_inertia: identity,
                normalization_count: 100,
            },
            1.,
            [0.; 3],
            [0.; 3],
            true,
        )
        .unwrap();
        let wheel = WheelMemory {
            contact: None,
            contact_caches: ContactCaches {
                normal: 0.,
                tangent_374: 0.,
                tangent_380: 0.,
            },
            spring_cache: 0.,
            joint_caches: [0.; 3],
            axle_caches: [0.; 2],
            drive_cache: 0.,
            friction: [0.; 2],
        };
        let track = Track {
            friction: [0.; 2],
            report_group: 0,
            active: false,
            impulse: ImpulseSource::Constant(0.),
            factor_index: 0,
            longitudinal_scale: 1.,
            lateral_scale: 1.,
            longitudinal_constraint: 0,
            lateral_constraint: 0,
        };
        (
            State {
                bodies: vec![body; 12],
                wheels: [wheel; 10],
                accepted_frames: 7,
            },
            Settings {
                wheels: [WheelSettings {
                    spring: SpringMount {
                        local_mount: [0.; 3],
                        reference_axis: 0.,
                        axis_factor: 0.,
                        penetration: 0.,
                        clearance: 0.1,
                        radius: 0.4,
                        rest_compression: 0.1,
                        spring: Spring {
                            stiffness0: 1.,
                            stiffness1: 1.,
                            factor: 1.,
                        },
                        damping: 1.,
                    },
                    query_extension: 0.,
                    joint_offset: 0.,
                    joint_limit_deadzone: 0.02,
                    joint_report_group: 0,
                    drive_control: 0,
                }; 10],
                gravity_forces: vec![[0., -1., 0.]; 12],
                auxiliary_roles: vec![BodyRole::Vehicle],
                squared_alignment_threshold: 1e-8,
                static_normal_policy: NormalPolicy::CoreUp,
                chassis: TrackChassis {
                    owner_mode_0: 1.,
                    owner_mode_4: 1.,
                    load_divisor: 10,
                    impulse_cap_scale: 1.,
                    impulse_gain: 1.,
                    load_gain: 1.,
                    bound_scale: 1.,
                    any_brake: false,
                    paired_mode: false,
                    brake_factors: [1.; 2],
                    tracks: vec![track; 10],
                },
                report_group_count: 1,
            },
        )
    }

    #[derive(Clone)]
    struct TestMaterials {
        reject: Option<usize>,
    }
    impl Materials for TestMaterials {
        fn resolve(&self, wheel: usize, _: CollisionHit) -> Result<Material, Error> {
            if self.reject == Some(wheel) {
                return Err(Error::MissingMaterial { wheel });
            }
            Ok(Material {
                contact: ContactMaterial {
                    correction_factor: 1.,
                    correction_deadzone: 0.02,
                    split_position: false,
                    lateral_uses_track_axis: false,
                },
                longitudinal_scale: 1.,
                lateral_scale: 1.,
            })
        }
    }

    #[derive(Clone, Debug, PartialEq)]
    struct TransactionProbe {
        produced: usize,
        accepted: usize,
        reject_additional: bool,
        motor_torque: f32,
    }
    impl Dynamics for TransactionProbe {
        fn begin_primary(&mut self, context: PrimaryContext<'_>) -> Result<(), Error> {
            self.produced += 1;
            context.bodies[11].buffers.torque[0] = self.motor_torque;
            Ok(())
        }
        fn wheel_rows(&mut self, _: WheelContext<'_>) -> Result<Vec<Constraint>, Error> {
            Ok(vec![])
        }
        fn finish_primary(
            &mut self,
            _: &mut [RigidBody],
            _: PassSettings,
            _: &mut Vec<Constraint>,
            _: &mut TrackChassis,
        ) -> Result<Helpers, Error> {
            Ok(Helpers {
                anchors: vec![],
                gimlet: None,
                rail: None,
                transmission: Transmission {
                    motor_body: 11,
                    controls: vec![transmission::Control {
                        ratio: 1.,
                        torque_limit: f32::MAX,
                    }],
                    require_both_contacts: false,
                },
            })
        }
        fn additional(
            &mut self,
            _: &mut [RigidBody],
            _: PassSettings,
        ) -> Result<Option<PhaseInput>, Error> {
            if !self.reject_additional {
                return Ok(None);
            }
            assert!(self.accepted > 0);
            Err(Error::MissingDynamics(
                "test rejects additional phase after primary acceptance",
            ))
        }
        fn accept(
            &mut self,
            _: OwnerPhase,
            _: &[RigidBody],
            _: &PhaseInput,
            _: &StepReport,
        ) -> Result<(), Error> {
            self.accepted += 1;
            Ok(())
        }
    }

    #[test]
    fn material_and_late_phase_errors_do_not_publish_partial_machine_frames() {
        let scene = crate::collision::tests::flat_scene(0.5);
        for rejected_wheel in [Some(3), None] {
            let (mut state, settings) = fixture();
            let original = state.clone();
            let mut dynamics = TransactionProbe {
                produced: 0,
                accepted: 0,
                reject_additional: true,
                motor_torque: 12.,
            };
            let error = state
                .advance(
                    &scene,
                    &settings,
                    &mut dynamics,
                    &TestMaterials {
                        reject: rejected_wheel,
                    },
                    OwnerTimeSteps::from_owner(0.01, 2, 1, 2).unwrap(),
                    Budgets {
                        phases: 3,
                        channel_updates: 10000,
                    },
                )
                .unwrap_err();
            assert_eq!(
                error,
                match rejected_wheel {
                    Some(wheel) => Error::MissingMaterial { wheel },
                    None => Error::MissingDynamics(
                        "test rejects additional phase after primary acceptance"
                    ),
                }
            );
            assert_eq!(state.bodies, original.bodies);
            assert_eq!(state.accepted_frames, original.accepted_frames);
            assert_eq!(
                dynamics,
                TransactionProbe {
                    produced: 0,
                    accepted: 0,
                    reject_additional: true,
                    motor_torque: 12.,
                }
            );
            for (actual, saved) in state.wheels.iter().zip(original.wheels) {
                assert_eq!(actual.contact, saved.contact);
                assert_eq!(actual.spring_cache, saved.spring_cache);
                assert_eq!(actual.joint_caches, saved.joint_caches);
                assert_eq!(actual.axle_caches, saved.axle_caches);
                assert_eq!(actual.drive_cache, saved.drive_cache);
                assert_eq!(actual.friction, saved.friction);
                assert_eq!(actual.contact_caches.normal, saved.contact_caches.normal);
                assert_eq!(
                    actual.contact_caches.tangent_374,
                    saved.contact_caches.tangent_374
                );
                assert_eq!(
                    actual.contact_caches.tangent_380,
                    saved.contact_caches.tangent_380
                );
            }
        }
    }

    #[test]
    fn successive_machine_frames_transfer_motor_torque_through_supported_wheels() {
        let scene = crate::collision::tests::flat_scene(0.5);
        let (mut state, mut settings) = fixture();
        // Start the synthetic assembly at wheel-radius clearance, with each
        // mount below the wheel center so the native lower stop is satisfied.
        for body in &mut state.bodies {
            body.frame.center[1] = 0.9;
        }
        for wheel in &mut settings.wheels {
            wheel.spring.local_mount[1] = -0.3;
        }
        settings.gravity_forces[11] = [0.; 3];
        let mut dynamics = TransactionProbe {
            produced: 0,
            accepted: 0,
            reject_additional: false,
            motor_torque: 12.,
        };
        let initial_z = state.bodies[CORE_BODY].frame.center[2];
        let timing = OwnerTimeSteps::from_owner(0.01, 2, 4, 20).unwrap();
        for frame in 0..20 {
            state
                .advance(
                    &scene,
                    &settings,
                    &mut dynamics,
                    &TestMaterials { reject: None },
                    timing,
                    Budgets {
                        phases: 3,
                        channel_updates: 100000,
                    },
                )
                .unwrap_or_else(|error| {
                    panic!(
                        "frame {frame}: {error:?}; core {:?}",
                        state.bodies[0].frame.center
                    )
                });
        }
        assert_eq!(state.accepted_frames, 27);
        assert_eq!(dynamics.accepted, 40);
        assert!(state.bodies[11].angular_velocity[0].abs() > 0.01);
        assert!((state.bodies[CORE_BODY].frame.center[2] - initial_z).abs() > 0.00001);
        assert!(state.wheels.iter().any(|wheel| wheel.drive_cache != 0.));
        assert!(
            state
                .wheels
                .iter()
                .any(|wheel| wheel.contact_caches.normal != 0.)
        );
    }
}
