//! Selected settings, the core/motor mode block and wheel mass/tensor creation.
//! Runtime overrides and retained ground are explicit lifecycle inputs.
use crate::{
    body::lifecycle::RigidBody,
    core_mass::CoreMass,
    drive_control,
    engine_settings::EngineSettings,
    material_settings::{AssemblyError, GroundOwner, SelectedMaterials},
    motor::MotorState,
    orientation::{FrameState, Mat3, scaling_inverse},
    physics_runtime::RuntimeParameters,
    solver,
    wheel_mass::WheelMass,
};
use serde_json::Value;

#[derive(Clone, Debug, PartialEq)]
pub enum Error {
    Engine(solver::Error),
    Drive(solver::Error),
    Core(solver::Error),
    Wheels(solver::Error),
    Suspension(solver::Error),
    Materials(AssemblyError),
    CoreBody(solver::Error),
    MotorBody(solver::Error),
    WheelBody { wheel: usize, error: solver::Error },
    WheelPlacement(solver::Error),
    Layout(solver::Error),
    WheelSettings(solver::Error),
    Helpers(solver::Error),
    Dynamics(crate::machine::Error),
    Chassis(solver::Error),
}

/// Explicit creation state, independent of selected mass/inertia. These are
/// caller inputs, not an inference about the native vehicle constructor.
#[derive(Clone, Debug)]
pub struct BodyMotion {
    pub basis: Mat3,
    pub center: [f32; 3],
    pub linear_velocity: [f32; 3],
    pub angular_velocity: [f32; 3],
    pub normalization_count: u32,
    pub record_history: bool,
}

impl BodyMotion {
    fn build(
        self,
        inverse_mass: f32,
        local_inverse_inertia: Mat3,
    ) -> Result<RigidBody, solver::Error> {
        RigidBody::new(
            FrameState {
                basis: self.basis,
                center: self.center,
                local_inverse_inertia,
                normalization_count: self.normalization_count,
            },
            inverse_mass,
            self.linear_velocity,
            self.angular_velocity,
            self.record_history,
        )
    }
}

/// Only the bodies covered by Vehicle 0xf8438a..0xf844e9. This is not a
/// complete machine: wheels, chassis application and Dynamics remain separate.
#[derive(Clone, Debug, PartialEq)]
pub struct CoreAndMotor {
    pub core: RigidBody,
    pub motor_body: RigidBody,
    pub motor: MotorState,
}

#[derive(Clone, Debug)]
pub struct SelectedMode<Q> {
    pub engine: EngineSettings,
    pub drive: drive_control::Mode,
    pub core: CoreMass,
    pub wheel: WheelMass,
    pub materials: SelectedMaterials<Q>,
}

/// Selected construction products share one configured-mode input. This is
/// not machine::State: contacts, joints, helpers and Dynamics are not invented.
#[derive(Clone, Debug)]
pub struct SelectedConstruction<Q> {
    /// Immutable source snapshot for deferred travel-geometry assembly.
    configured_mode: Value,
    mode_construction: crate::selected_chassis::ModeConstruction,
    pub settings: SelectedMode<Q>,
    pub suspension: crate::selected_suspension::SelectedSuspension,
    pub layout: crate::wheel_layout::WheelLayout,
    pub bodies: CoreAndMotor,
    pub wheels: [RigidBody; crate::machine::WHEEL_COUNT],
}

#[derive(Clone, Debug)]
pub struct ConstructionInput {
    pub dimensions: [f32; 2],
    pub vertical_offset: f32,
    pub core_motion: BodyMotion,
    pub motor_motion: BodyMotion,
    pub motor: MotorState,
    pub wheel_normalization_count: u32,
    pub wheel_record_history: bool,
}

/// Phase-owned/runtime fields whose producers are separate from selected
/// descriptor assembly. Report-group IDs are identities, not wheel indices.
#[derive(Clone, Copy, Debug)]
pub struct WheelPhaseSettings {
    pub joint_report_groups: [usize; crate::machine::WHEEL_COUNT],
    pub joint_limit_deadzone: f32,
}

/// Effective runtime state for the concrete Dynamics owner. No configuration
/// coefficient, eligibility answer or warm cache is synthesized here.
#[derive(Clone, Debug)]
pub struct DynamicsInput {
    pub controller: drive_control::Controller,
    pub motor_caches: crate::motor_phase::Caches,
    pub drive: crate::selected_drive::Input,
    pub parent: crate::selected_parent::Input,
    pub aiming_state: crate::hull_aiming::State,
    pub helper_caches: [f32; 3],
    pub anchor_factor: f32,
    pub contact_bits: [bool; 2],
    pub additional_eligibility: crate::selected_additional::Eligibility,
    pub additional_caches: [f32; 16],
}

