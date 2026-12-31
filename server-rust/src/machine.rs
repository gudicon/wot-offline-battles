//! One explicit-settings Vehicle core and ten track bodies coupled to a map.
//! Engine, remaining drive work and optional helper eligibility have mandatory
//! producer interfaces; an absent implementation cannot masquerade as driving.
use crate::{
    body::lifecycle::RigidBody,
    chassis::{self, ContactCaches, ContactMaterial, ContactRay, NativeContact, NormalPolicy},
    collision::{CollisionHit, CollisionScene},
    material_settings::{ContactKind, GroundOwner},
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
    /// Original native body mass at wheel +0x1c, not inverse-mass inversion.
    pub body_mass: f32,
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
    /// Effective 0x1a5ba00/04; rebound from current side brake flags each
    /// substep, rather than retaining a previously selected per-side pair.
    pub brake_factors: solver::callbacks::BrakeFactors,
    pub roller_friction: crate::roller_friction::Settings,
    pub report_group_count: usize,
    /// Explicit runtime 0x2131b14, not its PE-loader default.
    pub force_wheel_lock: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Deserialize, serde::Serialize)]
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
                material: hit.material_flags,
            },
            CollisionHit::Terrain { hit } => Self::Terrain {
                chunk: hit.chunk,
                cell: hit.cell,
                triangle: hit.triangle,
            },
        }
    }
}

#[derive(Clone, Copy, Debug, serde::Deserialize, serde::Serialize)]
pub struct WheelMemory {
    pub contact: Option<ContactIdentity>,
    /// Native +0x3f0 persists when contact is lost; +0x3c8 is separate.
    /// None is the native constructor's zero class, before a first contact.
    pub last_contact_kind: Option<ContactKind>,
    pub contact_caches: ContactCaches,
    pub spring_cache: f32,
    pub joint_caches: [f32; 3],
    pub axle_caches: [f32; 2],
    pub drive_cache: f32,
    pub brake_cache: f32,
    /// Native wheel +0x49c; independent of the +0x4a8 brake cache.
    pub lock_cache: f32,
    pub friction: [f32; 2],
    /// Native +0x3a0: first-boundary report sum, not the final row cache.
    /// Parent helpers read the retained value before this phase's callback.
    pub report_load: f32,
    /// Native +0x3b0, the current longitudinal profile value before slip.
    pub profile_factor: f32,
}

#[derive(Clone, Debug)]
pub struct State {
    /// Core at zero; wheel i at i+1; supplied engine/helper bodies after ten.
    pub bodies: Vec<RigidBody>,
    pub wheels: [WheelMemory; WHEEL_COUNT],
    pub accepted_frames: u64,
    /// Chassis +0x13c: shared forward-row cache, not a per-wheel cache.
    pub slope_cache: f32,
}

#[derive(Clone, Copy, Debug)]
pub struct Material {
    pub contact: ContactMaterial,
    /// Material/mode coefficients. `fixed`/`owner_boost_flags` come from the
    /// Tank snapshot; `side_slip_flags` come from this phase's side contacts.
    pub slip: crate::slip::Parameters,
    pub slope: crate::slope_resistance::Parameters,
    pub grip: crate::material_settings::GripPair,
}

/// Owns selected resources and shared Chassis ground across frames. Preparing
/// ground precedes control planning and row construction. Contact class is
/// supplied by acquisition; raw BSP materials never become inferred native IDs.
pub trait Materials: Clone {
    fn prepare_ground(
        &mut self,
        core_position: [f32; 3],
        contact_kinds: [Option<ContactKind>; WHEEL_COUNT],
    ) -> Result<GroundOwner, Error>;
    fn resolve(&self, wheel: usize, kind: ContactKind) -> Result<Material, Error>;
    fn resistance(&self) -> Result<crate::wheel_resistance::Settings, Error>;
    fn helper_material(&self) -> Result<HelperMaterial, Error>;
}

#[derive(Clone, Copy, Debug)]
pub struct HelperMaterial {
    pub record: crate::material_settings::GroundRecord,
    pub rail_blend: [f32; 2],
    pub category: u32,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Helpers {
    pub anchors: Vec<Anchor>,
    pub gimlet: Option<Gimlet>,
    pub rail: Option<Rail>,
}

pub struct PrimaryContext<'a> {
    pub substep: u32,
    pub bodies: &'a mut [RigidBody],
    pub settings: PassSettings,
    pub chassis: &'a mut TrackChassis,
    /// Per-wheel +0x3bc for this phase; concrete Dynamics derives it from the
    /// current chassis correction, before implicit spring production.
    pub spring_axes: &'a mut [f32; WHEEL_COUNT],
    /// Native parent/motor/helper rows precede chassis/wheel rows.
    pub constraints: &'a mut Vec<Constraint>,
    /// Prepared shared ground. +0x14 factor is distinct from the planner's
    /// selected Chassis +0x18 factor; ground-record +0x24 is rotationFactor.
    pub ground: GroundOwner,
    pub previous_report_loads: [f32; WHEEL_COUNT],
    pub previous_profile_factors: [f32; WHEEL_COUNT],
    pub helper_material: HelperMaterial,
    pub previous_helper_material: HelperMaterial,
}

pub struct WheelContext<'a> {
    pub wheel: usize,
    pub bodies: &'a mut [RigidBody],
    pub contact: Option<NativeContact>,
    pub support_plane: Option<crate::additional_rows::Plane>,
    /// Index at which the returned native wheel joint/drive rows will begin.
    pub first_constraint: usize,
    pub settings: PassSettings,
    pub ground: GroundOwner,
    pub profile_factor: f32,
    pub side_contacts: [bool; 2],
}

pub struct WheelWork {
    pub rows: Vec<Constraint>,
}