#[derive(Clone, Debug)]
pub struct DynamicsConstruction {
    pub dynamics: crate::selected_dynamics::Concrete,
    /// Native f91170 copy/reset from the current selected core body.
    pub helper_body: RigidBody,
    /// Shared mounts/settings for the primary machine and final helper rows.
    pub wheels: [crate::machine::WheelSettings; crate::machine::WHEEL_COUNT],
}

impl<Q> SelectedConstruction<Q> {
    pub fn chassis_settings(&self) -> Result<crate::selected_chassis::Settings, Error> {
        crate::selected_chassis::Settings::read(&self.configured_mode).map_err(Error::Chassis)
    }
    /// Complete both Dynamics phases from this immutable selected mode. This
    /// joins body/settings products; world registration, wheel memories and
    /// effective material resources retain their separate owners.
    pub fn dynamics(
        &self,
        normal_mode: &Value,
        phase: WheelPhaseSettings,
        input: DynamicsInput,
    ) -> Result<DynamicsConstruction, Error> {
        input
            .aiming_state
            .validate()
            .map_err(|e| Error::Dynamics(e.into()))?;
        let wheels = self.wheel_settings(phase)?;
        let helper_body =
            RigidBody::additional_from_core(&self.bodies.core, input.drive.disabled_torque)
                .map_err(Error::CoreBody)?;
        let additional = crate::selected_additional::State::new(
            crate::machine::WHEEL_COUNT + 2,
            self.mode_construction.additional,
            wheels.map(|w| w.spring),
            input.additional_eligibility,
            input.drive.disabled_torque,
            input.additional_caches,
        )
        .map_err(Error::Dynamics)?;
        let parent = crate::selected_parent::State::new(
            self.parent_settings(normal_mode)?,
            input.parent,
            crate::selected_helpers::State::new(input.helper_caches, input.anchor_factor),
            input.contact_bits,
            additional,
            input.aiming_state,
        );
        let dynamics = crate::selected_dynamics::Concrete::selected(
            self.drive_settings()?,
            input.drive,
            crate::selected_drive::State {
                controller: input.controller,
                motor: crate::motor_phase::State::new(
                    self.bodies.motor.clone(),
                    input.motor_caches,
                ),
            },
            parent,
            crate::machine::WHEEL_COUNT + 1,
        )
        .map_err(Error::Dynamics)?;
        Ok(DynamicsConstruction {
            dynamics,
            helper_body,
            wheels,
        })
    }

    pub fn helper_settings(
        &self,
        normal_mode: &Value,
    ) -> Result<crate::selected_helpers::Settings, Error> {
        crate::selected_helpers::Settings::read(&self.configured_mode, normal_mode)
            .map_err(Error::Helpers)
    }

    pub fn parent_settings(
        &self,
        normal_mode: &Value,
    ) -> Result<crate::selected_parent::Settings, Error> {
        crate::selected_parent::Settings::read(&self.configured_mode, normal_mode)
            .map_err(Error::Helpers)
    }
    /// Read deferred motor limits from the same immutable mode as body/spring
    /// construction. A later caller's unrelated mode cannot rebind this owner.
    pub fn drive_settings(&self) -> Result<crate::selected_drive::Settings, Error> {
        crate::selected_drive::Settings::read(&self.configured_mode).map_err(Error::Drive)
    }

    /// Bridge selected spring/mass products to the existing machine row owner.
    /// Phase state and effective runtime globals stay mandatory caller inputs.
    pub fn wheel_settings(
        &self,
        phase: WheelPhaseSettings,
    ) -> Result<[crate::machine::WheelSettings; crate::machine::WHEEL_COUNT], Error> {
        if ![phase.joint_limit_deadzone].into_iter().all(f32::is_finite) {
            return Err(Error::WheelSettings(solver::Error::NonFiniteInput));
        }
        let springs = self
            .suspension
            .spring_mounts(
                &self.configured_mode,
                &self.layout,
                // Registration placeholder; concrete Dynamics derives each
                // current primary axis before springs. Additional rows do
                // not consume this field.
                [0.; crate::machine::WHEEL_COUNT],
            )
            .map_err(Error::WheelSettings)?;
        Ok(std::array::from_fn(|wheel| crate::machine::WheelSettings {
            spring: springs[wheel],
            query_extension: self.mode_construction.additional.collision_extend,
            joint_offset: self.mode_construction.joint_offsets[wheel / 2],
            joint_limit_deadzone: phase.joint_limit_deadzone,
            joint_report_group: phase.joint_report_groups[wheel],
            drive_control: wheel % 2,
            body_mass: self.settings.wheel.mass,
        }))
    }

    /// Stage all readers and body creation before returning any products.
    /// Explicit geometry/lifecycle inputs retain their existing ownership.
    pub fn read(
        mode: &Value,
        runtime: RuntimeParameters,
        ground: GroundOwner,
        category_factors: [f32; 3],
        queries: Q,
        input: ConstructionInput,
    ) -> Result<Self, Error> {
        let mode_construction = crate::selected_chassis::ModeConstruction::native_initial();
        let (settings, suspension) = SelectedMode::read_with_suspension(
            mode,
            runtime,
            ground,
            category_factors,
            queries,
            mode_construction.load_weights,
        )?;
        let layout = crate::wheel_layout::WheelLayout::from_mode(
            mode,
            input.dimensions,
            input.vertical_offset,
        )
        .map_err(Error::Layout)?;
        let bodies = settings.construct_core_and_motor(
            input.core_motion,
            input.motor_motion,
            input.motor,
        )?;
        let wheels = settings.construct_wheels_for_core(
            &layout,
            &bodies.core,
            input.wheel_normalization_count,
            input.wheel_record_history,
        )?;
        Ok(Self {
            configured_mode: mode.clone(),
            mode_construction,
            settings,
            suspension,
            layout,
            bodies,
            wheels,
        })
    }
}

impl<Q> SelectedMode<Q> {
    /// Native creation passes the current core frame to TrackChassis:
    /// f90115..f90144 -> f86a50 -> f81453..f81456. Wheel translation
    /// composition retains this basis; f7f7a4..f7f836 zeros both velocities.
    /// History allocation and normalization counter remain explicit inputs.
    pub fn construct_wheels_for_core(
        &self,
        layout: &crate::wheel_layout::WheelLayout,
        core: &RigidBody,
        normalization_count: u32,
        record_history: bool,
    ) -> Result<[RigidBody; crate::machine::WHEEL_COUNT], Error> {
        self.construct_placed_wheels(
            layout,
            &core.frame,
            std::array::from_fn(|_| BodyMotion {
                basis: core.frame.basis,
                center: [0.; 3],
                linear_velocity: [0.; 3],
                angular_velocity: [0.; 3],
                normalization_count,
                record_history,
            }),
        )
    }

    /// Use reviewed layout coordinates with an explicit placement frame.
    /// Only centers are replaced; wheel orientation, velocities and history
    /// remain explicit caller state. Native constructor lifecycle is separate.
    pub fn construct_placed_wheels(
        &self,
        layout: &crate::wheel_layout::WheelLayout,
        placement: &FrameState,
        mut motions: [BodyMotion; crate::machine::WHEEL_COUNT],
    ) -> Result<[RigidBody; crate::machine::WHEEL_COUNT], Error> {
        let centers = layout
            .world_centers(placement)
            .map_err(Error::WheelPlacement)?;
        for (motion, center) in motions.iter_mut().zip(centers) {
            motion.center = center;
        }
        self.construct_wheels(motions)
    }

    /// Assemble selected settings and static suspension from one dictionary.
    /// Native load weights remain explicit and independent of stiffness.
    /// Neither result is published when any reader or spring setup fails.
    pub fn read_with_suspension(
        mode: &Value,
        runtime: RuntimeParameters,
        ground: GroundOwner,
        category_factors: [f32; 3],
        queries: Q,
        weights: [f32; 5],
    ) -> Result<(Self, crate::selected_suspension::SelectedSuspension), Error> {
        let selected = Self::read(mode, runtime, ground, category_factors, queries)?;
        let suspension = crate::selected_suspension::SelectedSuspension::from_mode(mode, weights)
            .map_err(Error::Suspension)?;
        Ok((selected, suspension))
    }

    /// Ten native wheel bodies with selected mass/tensors and explicit motion.
    /// The caller owns pose production and pair/side ordering; no placement,
    /// contact, cache, spring or chassis lifecycle state is fabricated here.
    pub fn construct_wheels(
        &self,
        motions: [BodyMotion; crate::machine::WHEEL_COUNT],
    ) -> Result<[RigidBody; crate::machine::WHEEL_COUNT], Error> {
        let wheels = motions
            .into_iter()
            .enumerate()
            .map(|(wheel, motion)| {
                motion
                    .build(self.wheel.inverse_mass, self.wheel.local_inverse_inertia)
                    .map_err(|error| Error::WheelBody { wheel, error })
            })
            .collect::<Result<Vec<_>, _>>()?;
        Ok(wheels.try_into().expect("one body per input wheel"))
    }