/// Required native dynamics owner. Implementations apply engine/control forces,
/// produce remaining drive rows in native call order, and explicitly
/// establish the additional helper phase. No implementation is supplied here
/// that returns empty work for an unknown native operation.
pub trait Dynamics: Clone {
    fn begin_primary(&mut self, context: PrimaryContext<'_>) -> Result<Transmission, Error>;
    fn wheel_rows(&mut self, context: WheelContext<'_>) -> Result<WheelWork, Error>;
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
        bodies: &mut [RigidBody],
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
    brakes: [Option<usize>; WHEEL_COUNT],
    locks: [Option<usize>; WHEEL_COUNT],
    slope_cache: f32,
    slope_row: Option<usize>,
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
        for (index, (body, &force)) in bodies
            .iter_mut()
            .zip(&self.config.gravity_forces)
            .enumerate()
        {
            // The final helper is not a primary Vehicle/Object. Its buffers
            // survive until f8b7e0 acceptance, including when eligibility skips
            // that phase. Do not apply primary gravity or force reset to it.
            if index > WHEEL_COUNT
                && matches!(
                    self.config.auxiliary_roles.get(index - WHEEL_COUNT - 1),
                    Some(BodyRole::AdditionalHelper | BodyRole::Unchanged)
                )
            {
                continue;
            }
            body.buffers.clear_forces_and_main();
            body.buffers.force = force;
        }
        let mut chassis = self.config.chassis.clone();
        for (track, memory) in chassis.tracks.iter_mut().zip(&self.wheels) {
            track.friction = memory.friction;
        }
        if self
            .config
            .wheels
            .iter()
            .any(|wheel| wheel.drive_control >= 2)
        {
            return Err(Error::InvalidLayout);
        }
        // Acquisition publishes class only on accepted projection at f801af.
        // Native wheel reset clears active support but retains that class.
        let mut side_contacts = [false; 2];
        let mut acquired = Vec::with_capacity(WHEEL_COUNT);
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
            if let Some(hit) = scene_contact.as_ref().filter(|hit| hit.contact.is_some()) {
                side_contacts[wheel_settings.drive_control] = true;
                self.wheels[wheel].last_contact_kind = Some(match hit.hit {
                    CollisionHit::Terrain { .. } => ContactKind::Terrain,
                    CollisionHit::AuthoredStatic { .. } => ContactKind::StaticObject,
                });
            }
            acquired.push((mount, scene_contact));
        }
        let previous_helper_material = self.materials.helper_material()?;
        let ground = self.materials.prepare_ground(
            bodies[CORE_BODY].frame.center,
            self.wheels.map(|wheel| wheel.last_contact_kind),
        )?;
        let mut constraints = Vec::new();
        let mut spring_axes = self.config.wheels.map(|w| w.spring.axis_factor);
        let drive = self.dynamics.begin_primary(PrimaryContext {
            substep,
            bodies,
            settings,
            chassis: &mut chassis,
            spring_axes: &mut spring_axes,
            constraints: &mut constraints,
            ground,
            previous_report_loads: self.wheels.map(|wheel| wheel.report_load),
            previous_profile_factors: self.wheels.map(|wheel| wheel.profile_factor),
            helper_material: self.materials.helper_material()?,
            previous_helper_material,
        })?;
        if drive.controls.len() != 2
            || drive.motor_body <= WHEEL_COUNT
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
        chassis.paired_mode = drive.frame.paired_mode;
        chassis.any_brake = drive.controls.iter().any(|control| control.brake_flag);
        chassis.brake_factors = self
            .config
            .brake_factors
            .select([drive.controls[0].brake_flag, drive.controls[1].brake_flag]);
        chassis.bound_scale = self.config.roller_friction.scale(
            acquired.iter().filter_map(|(_, hit)| {
                let hit = hit.as_ref()?;
                let normal = hit.contact.as_ref()?.normal;
                let kind = match hit.hit {
                    CollisionHit::Terrain { .. } => ContactKind::Terrain,
                    CollisionHit::AuthoredStatic { .. } => ContactKind::StaticObject,
                };
                Some((kind, normal))
            }),
            bodies[CORE_BODY].frame.basis[1],
        )?;
        self.brakes = [None; WHEEL_COUNT];
        self.locks = [None; WHEEL_COUNT];
        self.slope_row = None;
        let wheel_center = crate::slope_resistance::wheel_center(
            &self
                .config
                .wheels
                .iter()
                .enumerate()
                .map(|(i, wheel)| (wheel.body_mass, bodies[i + 1].frame.center))
                .collect::<Vec<_>>(),
        )?;
        let mut groups = vec![
            ReportGroup {
                constraints: vec![]
            };
            self.config.report_group_count
        ];
        self.contacts = [None; WHEEL_COUNT];
        let mut warm_normals = [0.; WHEEL_COUNT];
        for (wheel, ((mount, scene_contact), warm_normal)) in acquired
            .into_iter()
            .zip(warm_normals.iter_mut())
            .enumerate()
        {
            let body_index = wheel + 1;
            let wheel_settings = self.config.wheels[wheel];
            let mut native_contact = None;
            let support_plane = scene_contact.as_ref().map(|c| c.support_plane);
            let mut slope_parameters = None;
            let track = &mut chassis.tracks[wheel];
            // f89792 -> f807cf/f807d9 clears both published factors before
            // acquisition. Helpers above have already read the prior values.
            track.friction = [0.; 2];
            self.wheels[wheel].profile_factor = 1.;
            track.active = false;
            track.impulse = ImpulseSource::Constant(0.);
            if let Some(scene_contact) = scene_contact {
                if let Some(contact) = scene_contact.contact {
                    let identity = ContactIdentity::from_hit(scene_contact.hit);
                    let kind = self.wheels[wheel]
                        .last_contact_kind
                        .ok_or(Error::MissingMaterial { wheel })?;
                    let mut material = self.materials.resolve(wheel, kind)?;
                    material.slip.material_scales = material.grip.scales(contact.normal[1])?;
                    self.wheels[wheel].profile_factor = material.slip.material_scales[0];
                    slope_parameters = Some(material.slope);
                    material.slip.fixed = drive.frame.fixed_slip();
                    material.slip.owner_boost_flags = drive.frame.boost_flags();
                    material.slip.side_slip_flags = side_contacts;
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
                    let scales = material.slip.scales(
                        &bodies[body_index],
                        contact.point_a,
                        rows.tangents,
                    )?;
                    *warm_normal = caches.normal;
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
                    track.longitudinal_scale = scales[0];
                    track.lateral_scale = scales[1];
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
            let drive_wheel = transmission::Wheel {
                body: body_index,
                control: wheel_settings.drive_control,
                contact: native_contact.is_some(),
                axis: bodies[body_index].frame.basis[0],
                cached_impulse: self.wheels[wheel].drive_cache,
            };
            if let Some(row) = transmission::brake_row(
                CORE_BODY,
                drive_wheel,
                drive.controls[wheel_settings.drive_control],
                self.wheels[wheel].brake_cache,
                settings,
            )? {
                self.brakes[wheel] = Some(constraints.len());
                constraints.push(Constraint::MixedPair(row));
            }
            if let Some(row) = transmission::lock_row(
                drive_wheel,
                drive.controls[wheel_settings.drive_control],
                drive.frame,
                self.config.force_wheel_lock,
                self.wheels[wheel].lock_cache,
                settings,
            )? {
                self.locks[wheel] = Some(constraints.len());
                constraints.push(Constraint::MixedSurface(row));
            }
            let work = self.dynamics.wheel_rows(WheelContext {
                wheel,
                bodies,
                contact: native_contact,
                support_plane,
                first_constraint: constraints.len(),
                settings,
                ground,
                profile_factor: self.wheels[wheel].profile_factor,
                side_contacts,
            })?;
            let lock_row = match self.locks[wheel] {
                Some(index) => Some(constraints.get_mut(index).ok_or(Error::InvalidLayout)?),
                None => None,
            };
            let core_up_y = bodies[CORE_BODY].frame.basis[1][1];
            let body = &mut bodies[body_index];
            if native_contact.is_some() && drive.controls[wheel_settings.drive_control].brake == 0.
            {
                self.materials
                    .resistance()?
                    .evaluate(crate::wheel_resistance::Input {
                        contact: native_contact.is_some(),
                        core_up_y,
                        ratio: drive.controls[wheel_settings.drive_control].ratio,
                        brake: drive.controls[wheel_settings.drive_control].brake,
                        axis: body.frame.basis[0],
                        contact_normal: native_contact.map_or([0.; 3], |contact| contact.normal),
                        angular_velocity: body.angular_velocity,
                        normal_cache: *warm_normal,
                        ground_factor: ground.factor,
                        has_lock_row: self.locks[wheel].is_some(),
                    })?
                    .apply(body, lock_row)?;
            }
            if let Some(contact) = native_contact {
                let parameters = slope_parameters.ok_or(Error::MissingMaterial { wheel })?;
                let core = &bodies[CORE_BODY];
                if let Some(contribution) =
                    parameters.contribution(crate::slope_resistance::Input {
                        contact: true,
                        core_up_y: core.frame.basis[1][1],
                        core_velocity: core.linear_velocity,
                        core_forward: core.frame.basis[2],
                        wheel_axis: bodies[body_index].frame.basis[0],
                        contact_normal: contact.normal,
                        normal_cache: *warm_normal,
                    })?
                {
                    let index = if let Some(index) = self.slope_row {
                        index
                    } else {
                        let index = constraints.len();
                        constraints.push(Constraint::Surface(crate::slope_resistance::row(
                            CORE_BODY,
                            core.frame.basis[2],
                            wheel_center,
                            self.slope_cache,
                            settings,
                        )?));
                        self.slope_row = Some(index);
                        index
                    };
                    let Some(Constraint::Surface(row)) = constraints.get_mut(index) else {
                        return Err(Error::InvalidLayout);
                    };
                    [row.lower, row.upper] =
                        crate::slope_resistance::add_bounds([row.lower, row.upper], contribution)?;
                }
            }
            constraints.extend(work.rows);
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
            let mut spring_mount = wheel_settings.spring;
            spring_mount.axis_factor = spring_axes[wheel];
            let spring = spring_mount.produce(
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
        // 0xf899f0 calls 0xf89090 and sets tangent bounds before any sweep.
        // Reusing only the later first-boundary callback would allow unlimited
        // initial friction. New contact identities must contribute zero caches.
        let mut warm_chassis = chassis.clone();
        for (track, cache) in warm_chassis.tracks.iter_mut().zip(warm_normals) {
            track.impulse = ImpulseSource::Constant(cache);
        }
        let grip = warm_chassis.grip(&[])?;
        for limit in grip.limits {
            match constraints
                .get_mut(limit.constraint)
                .ok_or(solver::Error::InvalidConstraint)?
            {
                Constraint::Surface(row) | Constraint::SplitSurface(row) => {
                    row.lower = limit.lower;
                    row.upper = limit.upper;
                }
                Constraint::Pair(row) | Constraint::SplitPair(row) => {
                    row.limits = solver::Limits::Bounded {
                        lower: limit.lower,
                        upper: limit.upper,
                    };
                }
                _ => return Err(solver::Error::InvalidConstraint.into()),
            }
        }
        for (track, friction) in chassis.tracks.iter_mut().zip(grip.track_friction) {
            track.friction = friction;
        }
        let helpers =
            self.dynamics
                .finish_primary(bodies, settings, &mut constraints, &mut chassis)?;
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
            track_loads: vec![self.wheels.iter().map(|wheel| wheel.report_load).collect()],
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
        bodies: &mut [RigidBody],
        input: &PhaseInput,
        report: &StepReport,
    ) -> Result<(), Error> {
        if matches!(phase, OwnerPhase::Primary { .. }) {
            self.slope_cache = solver::cache::publish(&report.rows, self.slope_row)?;
            let callbacks = input.callbacks.as_ref().ok_or(Error::InvalidLayout)?;
            let chassis = callbacks.chassis.first().ok_or(Error::InvalidLayout)?;
            let loads = callbacks.track_loads.first().ok_or(Error::InvalidLayout)?;
            if loads.len() != WHEEL_COUNT || !loads.iter().all(|load| load.is_finite()) {
                return Err(Error::InvalidLayout);
            }
            for (wheel, &load) in loads.iter().enumerate() {
                self.wheels[wheel].report_load = load;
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
                self.wheels[wheel].joint_caches[2] =
                    solver::cache::publish(&report.rows, self.joint_limits[wheel])?;
                for (slot, index) in self.axles[wheel].into_iter().enumerate() {
                    self.wheels[wheel].axle_caches[slot] = impulse(index)?;
                }
                self.wheels[wheel].drive_cache =
                    solver::cache::publish(&report.rows, self.drives[wheel])?;
                self.wheels[wheel].brake_cache =
                    solver::cache::publish(&report.rows, self.brakes[wheel])?;
                self.wheels[wheel].lock_cache =
                    solver::cache::publish(&report.rows, self.locks[wheel])?;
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
        materials: &mut M,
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
            brakes: [None; WHEEL_COUNT],
            locks: [None; WHEEL_COUNT],
            slope_cache: self.slope_cache,
            slope_row: None,
        };
        let report = timing.advance_frame(
            &mut bodies,
            &mut producer,
            budgets.phases,
            budgets.channel_updates,
        )?;
        self.bodies = bodies;
        self.wheels = producer.wheels;
        self.slope_cache = producer.slope_cache;
        self.accepted_frames = next_frame;
        *dynamics = producer.dynamics;
        *materials = producer.materials;
        Ok(report)
    }
}

#[derive(Clone, Copy, Debug, serde::Deserialize, serde::Serialize)]
pub struct Budgets {
    pub phases: u32,
    pub channel_updates: u64,
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        drive_control,
        motor::{MotorMode, MotorState, PointCurve},
    };
    use crate::{orientation::FrameState, solver::callbacks::Track, spring::Spring};

    #[derive(Clone, Debug, PartialEq)]
    struct KeyboardProbe {
        controller: drive_control::Controller,
        motor: crate::motor_phase::State,
        requested: u32,
    }
    impl KeyboardProbe {
        fn new(requested: u32) -> Self {
            Self {
                controller: drive_control::Controller {
                    requested: 0,
                    turn_time: 0.,
                    planner: drive_control::State {
                        gear: 0,
                        throttle: 0.,
                        sides: [drive_control::Side {
                            ratio: 0.,
                            torque_limit: 0.,
                            brake: 0.,
                            brake_flag: false,
                        }; 2],
                        brake_latched: [false; 2],
                        release_timers: [0.; 2],
                    },
                },
                motor: crate::motor_phase::State::new(
                    MotorState {
                        enabled: true,
                        throttle: 0.,
                        power_factor: 1.,
                        total_torque: 0.,
                        losses: 0.,
                        compensation: 0.,
                        previous_speed: 0.,
                        earlier_speed: 0.,
                        previous_dt: 0.,
                    },
                    crate::motor_phase::Caches { soft: 0., hard: 0. },
                ),
                requested,
            }
        }
        fn motor_mode() -> MotorMode {
            MotorMode {
                power: 120.,
                idle_speed: 10.,
                inertia: 1.,
                losses: PointCurve {
                    points: vec![[0., 0.], [100., 0.]],
                },
                curve_speed_minimum: 31.415928,
            }
        }
        fn produce(&mut self, context: PrimaryContext<'_>) -> Result<Transmission, Error> {
            let core = &context.bodies[CORE_BODY];
            let v = core.linear_velocity;
            let axis = core.frame.basis[2];
            let forward_speed = ((v[1] * axis[1]) + (v[0] * axis[0])) + (v[2] * axis[2]);
            let frame = crate::drive_frame::Input {
                requested: self.requested,
                core_mode: 0,
                motor_enabled: self.motor.motor.enabled,
                side_brakes: self.controller.planner.sides.map(|side| side.brake_flag),
                reverse_speed_threshold: 0.25,
            }
            .flags(core)?;
            let mode = Self::motor_mode();
            let body = &mut context.bodies[11];
            self.controller
                .set_signals(self.requested, 0, &mode, &mut self.motor.motor, body)?;
            self.motor
                .begin(&mode, body, self.controller.planner.gear)?;
            self.controller.planner.advance_motor(
                drive_control::Mode {
                    engine_ratio: 1.,
                    idle_target_speed: 30.,
                    idle_choker: 0.,
                    turning_choker: 0.75,
                    moving_pivot_choker: 0.4,
                    neutral_brake: 3.,
                    moving_pivot_brake: 7.,
                    brake_release_time: 0.5,
                    counter_rotation: true,
                    pivot_speed_threshold: 0.5,
                    reverse_speed_threshold: 0.25,
                    turning_radius_factor: 2.,
                    wheel_radius: 0.4,
                },
                &mode,
                &mut self.motor.motor,
                body,
                drive_control::Input {
                    requested: self.controller.requested,
                    core_mode: 0,
                    vehicle_state: 0,
                    idle_only: false,
                    forward_speed,
                    motor_speed: body.angular_velocity[0],
                    bounds: [[-1., -0.5, -2.], [1., 0.5, 2.]],
                    ground_factor: 1.,
                    ground_value: context.ground.record.fields[9],
                },
            )?;
            self.motor.produce(
                body,
                crate::motor_phase::Preparation {
                    body: 11,
                    limits: crate::motor_limits::Settings {
                        engine_targets: [80.; 3],
                        speed_limits: [10., 5., 4.],
                        hard_multiplier: 1.2,
                        overspeed_gain: 1.,
                        vehicle_factors: [1.; 2],
                        chassis_factors: [1.; 3],
                        engine_field_28: 1.,
                    },
                    input: crate::motor_limits::Input {
                        additional: false,
                        gear: self.controller.planner.gear,
                        cruise_signals: 0,
                        requested_forward: self.controller.requested & 1 != 0,
                        requested_backward: self.controller.requested & 2 != 0,
                        linear_velocity: v,
                        forward: axis,
                    },
                    minimum_speed: 0.,
                    disabled_torque: [0.; 3],
                },
                context.settings,
                context.constraints,
            )?;
            Ok(self.controller.planner.transmission(11, false, frame))
        }
    }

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
            last_contact_kind: None,
            contact_caches: ContactCaches {
                normal: 0.,
                tangent_374: 0.,
                tangent_380: 0.,
            },
            spring_cache: 0.,
            joint_caches: [0.; 3],
            axle_caches: [0.; 2],
            drive_cache: 0.,
            brake_cache: 0.,
            lock_cache: 0.,
            friction: [0.; 2],
            report_load: 0.,
            profile_factor: 1.,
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
                slope_cache: 0.,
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
                    body_mass: 1.,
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
                roller_friction: crate::roller_friction::Settings {
                    gain_min: 0.05,
                    gain_max: 0.25,
                    angle_min_degrees: 20.,
                    angle_max_degrees: 45.,
                },
                brake_factors: solver::callbacks::BrakeFactors {
                    braked: 1.,
                    released: 1.,
                },
                force_wheel_lock: false,
            },
        )
    }

    #[derive(Clone)]
    struct TestMaterials {
        reject: Option<usize>,
        fixed_profile: bool,
    }
    impl Materials for TestMaterials {
        fn helper_material(&self) -> Result<HelperMaterial, Error> {
            Ok(HelperMaterial {
                record: GroundOwner::native_initial().record,
                rail_blend: [0.5, 0.],
                category: 1,
            })
        }
        fn prepare_ground(
            &mut self,
            _: [f32; 3],
            _: [Option<ContactKind>; WHEEL_COUNT],
        ) -> Result<GroundOwner, Error> {
            let mut ground = GroundOwner::native_initial();
            ground.record.fields[7] = 0.1; // Explicit synthetic resistance fixture.
            Ok(ground)
        }
        fn resistance(&self) -> Result<crate::wheel_resistance::Settings, Error> {
            Ok(crate::wheel_resistance::Settings {
                rolling_friction: 0.1,
                mode_factor: 1.,
                slope_threshold: 0.,
                slope_start: 0.,
                slope_end: 1.,
                slope_factor: 1.,
            })
        }
        fn resolve(&self, wheel: usize, _: ContactKind) -> Result<Material, Error> {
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
                slip: crate::slip::Parameters {
                    fixed: self.fixed_profile,
                    lateral_base: 1.,
                    longitudinal_base: 1.,
                    lateral_blend: 0.,
                    lateral_boost: 1.,
                    owner_boost_flags: [false; 2],
                    side_slip_flags: [true; 2],
                    // Provider scales are stale by contract: every supported
                    // contact must derive them from its current normal/profile.
                    material_scales: [f32::NAN; 2],
                },
                slope: crate::slope_resistance::Parameters {
                    gain: 1.,
                    up_y_limit: 0.8,
                    minimum_slope: 0.1,
                },
                grip: crate::material_settings::GripPair {
                    longitudinal: crate::material_settings::GripProfile::from_values([
                        0., 1., 1., 1.,
                    ])?,
                    lateral: crate::material_settings::GripProfile::from_values([0., 1., 1., 1.])?,
                },
            })
        }
    }

    #[derive(Clone, Debug, PartialEq)]
    struct TransactionProbe {
        produced: usize,
        accepted: usize,
        reject_additional: bool,
        motor_torque: f32,
        keyboard: Option<KeyboardProbe>,
    }

    #[derive(Clone, Debug, PartialEq)]
    struct GroundDynamics {
        inner: TransactionProbe,
        observed: Vec<GroundOwner>,
    }
    impl GroundDynamics {
        fn new() -> Self {
            Self {
                inner: TransactionProbe {
                    produced: 0,
                    accepted: 0,
                    reject_additional: false,
                    motor_torque: 0.,
                    keyboard: None,
                },
                observed: vec![],
            }
        }
    }
    impl Dynamics for GroundDynamics {
        fn begin_primary(&mut self, context: PrimaryContext<'_>) -> Result<Transmission, Error> {
            self.observed.push(context.ground);
            self.inner.begin_primary(context)
        }
        fn wheel_rows(&mut self, context: WheelContext<'_>) -> Result<WheelWork, Error> {
            assert_eq!(Some(&context.ground), self.observed.last());
            self.inner.wheel_rows(context)
        }
        fn finish_primary(
            &mut self,
            bodies: &mut [RigidBody],
            settings: PassSettings,
            rows: &mut Vec<Constraint>,
            chassis: &mut TrackChassis,
        ) -> Result<Helpers, Error> {
            self.inner.finish_primary(bodies, settings, rows, chassis)
        }
        fn additional(
            &mut self,
            bodies: &mut [RigidBody],
            settings: PassSettings,
        ) -> Result<Option<PhaseInput>, Error> {
            self.inner.additional(bodies, settings)
        }
        fn accept(
            &mut self,
            phase: OwnerPhase,
            bodies: &mut [RigidBody],
            input: &PhaseInput,
            report: &StepReport,
        ) -> Result<(), Error> {
            self.inner.accept(phase, bodies, input, report)
        }
    }

    fn selected_materials()
    -> crate::material_settings::SelectedMaterials<crate::material_settings::SceneGroundQueries>
    {
        use crate::material_settings::{GROUND_FIELDS, SceneGroundQueries, SelectedMaterials};
        use serde_json::json;
        let mut chassis = json!({"grounds": {"0": {}}, "wheelRadius": 0.4,
            "sideFrictionConstantRatio": 0., "wheelRestitution": 1., "wheelPenetration": 0.02,
            "wheelUsePseudoContacts": false, "flatSideFriction": false});
        for (name, side, forward, rolling) in [
            ("firm", 0.7, 0.8, 0.125),
            ("medium", 0.4, 0.5, 0.25),
            ("soft", 0.2, 0.3, 0.5),
        ] {
            let fields = [1., 0.5, 2.5, 2., 0., side, forward, rolling, 0., 0.6];
            for (key, value) in GROUND_FIELDS.into_iter().zip(fields) {
                chassis["grounds"]["0"][name][key] = json!(value);
            }
        }
        for suffix in ["Terrain", "StaticObject", "DynamicObject"] {
            chassis[format!("slopeResist{suffix}")] = json!([1., 0.8, 0.1]);
            chassis[format!("slopeGripLng{suffix}")] = json!([0., 1., 1., 1.]);
            chassis[format!("slopeGripSdw{suffix}")] = json!([0., 1., 1., 1.]);
        }
        let initial: serde_json::Value = serde_json::from_str(include_str!(
            "../tests/fixtures/physics-runtime-golden.json"
        ))
        .unwrap();
        let mut runtime = crate::physics_runtime::RuntimeParameters::read_initial(
            serde_json::to_vec(&initial["initial"]).unwrap().as_slice(),
        )
        .unwrap();
        runtime
            .apply_overrides(&[crate::physics_runtime::Override::GroundMaterialGroups(
                vec![vec![42, 105]],
            )])
            .unwrap();
        use crate::physics_runtime::{Override, WheelResistanceParameter::*};
        runtime
            .apply_overrides(&[
                Override::WheelResistance(HullTiltCosineSlack, 0.),
                Override::WheelResistance(ArgOne, 0.),
                Override::WheelResistance(ArgMax, 1.),
                Override::WheelResistance(ValMax, 1.),
            ])
            .unwrap();
        SelectedMaterials::from_configured_mode(
            &json!({"chassis": chassis}),
            runtime,
            GroundOwner::native_initial(),
            [0.25, 0.5, 0.75],
            SceneGroundQueries,
        )
        .unwrap()
    }

    fn ground_producer<'a, M: Materials>(
        scene: &'a CollisionScene,
        config: &'a Settings,
        state: &State,
        materials: M,
    ) -> Producer<'a, GroundDynamics, M> {
        Producer {
            scene,
            config,
            dynamics: GroundDynamics::new(),
            materials,
            wheels: state.wheels,
            contacts: [None; WHEEL_COUNT],
            springs: [0; WHEEL_COUNT],
            joints: [[0; 2]; WHEEL_COUNT],
            joint_limits: [None; WHEEL_COUNT],
            axles: [[0; 2]; WHEEL_COUNT],
            drives: [None; WHEEL_COUNT],
            brakes: [None; WHEEL_COUNT],
            locks: [None; WHEEL_COUNT],
            slope_cache: state.slope_cache,
            slope_row: None,
        }
    }

    #[test]
    fn selected_shared_ground_precedes_controls_and_feeds_grip_and_resistance() {
        let scene = crate::collision::tests::flat_scene(0.5);
        let (mut state, settings) = fixture();
        let mut producer = ground_producer(&scene, &settings, &state, selected_materials());
        let pass = PassSettings::from_owner(0.01, 2, 2).unwrap();
        for substep in 0..2 {
            if substep == 1 {
                producer.wheels[0].contact_caches.normal = 10.;
            }
            let phase = producer
                .produce(OwnerPhase::Primary { substep }, &mut state.bodies, pass)
                .unwrap()
                .unwrap();
            let ground = producer.materials.ground;
            assert_eq!(ground.factor, 0.25);
            assert_eq!(ground.record.fields[5..8], [0.7, 0.8, 0.125]);
            assert_eq!(producer.dynamics.observed.last(), Some(&ground));
            let chassis = &phase.callbacks.as_ref().unwrap().chassis[0];
            assert_eq!(chassis.tracks[0].longitudinal_scale, 0.8);
            assert_eq!(chassis.tracks[0].lateral_scale, 0.7);
            assert!(
                producer
                    .wheels
                    .iter()
                    .all(|w| w.last_contact_kind == Some(ContactKind::StaticObject))
            );
            if substep == 1 {
                let Constraint::MixedSurface(row) = &phase.constraints[producer.locks[0].unwrap()]
                else {
                    panic!("lock row required")
                };
                // Selected rolling friction, radius, ground factor and warm load reach
                // the existing lock. The former dynamics-supplied value differs.
                assert!((row.upper - 0.125).abs() < 1e-8);
                assert_eq!(row.lower, -row.upper);
            }
        }
    }

    #[test]
    fn chassis_scale_uses_current_mixed_contacts_and_replaces_stale_bounds() {
        let scene = crate::collision::tests::mixed_support_scene();
        let (mut state, mut settings) = fixture();
        // Synthetic range admits level terrain, so this tests publication
        // ownership without introducing a tilted ray/terrain fixture.
        settings.roller_friction = crate::roller_friction::Settings {
            gain_min: 0.2,
            gain_max: 0.8,
            angle_min_degrees: -90.,
            angle_max_degrees: 90.,
        };
        settings.chassis.bound_scale = f32::NAN;
        for (i, wheel) in settings.wheels.iter_mut().enumerate() {
            wheel.spring.local_mount = [if i < 5 { 0. } else { 40. }, -0.3, 0.];
            state.bodies[i + 1].frame.center = [
                if i < 5 { 10. } else { 50. },
                if i < 5 { 0.6 } else { 0.1 },
                10.,
            ];
        }
        let mut producer = ground_producer(&scene, &settings, &state, selected_materials());
        let pass = PassSettings::from_owner(0.01, 2, 2).unwrap();
        let mut supported_scale = None;
        for substep in 0..3 {
            // Lose terrain support while its retained class remains Terrain;
            // then restore it. A frozen or retained-class scale fails here.
            for body in &mut state.bodies[6..=10] {
                body.frame.center[1] = if substep == 1 { 3. } else { 0.1 };
            }
            let phase = producer
                .produce(OwnerPhase::Primary { substep }, &mut state.bodies, pass)
                .unwrap()
                .unwrap();
            let chassis = &phase.callbacks.as_ref().unwrap().chassis[0];
            let active = chassis.tracks.iter().filter(|t| t.active).count();
            assert_eq!(active, if substep == 1 { 5 } else { 10 });
            if substep == 1 {
                assert_eq!(chassis.bound_scale, 1.);
            } else if let Some(expected) = supported_scale {
                assert_eq!(chassis.bound_scale, expected);
            } else {
                // RSQRTSS estimates depend on CPU. Near dot=1, acos magnifies
                // tiny normalization differences; ownership does not require
                // the analytic unrounded zero-angle scale to be exact.
                assert!(
                    (settings.roller_friction.gain_min..=settings.roller_friction.gain_max)
                        .contains(&chassis.bound_scale)
                );
                supported_scale = Some(chassis.bound_scale);
            }
            assert!(
                producer.wheels[5..]
                    .iter()
                    .all(|w| w.last_contact_kind == Some(ContactKind::Terrain))
            );
            let mut initial = chassis.clone();
            for track in &mut initial.tracks {
                track.impulse = ImpulseSource::Constant(0.);
            }
            for limit in initial.grip(&[]).unwrap().limits {
                let row = match &phase.constraints[limit.constraint] {
                    Constraint::Surface(row) | Constraint::SplitSurface(row) => row,
                    _ => panic!(),
                };
                assert_eq!([row.lower, row.upper], [limit.lower, limit.upper]);
            }
        }
    }

    #[test]
    fn airborne_wheels_keep_their_last_class_for_shared_ground_selection() {
        let terrain = crate::collision::tests::flat_scene(-1.);
        let statics = crate::collision::tests::flat_scene(0.5);
        let (mut state, settings) = fixture();
        for body in &mut state.bodies {
            body.frame.center[1] = 0.1;
        }
        let mut materials = selected_materials();
        materials.ground.material_id = 42;
        materials.ground.factor = 0.9;
        let retained = materials.ground;
        let configured_runtime = materials.runtime.clone();
        let initial: serde_json::Value = serde_json::from_str(include_str!(
            "../tests/fixtures/physics-runtime-golden.json"
        ))
        .unwrap();
        let unavailable_runtime = crate::physics_runtime::RuntimeParameters::read_initial(
            serde_json::to_vec(&initial["initial"]).unwrap().as_slice(),
        )
        .unwrap();
        let mut producer = ground_producer(&terrain, &settings, &state, materials);
        let pass = PassSettings::from_owner(0.01, 2, 2).unwrap();
        for substep in 0..4 {
            if substep == 1 {
                for body in &mut state.bodies[1..=WHEEL_COUNT] {
                    body.frame.center[1] = 3.;
                }
                // Inactive resistance must not read unavailable slope globals.
                producer.materials.runtime = unavailable_runtime.clone();
            } else if substep == 2 {
                producer.materials.runtime = configured_runtime.clone();
                producer.scene = &statics;
                state.bodies[CORE_BODY].frame.center[1] = 0.6;
                for body in &mut state.bodies[1..=6] {
                    body.frame.center[1] = 0.6;
                }
            } else if substep == 3 {
                producer.scene = &terrain;
                for body in &mut state.bodies {
                    body.frame.center[1] = 0.1;
                }
            }
            let phase = producer
                .produce(OwnerPhase::Primary { substep }, &mut state.bodies, pass)
                .unwrap()
                .unwrap();
            let tracks = &phase.callbacks.as_ref().unwrap().chassis[0].tracks;
            if substep < 2 {
                assert_eq!(producer.materials.ground, retained);
                assert!(
                    producer
                        .wheels
                        .iter()
                        .all(|w| w.last_contact_kind == Some(ContactKind::Terrain))
                );
                assert_eq!(
                    tracks.iter().filter(|t| t.active).count(),
                    if substep == 0 { 10 } else { 0 }
                );
            } else {
                assert_eq!(producer.materials.ground.record.fields[5], 0.7);
                assert_eq!(
                    producer.dynamics.observed.last(),
                    Some(&producer.materials.ground)
                );
                if substep == 2 {
                    assert_eq!(tracks.iter().filter(|t| t.active).count(), 6);
                    assert_eq!(
                        producer
                            .wheels
                            .iter()
                            .filter(|w| w.last_contact_kind == Some(ContactKind::Terrain))
                            .count(),
                        4
                    );
                } else {
                    assert!(
                        producer
                            .wheels
                            .iter()
                            .all(|w| w.last_contact_kind == Some(ContactKind::Terrain))
                    );
                }
            }
        }
    }

    #[derive(Clone, Debug, PartialEq)]
    struct GroundQueryProbe {
        calls: usize,
        reject: bool,
        material: Option<u32>,
    }
    impl crate::material_settings::GroundQueries for GroundQueryProbe {
        fn material_at(&mut self, _: [f32; 2]) -> Result<Option<u32>, solver::Error> {
            self.calls += 1;
            if self.reject {
                return Err(solver::Error::MissingMaterial);
            }
            Ok(self.material)
        }
        fn firmness_at(&mut self, _: [f32; 2]) -> Result<Option<i32>, solver::Error> {
            self.calls += 1;
            Ok(Some(2))
        }
    }

    #[test]
    fn material_state_and_contact_classes_commit_with_the_whole_frame() {
        let scene = crate::collision::tests::flat_scene(-1.);
        let (mut state, settings) = fixture();
        let initial_frames = state.accepted_frames;
        for body in &mut state.bodies {
            body.frame.center[1] = 0.1;
        }
        let base = selected_materials();
        let mut materials = crate::material_settings::SelectedMaterials {
            settings: base.settings,
            runtime: base.runtime,
            ground: base.ground,
            category_factors: base.category_factors,
            rolling_factor: base.rolling_factor,
            queries: GroundQueryProbe {
                calls: 0,
                reject: false,
                material: Some(42),
            },
        };
        let mut dynamics = GroundDynamics::new();
        let timing = OwnerTimeSteps::from_owner(0.0001, 2, 2, 4).unwrap();
        let budgets = Budgets {
            phases: 3,
            channel_updates: 100000,
        };
        for early_failure in [true, false] {
            materials.queries.reject = early_failure;
            dynamics.inner.reject_additional = !early_failure;
            let saved = state.clone();
            let saved_dynamics = dynamics.clone();
            let saved_ground = materials.ground;
            let saved_queries = materials.queries.clone();
            assert!(
                state
                    .advance(
                        &scene,
                        &settings,
                        &mut dynamics,
                        &mut materials,
                        timing,
                        budgets
                    )
                    .is_err()
            );
            assert_eq!(state.bodies, saved.bodies);
            assert_eq!(state.accepted_frames, saved.accepted_frames);
            assert_eq!(materials.ground, saved_ground);
            assert_eq!(materials.queries, saved_queries);
            assert_eq!(dynamics, saved_dynamics);
            assert!(state.wheels.iter().all(|w| w.last_contact_kind.is_none()));
        }
        dynamics.inner.reject_additional = false;
        state
            .advance(
                &scene,
                &settings,
                &mut dynamics,
                &mut materials,
                timing,
                budgets,
            )
            .unwrap();
        assert_eq!(state.accepted_frames, initial_frames + 1);
        assert_eq!(materials.queries.calls, 4);
        assert_eq!(dynamics.observed.len(), 2);
        assert_eq!(materials.ground.material_id, 42);
        assert_eq!(materials.ground.category, 2);
        assert_eq!(materials.ground.record.fields[5..8], [0.4, 0.5, 0.25]);
        assert!(
            state
                .wheels
                .iter()
                .all(|w| w.last_contact_kind == Some(ContactKind::Terrain))
        );
        let retained = materials.ground;
        materials.queries.material = None;
        state
            .advance(
                &scene,
                &settings,
                &mut dynamics,
                &mut materials,
                timing,
                budgets,
            )
            .unwrap();
        assert_eq!(state.accepted_frames, initial_frames + 2);
        assert_eq!(materials.queries.calls, 6);
        assert_eq!(dynamics.observed.len(), 4);
        assert_eq!(materials.ground, retained);
        assert_eq!(dynamics.observed.last(), Some(&retained));
    }
    impl Dynamics for TransactionProbe {
        fn begin_primary(&mut self, context: PrimaryContext<'_>) -> Result<Transmission, Error> {
            self.produced += 1;
            if let Some(keyboard) = self.keyboard.as_mut() {
                return keyboard.produce(context);
            }
            context.bodies[11].buffers.torque[0] = self.motor_torque;
            Ok(Transmission {
                motor_body: 11,
                frame: crate::drive_frame::Flags {
                    paired_mode: false,
                    special_mode: true,
                    turn_response: false,
                    turning: true,
                    moving: true,
                    low_forward_speed: true,
                },
                controls: vec![
                    transmission::Control {
                        ratio: 1.,
                        torque_limit: f32::MAX,
                        brake: 0.,
                        brake_flag: false,
                    };
                    2
                ],
                require_both_contacts: false,
            })
        }
        fn wheel_rows(&mut self, _: WheelContext<'_>) -> Result<WheelWork, Error> {
            Ok(WheelWork { rows: vec![] })
        }
        fn finish_primary(
            &mut self,
            _: &mut [RigidBody],
            _: PassSettings,
            constraints: &mut Vec<Constraint>,
            _: &mut TrackChassis,
        ) -> Result<Helpers, Error> {
            for row in constraints.iter() {
                if let Constraint::Surface(row) | Constraint::SplitSurface(row) = row {
                    if matches!(row.correction, crate::solver::prepare::Correction::None) {
                        assert!(
                            row.lower > -f32::MAX && row.upper < f32::MAX,
                            "contact tangent must be bounded before the first sweep"
                        );
                    }
                }
            }
            Ok(Helpers {
                anchors: vec![],
                gimlet: None,
                rail: None,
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
            bodies: &mut [RigidBody],
            _: &PhaseInput,
            report: &StepReport,
        ) -> Result<(), Error> {
            self.accepted += 1;
            if let Some(keyboard) = self.keyboard.as_mut() {
                keyboard.motor.accept(&mut bodies[11], report)?;
            }
            Ok(())
        }
    }

    #[test]
    fn chassis_rebinds_brake_factors_after_each_control_plan() {
        #[derive(Clone)]
        struct Alternating {
            inner: TransactionProbe,
            selected: Vec<[f32; 2]>,
        }
        impl Dynamics for Alternating {
            fn begin_primary(
                &mut self,
                context: PrimaryContext<'_>,
            ) -> Result<Transmission, Error> {
                let side = context.substep as usize % 2;
                let mut plan = self.inner.begin_primary(context)?;
                plan.controls[side].brake_flag = true;
                plan.controls[side ^ 1].brake_flag = false;
                Ok(plan)
            }
            fn wheel_rows(&mut self, context: WheelContext<'_>) -> Result<WheelWork, Error> {
                self.inner.wheel_rows(context)
            }
            fn finish_primary(
                &mut self,
                bodies: &mut [RigidBody],
                settings: PassSettings,
                rows: &mut Vec<Constraint>,
                chassis: &mut TrackChassis,
            ) -> Result<Helpers, Error> {
                self.selected.push(chassis.brake_factors);
                self.inner.finish_primary(bodies, settings, rows, chassis)
            }
            fn additional(
                &mut self,
                bodies: &mut [RigidBody],
                settings: PassSettings,
            ) -> Result<Option<PhaseInput>, Error> {
                self.inner.additional(bodies, settings)
            }
            fn accept(
                &mut self,
                phase: OwnerPhase,
                bodies: &mut [RigidBody],
                input: &PhaseInput,
                report: &StepReport,
            ) -> Result<(), Error> {
                self.inner.accept(phase, bodies, input, report)
            }
        }
        let scene = crate::collision::tests::flat_scene(0.5);
        let (mut state, mut config) = fixture();
        for body in &mut state.bodies {
            body.frame.center[1] = 0.9;
        }
        for (i, wheel) in config.wheels.iter_mut().enumerate() {
            wheel.spring.local_mount[1] = -0.3;
            wheel.drive_control = i % 2;
            config.chassis.tracks[i].factor_index = i % 2;
        }
        config.chassis.brake_factors = [f32::NAN; 2];
        config.brake_factors = solver::callbacks::BrakeFactors {
            braked: 2.,
            released: 0.25,
        };
        let mut dynamics = Alternating {
            inner: TransactionProbe {
                produced: 0,
                accepted: 0,
                reject_additional: false,
                motor_torque: 0.,
                keyboard: None,
            },
            selected: vec![],
        };
        let mut materials = TestMaterials {
            reject: None,
            fixed_profile: true,
        };
        let report = state
            .advance(
                &scene,
                &config,
                &mut dynamics,
                &mut materials,
                OwnerTimeSteps::from_owner(0.01, 2, 4, 20).unwrap(),
                Budgets {
                    phases: 3,
                    channel_updates: 100000,
                },
            )
            .unwrap();
        assert_eq!(dynamics.selected, vec![[2., 0.25], [0.25, 2.]]);
        assert!(
            report
                .primary
                .iter()
                .all(|r| r.solver.first_boundary.is_some())
        );
        assert_eq!(dynamics.inner.accepted, 2);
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
                keyboard: Some(KeyboardProbe::new(1)),
            };
            let original_dynamics = dynamics.clone();
            let error = state
                .advance(
                    &scene,
                    &settings,
                    &mut dynamics,
                    &mut TestMaterials {
                        reject: rejected_wheel,
                        fixed_profile: true,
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
            assert_eq!(state.slope_cache, original.slope_cache);
            assert_eq!(dynamics, original_dynamics);
            for (actual, saved) in state.wheels.iter().zip(original.wheels) {
                assert_eq!(actual.contact, saved.contact);
                assert_eq!(actual.spring_cache, saved.spring_cache);
                assert_eq!(actual.joint_caches, saved.joint_caches);
                assert_eq!(actual.axle_caches, saved.axle_caches);
                assert_eq!(actual.drive_cache, saved.drive_cache);
                assert_eq!(actual.brake_cache, saved.brake_cache);
                assert_eq!(actual.lock_cache, saved.lock_cache);
                assert_eq!(actual.friction, saved.friction);
                assert_eq!(actual.report_load, saved.report_load);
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
            keyboard: None,
        };
        let initial_z = state.bodies[CORE_BODY].frame.center[2];
        let timing = OwnerTimeSteps::from_owner(0.01, 2, 4, 20).unwrap();
        for frame in 0..20 {
            state
                .advance(
                    &scene,
                    &settings,
                    &mut dynamics,
                    &mut TestMaterials {
                        reject: None,
                        fixed_profile: true,
                    },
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
        assert!(state.wheels.iter().any(|wheel| wheel.lock_cache != 0.));
        assert!(
            state
                .wheels
                .iter()
                .any(|wheel| wheel.contact_caches.normal != 0.)
        );
    }

    #[derive(Clone, Debug, PartialEq)]
    struct SelectedParentProbe {
        prepared: usize,
        wheels: usize,
        accepted: usize,
        reject_additional: bool,
        prepared_loads: Vec<[f32; WHEEL_COUNT]>,
        accepted_loads: Vec<[f32; WHEEL_COUNT]>,
        additional_body: Option<usize>,
    }

    impl crate::selected_dynamics::Parent for SelectedParentProbe {
        fn prepare(
            &mut self,
            context: &mut PrimaryContext<'_>,
            drive: &crate::selected_drive::State,
            _: &crate::selected_drive::Input,
        ) -> Result<(), Error> {
            assert_eq!(drive.controller.requested, 1);
            self.prepared += 1;
            self.prepared_loads.push(context.previous_report_loads);
            Ok(())
        }
        fn after_motor(
            &mut self,
            context: &mut PrimaryContext<'_>,
            _: &crate::selected_drive::State,
            _: &crate::selected_drive::Input,
        ) -> Result<(), Error> {
            assert!(
                context
                    .constraints
                    .iter()
                    .any(|c| matches!(c,Constraint::MixedSurface(row) if row.body==11)),
                "motor rows precede helper admission"
            );
            Ok(())
        }
        fn wheel_rows(&mut self, _: WheelContext<'_>) -> Result<WheelWork, Error> {
            self.wheels += 1;
            // This synthetic scene deliberately has no extra wheel producers.
            Ok(WheelWork { rows: vec![] })
        }
        fn helpers(
            &mut self,
            _: &mut [RigidBody],
            _: PassSettings,
            _: &mut Vec<Constraint>,
            _: &mut TrackChassis,
            drive: &crate::selected_drive::State,
        ) -> Result<Helpers, Error> {
            assert_eq!(drive.controller.requested, 1);
            // Explicitly helper-free fixture, not native helper eligibility.
            Ok(Helpers {
                anchors: vec![],
                gimlet: None,
                rail: None,
            })
        }
        fn additional(
            &mut self,
            bodies: &mut [RigidBody],
            _: PassSettings,
        ) -> Result<Option<PhaseInput>, Error> {
            if self.reject_additional {
                return Err(Error::MissingDynamics("selected parent test failure"));
            }
            if let Some(index) = self.additional_body {
                bodies[index].buffers.clear_forces_and_main();
                bodies[index].buffers.force = [2., 0., 0.];
                let mut roles = vec![BodyRole::Unchanged; bodies.len()];
                roles[index] = BodyRole::AdditionalHelper;
                return Ok(Some(PhaseInput {
                    constraints: vec![],
                    roles,
                    callbacks: None,
                }));
            }
            Ok(None)
        }
        fn accept(
            &mut self,
            phase: OwnerPhase,
            _: &mut [RigidBody],
            input: &PhaseInput,
            _: &StepReport,
        ) -> Result<(), Error> {
            self.accepted += 1;
            if matches!(phase, OwnerPhase::Primary { .. }) {
                self.accepted_loads.push(
                    input.callbacks.as_ref().unwrap().track_loads[0]
                        .clone()
                        .try_into()
                        .unwrap(),
                );
            }
            Ok(())
        }
    }

    #[test]
    fn selected_dynamics_runs_motor_and_rolls_back_late_parent_failure() {
        use crate::{selected_drive, selected_dynamics::SelectedDynamics};
        let scene = crate::collision::tests::flat_scene(0.5);
        let modes: serde_json::Value =
            serde_json::from_str(include_str!("../tests/fixtures/vehicle-modes-golden.json"))
                .unwrap();
        let mode = &modes["modes"][0]["result"];
        for (reject, additional_body) in [(true, None), (false, None), (false, Some(12))] {
            let (mut state, mut settings) = fixture();
            for body in &mut state.bodies {
                body.frame.center[1] = 0.9;
            }
            for (i, wheel) in settings.wheels.iter_mut().enumerate() {
                wheel.spring.local_mount[1] = -0.3;
                wheel.drive_control = i % 2;
            }
            settings.gravity_forces[11] = [0.; 3];
            if additional_body.is_some() {
                let mut helper = state.bodies[0].clone();
                helper.linear_velocity = [1., 0., 0.];
                state.bodies.push(helper);
                settings.gravity_forces.push([0.; 3]);
                settings.auxiliary_roles.push(BodyRole::AdditionalHelper);
            }
            let keyboard = KeyboardProbe::new(1);
            let config = selected_drive::Settings::read(mode).unwrap();
            let mut motor = keyboard.motor;
            motor
                .motor
                .apply_mode(&config.engine.motor_mode(), &mut state.bodies[11])
                .unwrap();
            let mut dynamics = SelectedDynamics::new(
                config,
                selected_drive::Input {
                    requested: 1,
                    cruise: 0,
                    core_mode: 0,
                    vehicle_state: 0,
                    idle_only: false,
                    bounds: [[-1., -0.5, -2.], [1., 0.5, 2.]],
                    ground_factor: 1.,
                    require_both_contacts: true,
                    disabled_torque: [0.; 3],
                },
                selected_drive::State {
                    controller: keyboard.controller,
                    motor,
                },
                SelectedParentProbe {
                    prepared: 0,
                    wheels: 0,
                    accepted: 0,
                    reject_additional: reject,
                    prepared_loads: vec![],
                    accepted_loads: vec![],
                    additional_body,
                },
                11,
            )
            .unwrap();
            let original = state.bodies.clone();
            let original_motor = dynamics.drive.motor.clone();
            let original_controller = dynamics.drive.controller.clone();
            let mut materials = TestMaterials {
                reject: None,
                fixed_profile: true,
            };
            let result = state.advance(
                &scene,
                &settings,
                &mut dynamics,
                &mut materials,
                OwnerTimeSteps::from_owner(0.01, 2, 4, 20).unwrap(),
                Budgets {
                    phases: 3,
                    channel_updates: 100000,
                },
            );
            if reject {
                assert!(matches!(
                    result,
                    Err(Error::MissingDynamics("selected parent test failure"))
                ));
                assert_eq!(state.bodies, original);
                assert_eq!(state.accepted_frames, 7);
                assert_eq!(dynamics.parent.prepared, 0);
                assert_eq!(dynamics.parent.accepted, 0);
                assert!(dynamics.parent.prepared_loads.is_empty());
                assert!(dynamics.parent.accepted_loads.is_empty());
                assert_eq!(dynamics.drive.motor, original_motor);
                assert_eq!(dynamics.drive.controller, original_controller);
            } else {
                let report = result.unwrap();
                assert_eq!(report.primary.len(), 2);
                assert_eq!(report.additional.is_some(), additional_body.is_some());
                assert_eq!(state.accepted_frames, 8);
                assert_eq!(dynamics.parent.prepared, 2);
                assert_eq!(dynamics.parent.wheels, 20);
                assert_eq!(
                    dynamics.parent.accepted,
                    2 + usize::from(additional_body.is_some())
                );
                assert_eq!(dynamics.parent.prepared_loads[0], [0.; WHEEL_COUNT]);
                assert_eq!(
                    dynamics.parent.prepared_loads[1],
                    dynamics.parent.accepted_loads[0]
                );
                assert_eq!(
                    state.wheels.map(|wheel| wheel.report_load),
                    dynamics.parent.accepted_loads[1]
                );
                assert!(
                    dynamics.parent.accepted_loads[0]
                        .iter()
                        .any(|load| *load > 0.)
                );
                assert!(state.bodies[11].angular_velocity[0].is_finite());
                assert_eq!(state.bodies[11].buffers.torque, [0.; 3]);
                assert_eq!(dynamics.drive.controller.requested, 1);
                if let Some(index) = additional_body {
                    assert!(state.bodies[index].frame.center[0] > original[index].frame.center[0]);
                    assert_eq!(dynamics.drive.motor.motor.previous_dt, 0.005);
                }
            }
        }
    }

    #[derive(Clone, Debug)]
    struct PrimaryOnlyTail {
        reject: bool,
    }
    impl crate::selected_parent::Additional for PrimaryOnlyTail {
        fn observe(
            &mut self,
            _: usize,
            _: Option<crate::additional_rows::Plane>,
        ) -> Result<(), Error> {
            Ok(())
        }
        fn prepare(
            &mut self,
            _: &mut [RigidBody],
            _: PassSettings,
        ) -> Result<Option<PhaseInput>, Error> {
            // This fixture isolates the primary Vehicle owner. It deliberately
            // supplies no eligible additional body, or injects a late failure.
            if self.reject {
                Err(Error::MissingDynamics("selected helper tail failure"))
            } else {
                Ok(None)
            }
        }
        fn accept(
            &mut self,
            _: &mut [RigidBody],
            _: &PhaseInput,
            _: &StepReport,
        ) -> Result<(), Error> {
            panic!("primary-only fixture has no additional phase")
        }
    }

    #[test]
    fn selected_parent_helpers_advance_and_preserve_skipped_boundary_loads() {
        use crate::{selected_drive, selected_dynamics::SelectedDynamics, selected_parent};
        let scene = crate::collision::tests::flat_scene(0.5);
        let modes: serde_json::Value =
            serde_json::from_str(include_str!("../tests/fixtures/vehicle-modes-golden.json"))
                .unwrap();
        for first in [0, 4] {
            for reject in [false, true] {
                let (mut state, mut config) = fixture();
                for body in &mut state.bodies {
                    body.frame.center[1] = 0.9;
                }
                for (i, wheel) in config.wheels.iter_mut().enumerate() {
                    wheel.spring.local_mount[1] = -0.3;
                    wheel.drive_control = i % 2;
                    state.wheels[i].report_load = 2.;
                    state.wheels[i].profile_factor = 0.5;
                }
                config.gravity_forces[11] = [0.; 3];
                let settings =
                    selected_drive::Settings::read(&modes["modes"][0]["result"]).unwrap();
                let keyboard = KeyboardProbe::new(1);
                let mut motor = keyboard.motor;
                motor
                    .motor
                    .apply_mode(&settings.engine.motor_mode(), &mut state.bodies[11])
                    .unwrap();
                let mut helper_settings = crate::selected_helpers::tests::settings();
                helper_settings.full_mass = 11.;
                let parent = selected_parent::State::new(
                    selected_parent::Settings {
                        helpers: helper_settings,
                        core_mass: 1.,
                        wheel_mass: 1.,
                        hull_size: [1.; 3],
                        aiming: crate::hull_aiming::Settings::read(&modes["modes"][0]["result"])
                            .unwrap(),
                    },
                    selected_parent::Input {
                        flag_610: false,
                        flag_730: false,
                        idle_predicate: false,
                        aiming: crate::hull_aiming::Input {
                            pitch_active: false,
                            yaw_active: false,
                            correction_enabled: false,
                            target: [[1., 0., 0.], [0., 1., 0.], [0., 0., 1.]],
                        },
                        category_factors: [1.; 3],
                        hydro: crate::hydro_resistance::Parameters {
                            linear: 0.,
                            angular: 0.,
                        },
                    },
                    crate::selected_helpers::State::new([0.; 3], 0.),
                    [false; 2],
                    PrimaryOnlyTail { reject },
                    crate::hull_aiming::State::native_initial(),
                );
                let mut dynamics = SelectedDynamics::new(
                    settings,
                    selected_drive::Input {
                        requested: 1,
                        cruise: 0,
                        core_mode: 0,
                        vehicle_state: 0,
                        idle_only: false,
                        bounds: [[-1., -0.5, -2.], [1., 0.5, 2.]],
                        ground_factor: 1.,
                        require_both_contacts: true,
                        disabled_torque: [0.; 3],
                    },
                    selected_drive::State {
                        controller: keyboard.controller,
                        motor,
                    },
                    parent,
                    11,
                )
                .unwrap();
                let saved_bodies = state.bodies.clone();
                let saved_helpers = dynamics.parent.helpers.clone();
                let mut materials = TestMaterials {
                    reject: None,
                    fixed_profile: true,
                };
                let result = state.advance(
                    &scene,
                    &config,
                    &mut dynamics,
                    &mut materials,
                    OwnerTimeSteps::from_owner(0.01, 2, first, 20).unwrap(),
                    Budgets {
                        phases: 3,
                        channel_updates: 100000,
                    },
                );
                if reject {
                    assert!(matches!(
                        result,
                        Err(Error::MissingDynamics("selected helper tail failure"))
                    ));
                    assert_eq!(state.bodies, saved_bodies);
                    assert_eq!(dynamics.parent.helpers, saved_helpers);
                    assert_eq!(dynamics.parent.contact_bits, [false; 2]);
                    assert!(
                        state
                            .wheels
                            .iter()
                            .all(|w| w.report_load == 2. && w.profile_factor == 0.5)
                    );
                } else {
                    let report = result.unwrap();
                    assert_eq!(report.primary.len(), 2);
                    assert_eq!(
                        report.primary[0].solver.first_boundary.is_some(),
                        first != 0
                    );
                    assert_eq!(dynamics.parent.contact_bits, [true; 2]);
                    assert!(dynamics.parent.helpers.caches.iter().all(|v| v.is_finite()));
                    assert!(state.wheels.iter().all(|w| w.profile_factor == 1.));
                    if first == 0 {
                        assert!(state.wheels.iter().all(|w| w.report_load == 2.));
                    }
                    state
                        .advance(
                            &scene,
                            &config,
                            &mut dynamics,
                            &mut materials,
                            OwnerTimeSteps::from_owner(0.01, 2, first, 20).unwrap(),
                            Budgets {
                                phases: 3,
                                channel_updates: 100000,
                            },
                        )
                        .unwrap();
                }
            }
        }
    }

    #[test]
    fn concrete_dynamics_runs_fresh_additional_rows_and_rolls_back_late_failure() {
        use crate::{
            selected_additional, selected_drive, selected_dynamics::Concrete, selected_parent,
        };
        let scene = crate::collision::tests::flat_scene(0.5);
        let modes: serde_json::Value =
            serde_json::from_str(include_str!("../tests/fixtures/vehicle-modes-golden.json"))
                .unwrap();
        for first in [0, 4] {
            let mut accepted_primary = None;
            for scenario in 0..4 {
                let (mut state, mut config) = fixture();
                for body in &mut state.bodies {
                    body.frame.center[1] = 0.9;
                }
                for (i, wheel) in config.wheels.iter_mut().enumerate() {
                    wheel.spring.local_mount[1] = -0.3;
                    wheel.drive_control = i % 2;
                }
                config.gravity_forces[11] = [0.; 3];
                let mut helper = state.bodies[0].clone();
                helper.linear_velocity = [3., 4., 5.];
                helper.buffers.force = [1., 2., 3.];
                state.bodies.push(helper);
                config.gravity_forces.push([0.; 3]);
                config.auxiliary_roles.push(BodyRole::AdditionalHelper);
                let drive_settings =
                    selected_drive::Settings::read(&modes["modes"][0]["result"]).unwrap();
                let keyboard = KeyboardProbe::new(1);
                let mut motor = keyboard.motor;
                motor
                    .motor
                    .apply_mode(&drive_settings.engine.motor_mode(), &mut state.bodies[11])
                    .unwrap();
                let mut helper_settings = crate::selected_helpers::tests::settings();
                helper_settings.full_mass = 11.;
                let mut additional = selected_additional::State::new(
                    12,
                    crate::additional_rows::Settings {
                        collision_extend: 0.2,
                        stiffness0: 1.,
                        stiffness1: 1.,
                        damping: 1.,
                        max_pitch: 0.1,
                        max_roll: 0.,
                        restitution: 0.8,
                    },
                    config.wheels.map(|w| w.spring),
                    selected_additional::Eligibility {
                        flag_b8: scenario == 1,
                        flag_38: scenario == 2,
                    },
                    [0.; 3],
                    [0.5; 16],
                )
                .unwrap();
                if scenario == 3 {
                    additional.mounts[9].damping = f32::NAN;
                }
                let parent = selected_parent::State::new(
                    selected_parent::Settings {
                        helpers: helper_settings,
                        core_mass: 1.,
                        wheel_mass: 1.,
                        hull_size: [1.; 3],
                        aiming: crate::hull_aiming::Settings::read(&modes["modes"][0]["result"])
                            .unwrap(),
                    },
                    selected_parent::Input {
                        flag_610: false,
                        flag_730: false,
                        idle_predicate: false,
                        aiming: crate::hull_aiming::Input {
                            pitch_active: false,
                            yaw_active: false,
                            correction_enabled: false,
                            target: [[1., 0., 0.], [0., 1., 0.], [0., 0., 1.]],
                        },
                        category_factors: [1.; 3],
                        hydro: crate::hydro_resistance::Parameters {
                            linear: 0.,
                            angular: 0.,
                        },
                    },
                    crate::selected_helpers::State::new([0.; 3], 0.),
                    [false; 2],
                    additional,
                    crate::hull_aiming::State::native_initial(),
                );
                let mut dynamics = Concrete::selected(
                    drive_settings,
                    selected_drive::Input {
                        requested: 1,
                        cruise: 0,
                        core_mode: 0,
                        vehicle_state: 0,
                        idle_only: false,
                        bounds: [[-1., -0.5, -2.], [1., 0.5, 2.]],
                        ground_factor: 1.,
                        require_both_contacts: true,
                        disabled_torque: [0.; 3],
                    },
                    selected_drive::State {
                        controller: keyboard.controller,
                        motor,
                    },
                    parent,
                    11,
                )
                .unwrap();
                let saved = state.bodies.clone();
                let saved_motor = dynamics.drive.motor.clone();
                let saved_helpers = dynamics.parent.helpers.clone();
                let saved_frames = state.accepted_frames;
                let mut materials = TestMaterials {
                    reject: None,
                    fixed_profile: true,
                };
                let timing = OwnerTimeSteps::from_owner(0.01, 2, first, 20).unwrap();
                let budgets = Budgets {
                    phases: 3,
                    channel_updates: 100000,
                };
                let result = state.advance(
                    &scene,
                    &config,
                    &mut dynamics,
                    &mut materials,
                    timing,
                    budgets,
                );
                if scenario == 3 {
                    assert!(result.is_err());
                    assert_eq!(state.bodies, saved);
                    assert_eq!(dynamics.drive.motor, saved_motor);
                    assert_eq!(dynamics.parent.helpers, saved_helpers);
                    assert_eq!(dynamics.parent.additional.caches, [0.5; 16]);
                    assert_eq!(state.accepted_frames, saved_frames);
                    continue;
                }
                let report = result.unwrap();
                assert_eq!(report.primary.len(), 2);
                if scenario == 0 {
                    let additional = report.additional.unwrap();
                    assert!((14..=16).contains(&additional.rows.len()));
                    assert_eq!(additional.solver.first_boundary, None);
                    assert_eq!(
                        state.bodies[12].last_dt(),
                        Some(timing.additional_body_dt())
                    );
                    assert_eq!(state.bodies[12].buffers.force, [0.; 3]);
                    assert_ne!(dynamics.parent.additional.caches, [0.5; 16]);
                    accepted_primary = Some(state.bodies[..12].to_vec());
                    state
                        .advance(
                            &scene,
                            &config,
                            &mut dynamics,
                            &mut materials,
                            timing,
                            budgets,
                        )
                        .unwrap();
                    assert_eq!(state.accepted_frames, saved_frames + 2);
                } else {
                    assert!(report.additional.is_none());
                    assert_eq!(state.bodies[12], saved[12]);
                    // Helper solving must never re-integrate primary bodies.
                    assert_eq!(state.bodies[..12], accepted_primary.as_ref().unwrap()[..]);
                    assert_eq!(dynamics.parent.additional.caches, [0.5; 16]);
                }
            }
        }
    }

    #[test]
    fn airborne_reset_clears_friction_and_restores_profile_without_erasing_report_load() {
        let scene = crate::collision::tests::flat_scene(0.5);
        let (mut state, config) = fixture();
        for body in &mut state.bodies {
            body.frame.center[1] = 3.;
        }
        for wheel in &mut state.wheels {
            wheel.friction = [3., 4.];
            wheel.profile_factor = 0.2;
            wheel.report_load = 7.;
        }
        let mut producer = ground_producer(&scene, &config, &state, selected_materials());
        let input = producer
            .produce(
                OwnerPhase::Primary { substep: 0 },
                &mut state.bodies,
                PassSettings::from_owner(0.01, 0, 4).unwrap(),
            )
            .unwrap()
            .unwrap();
        let callback = input.callbacks.as_ref().unwrap();
        assert!(
            callback.chassis[0]
                .tracks
                .iter()
                .all(|track| !track.active && track.friction == [0.; 2])
        );
        assert_eq!(callback.track_loads[0], [7.; 10]);
        assert!(
            producer
                .wheels
                .iter()
                .all(|wheel| wheel.profile_factor == 1. && wheel.report_load == 7.)
        );
    }

    #[test]
    fn shared_slope_row_uses_current_up_axis_and_weighted_wheel_center() {
        let scene = crate::collision::tests::flat_scene(0.5);
        let (mut state, mut settings) = fixture();
        state.bodies[0].frame.basis = [[1., 0., 0.], [0., 0.6, 0.8], [0., -0.8, 0.6]];
        state.bodies[0].linear_velocity = [0., 0.8, -0.6];
        for i in 0..WHEEL_COUNT {
            let x = i as f32 * 0.1;
            state.bodies[i + 1].frame.center[0] += x;
            settings.wheels[i].spring.local_mount[0] = x;
            settings.wheels[i].body_mass = (i + 1) as f32;
        }
        let center = crate::slope_resistance::wheel_center(
            &settings
                .wheels
                .iter()
                .enumerate()
                .map(|(i, wheel)| (wheel.body_mass, state.bodies[i + 1].frame.center))
                .collect::<Vec<_>>(),
        )
        .unwrap();
        assert_ne!(center, state.bodies[0].frame.center);
        let mut producer = Producer {
            scene: &scene,
            config: &settings,
            dynamics: TransactionProbe {
                produced: 0,
                accepted: 0,
                reject_additional: false,
                motor_torque: 0.,
                keyboard: None,
            },
            materials: TestMaterials {
                reject: None,
                fixed_profile: true,
            },
            wheels: state.wheels,
            contacts: [None; WHEEL_COUNT],
            springs: [0; WHEEL_COUNT],
            joints: [[0; 2]; WHEEL_COUNT],
            joint_limits: [None; WHEEL_COUNT],
            axles: [[0; 2]; WHEEL_COUNT],
            drives: [None; WHEEL_COUNT],
            brakes: [None; WHEEL_COUNT],
            locks: [None; WHEEL_COUNT],
            slope_cache: 0.3,
            slope_row: None,
        };
        let pass = PassSettings::from_owner(0.01, 2, 2).unwrap();
        for substep in 0..3 {
            if substep == 1 {
                for (i, wheel) in producer.wheels.iter_mut().enumerate() {
                    assert!(wheel.contact.is_some());
                    wheel.contact_caches.normal = (i + 1) as f32;
                }
            } else if substep == 2 {
                state.bodies[0].frame.basis = [[1., 0., 0.], [0., 1., 0.], [0., 0., 1.]];
            }
            let phase = producer
                .produce(OwnerPhase::Primary { substep }, &mut state.bodies, pass)
                .unwrap()
                .unwrap();
            if substep == 2 {
                assert!(
                    producer.slope_row.is_none(),
                    "upright core must skip the shared slope row"
                );
                continue;
            }
            let Constraint::Surface(row) = &phase.constraints[producer.slope_row.unwrap()] else {
                panic!("surface row required")
            };
            assert_eq!(row.axis, state.bodies[0].frame.basis[2]);
            assert_eq!(row.anchor, center);
            assert_eq!(row.cached_impulse, 0.3);
            assert_eq!(row.upper, 0.);
            assert!((row.lower - if substep == 0 { 0. } else { -44. }).abs() < 1e-5);
        }
    }

    #[test]
    fn absent_motor_drive_lock_and_slope_rows_clear_their_old_caches() {
        let scene = crate::collision::tests::flat_scene(0.5);
        let (mut state, settings) = fixture();
        state.slope_cache = 7.;
        for wheel in &mut state.wheels {
            wheel.drive_cache = 7.;
            wheel.lock_cache = 7.;
        }
        let mut keyboard = KeyboardProbe::new(0);
        keyboard.motor.caches = crate::motor_phase::Caches { soft: 7., hard: 7. };
        let mut dynamics = TransactionProbe {
            produced: 0,
            accepted: 0,
            reject_additional: false,
            motor_torque: 0.,
            keyboard: Some(keyboard),
        };
        state
            .advance(
                &scene,
                &settings,
                &mut dynamics,
                &mut TestMaterials {
                    reject: None,
                    fixed_profile: true,
                },
                OwnerTimeSteps::from_owner(0.01, 1, 2, 8).unwrap(),
                Budgets {
                    phases: 2,
                    channel_updates: 100000,
                },
            )
            .unwrap();
        assert_eq!(state.slope_cache, 0.);
        for wheel in &state.wheels {
            assert_eq!(wheel.drive_cache, 0.);
            assert_eq!(wheel.lock_cache, 0.);
        }
        assert_eq!(
            dynamics.keyboard.unwrap().motor.caches,
            crate::motor_phase::Caches { soft: 0., hard: 0. }
        );
    }

    #[test]
    fn wheel_lock_limits_use_only_the_current_contact_warm_load() {
        let scene = crate::collision::tests::flat_scene(0.5);
        let (mut state, settings) = fixture();
        state.bodies[1].angular_velocity = [2., 0., 0.];
        let mut producer = Producer {
            scene: &scene,
            config: &settings,
            dynamics: TransactionProbe {
                produced: 0,
                accepted: 0,
                reject_additional: false,
                motor_torque: 0.,
                keyboard: None,
            },
            materials: TestMaterials {
                reject: None,
                fixed_profile: true,
            },
            wheels: state.wheels,
            contacts: [None; WHEEL_COUNT],
            springs: [0; WHEEL_COUNT],
            joints: [[0; 2]; WHEEL_COUNT],
            joint_limits: [None; WHEEL_COUNT],
            axles: [[0; 2]; WHEEL_COUNT],
            drives: [None; WHEEL_COUNT],
            brakes: [None; WHEEL_COUNT],
            locks: [None; WHEEL_COUNT],
            slope_cache: state.slope_cache,
            slope_row: None,
        };
        let pass = PassSettings::from_owner(0.01, 2, 2).unwrap();
        for (substep, expected) in [0., -1., 0.].into_iter().enumerate() {
            if substep == 1 {
                assert!(producer.wheels[0].contact.is_some());
                producer.wheels[0].contact_caches.normal = 10.;
            } else if substep == 2 {
                // The old load cannot survive a replaced contact identity.
                producer.wheels[0].contact = None;
            }
            let phase = producer
                .produce(
                    OwnerPhase::Primary {
                        substep: substep as u32,
                    },
                    &mut state.bodies,
                    pass,
                )
                .unwrap()
                .unwrap();
            assert_eq!(state.bodies[1].buffers.torque, [0.; 3]);
            let Constraint::MixedSurface(row) = &phase.constraints[producer.locks[0].unwrap()]
            else {
                panic!("native static lock row required")
            };
            assert_eq!(row.body, 1);
            assert_eq!(row.lower, expected);
            assert_eq!(row.upper, -expected);
        }
    }

    #[test]
    fn side_contact_boost_uses_all_acquired_wheels_and_clears_between_phases() {
        let scene = crate::collision::tests::flat_scene(0.5);
        let (mut state, mut settings) = fixture();
        for wheel in 0..WHEEL_COUNT {
            settings.wheels[wheel].drive_control = wheel % 2;
            if wheel % 2 == 1 {
                state.bodies[wheel + 1].frame.center[1] = 3.;
            }
        }
        let mut producer = Producer {
            scene: &scene,
            config: &settings,
            dynamics: TransactionProbe {
                produced: 0,
                accepted: 0,
                reject_additional: false,
                motor_torque: 0.,
                keyboard: None,
            },
            materials: TestMaterials {
                reject: None,
                fixed_profile: false,
            },
            wheels: state.wheels,
            contacts: [None; WHEEL_COUNT],
            springs: [0; WHEEL_COUNT],
            joints: [[0; 2]; WHEEL_COUNT],
            joint_limits: [None; WHEEL_COUNT],
            axles: [[0; 2]; WHEEL_COUNT],
            drives: [None; WHEEL_COUNT],
            brakes: [None; WHEEL_COUNT],
            locks: [None; WHEEL_COUNT],
            slope_cache: state.slope_cache,
            slope_row: None,
        };
        // The last wheel is the only possible contact on the other side. The
        // first wheel's scale must already see it, then clear on contact loss.
        for (substep, both_sides) in [false, true, false].into_iter().enumerate() {
            state.bodies[10].frame.center[1] = if both_sides { 0.6 } else { 3. };
            let phase = producer
                .produce(
                    OwnerPhase::Primary {
                        substep: substep as u32,
                    },
                    &mut state.bodies,
                    PassSettings::from_owner(0.01, 2, 2).unwrap(),
                )
                .unwrap()
                .unwrap();
            let chassis = &phase.callbacks.as_ref().unwrap().chassis[0];
            assert!(chassis.tracks[0].active);
            assert_eq!(chassis.tracks[9].active, both_sides);
            assert_eq!(
                chassis.tracks[0].lateral_scale,
                if both_sides { 2. } else { 1. }
            );
        }
    }

    #[test]
    fn movement_signals_drive_reverse_and_pivot_the_synthetic_machine() {
        let scene = crate::collision::tests::flat_scene(0.5);
        let mut previous = None;
        for fixed_profile in [true, false] {
            let mut outputs = Vec::new();
            for requested in [1, 2, 4, 8, 0] {
                let (mut state, mut settings) = fixture();
                state.bodies[0].frame.center[1] = 0.9;
                settings.gravity_forces[11] = [0.; 3];
                for wheel in 0..WHEEL_COUNT {
                    let x = if wheel % 2 == 0 { -1. } else { 1. };
                    // This skid-steering fixture has a shorter axle span than its
                    // track gauge, so lateral static grip cannot hold both pivots.
                    let z = ((wheel / 2) as f32 - 2.) * 0.5;
                    state.bodies[wheel + 1].frame.center = [10. + x, 0.9, 10. + z];
                    settings.wheels[wheel].spring.local_mount = [x, -0.3, z];
                    settings.wheels[wheel].drive_control = wheel % 2;
                }
                let mut dynamics = TransactionProbe {
                    produced: 0,
                    accepted: 0,
                    reject_additional: false,
                    motor_torque: 0.,
                    keyboard: Some(KeyboardProbe::new(requested)),
                };
                for frame in 0..20 {
                    state
                        .advance(
                            &scene,
                            &settings,
                            &mut dynamics,
                            &mut TestMaterials {
                                reject: None,
                                fixed_profile,
                            },
                            OwnerTimeSteps::from_owner(0.01, 2, 4, 20).unwrap(),
                            Budgets {
                                phases: 3,
                                channel_updates: 100000,
                            },
                        )
                        .unwrap_or_else(|error| {
                            panic!("signals {requested}, frame {frame}: {error:?}")
                        });
                }
                outputs.push((
                    state.bodies[0].frame.center[2] - 10.,
                    state.bodies[0].angular_velocity[1],
                ));
            }
            assert!(outputs[0].0 > 0.00001, "forward: {outputs:?}");
            assert!(outputs[1].0 < -0.00001, "reverse: {outputs:?}");
            assert!(
                outputs[2].1.abs() > 0.001
                    && outputs[3].1.abs() > 0.001
                    && outputs[2].1.abs() < 1.
                    && outputs[3].1.abs() < 1.
                    && outputs[2].1 * outputs[3].1 < 0.,
                "opposite pivots: {outputs:?}"
            );
            assert!(outputs[4].0.abs() < 0.00001, "neutral: {outputs:?}");
            if let Some(expected) = previous.as_ref() {
                // A material provider cannot override the owner's live profile.
                assert_eq!(&outputs, expected);
            }
            previous = Some(outputs);
        }
    }
}