    /// Construct from explicit motion and motor state using selected tensors.
    /// Motor mode application owns the enabled/disabled speed/history behavior.
    pub fn construct_core_and_motor(
        &self,
        core_motion: BodyMotion,
        motor_motion: BodyMotion,
        motor: MotorState,
    ) -> Result<CoreAndMotor, Error> {
        let core = core_motion
            .build(self.core.inverse_mass, self.core.local_inverse_inertia)
            .map_err(Error::CoreBody)?;
        let motor_mode = self.engine.motor_mode();
        let tensor = scaling_inverse([motor_mode.inertia; 3]).map_err(Error::MotorBody)?;
        let motor_body = motor_motion.build(1., tensor).map_err(Error::MotorBody)?;
        let mut bodies = CoreAndMotor {
            core,
            motor_body,
            motor,
        };
        self.apply_core_and_motor(&mut bodies)?;
        Ok(bodies)
    }

    /// Reviewed core mass/tensor block followed by Engine mode application.
    /// Validate both world tensors before publishing any body or motor state.
    /// Pose, history, buffers and dt retain their existing owners; this does
    /// not execute the untraced leading virtual call or later chassis setup.
    pub fn apply_core_and_motor(&self, bodies: &mut CoreAndMotor) -> Result<(), Error> {
        let mut candidate = bodies.clone();
        candidate.core.inverse_mass = self.core.inverse_mass;
        candidate.core.frame.local_inverse_inertia = self.core.local_inverse_inertia;
        candidate
            .core
            .frame
            .world_inverse_inertia()
            .map_err(Error::CoreBody)?;
        if !candidate.core.inverse_mass.is_finite() {
            return Err(Error::CoreBody(solver::Error::NonFiniteInput));
        }
        candidate
            .motor
            .apply_mode(&self.engine.motor_mode(), &mut candidate.motor_body)
            .map_err(Error::MotorBody)?;
        candidate
            .motor_body
            .frame
            .world_inverse_inertia()
            .map_err(Error::MotorBody)?;
        *bodies = candidate;
        Ok(())
    }

    /// All readers consume the same configured dictionary. No defaults or
    /// material identity conversion are introduced at this boundary.
    pub fn read(
        mode: &Value,
        runtime: RuntimeParameters,
        ground: GroundOwner,
        category_factors: [f32; 3],
        queries: Q,
    ) -> Result<Self, Error> {
        let engine = EngineSettings::read(&mode["engine"]).map_err(Error::Engine)?;
        let drive = drive_control::Mode::read(mode, &engine.scalars).map_err(Error::Drive)?;
        let core = CoreMass::from_mode(mode).map_err(Error::Core)?;
        let wheel = WheelMass::from_mode(mode).map_err(Error::Wheels)?;
        let materials = SelectedMaterials::from_configured_mode(
            mode,
            runtime,
            ground,
            category_factors,
            queries,
        )
        .map_err(Error::Materials)?;
        Ok(Self {
            engine,
            drive,
            core,
            wheel,
            materials,
        })
    }
}

impl<Q: Clone> SelectedMode<Q> {
    /// Stage settings and the reviewed body block together. A late motor/body
    /// failure cannot leave the settings, shared ground or core partly changed.
    pub fn reconfigure_core_and_motor(
        &mut self,
        bodies: &mut CoreAndMotor,
        mode: &Value,
        runtime: RuntimeParameters,
        category_factors: [f32; 3],
    ) -> Result<(), Error> {
        let candidate = Self::read(
            mode,
            runtime,
            self.materials.ground,
            category_factors,
            self.materials.queries.clone(),
        )?;
        candidate.apply_core_and_motor(bodies)?;
        *self = candidate;
        Ok(())
    }

    /// Publish the complete settings together, retaining shared ground and
    /// query state across mode changes. Body/motor application remains a
    /// separate lifecycle operation; use reconfigure_core_and_motor to include
    /// the reviewed body block in the same transaction.
    pub fn reconfigure(
        &mut self,
        mode: &Value,
        runtime: RuntimeParameters,
        category_factors: [f32; 3],
    ) -> Result<(), Error> {
        let candidate = Self::read(
            mode,
            runtime,
            self.materials.ground,
            category_factors,
            self.materials.queries.clone(),
        )?;
        *self = candidate;
        Ok(())
    }
}
