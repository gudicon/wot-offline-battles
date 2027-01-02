//! One selected machine assembled from reviewed products and explicit runtime state.
use crate::{
    chassis::NormalPolicy,
    collision::CollisionScene,
    machine::{self, WHEEL_COUNT},
    material_settings::{GroundQueries, SelectedMaterials},
    selected_chassis,
    selected_dynamics::Concrete,
    selected_mode::{DynamicsInput, Error, SelectedConstruction, WheelPhaseSettings},
    solver::{
        self,
        callbacks::{ImpulseSource, Track},
        owner::{BodyRole, FrameReport, OwnerTimeSteps},
    },
};

/// Exact owner header +dc/+10c/+e0, supplied explicitly or at fresh creation.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct WorldSettings {
    substeps: u32,
    first: u32,
    total: u32,
}

impl WorldSettings {
    pub fn counts(self) -> [u32; 3] {
        [self.substeps, self.first, self.total]
    }
    /// Fresh WGPhysics owner construction (f56fad/f56fb7/f57056).
    /// Never use this to infer an existing world's configured header.
    pub fn native_creation() -> Self {
        Self {
            substeps: 1,
            first: 4,
            total: 10,
        }
    }

    pub fn new(substeps: u32, first: u32, total: u32) -> Result<Self, solver::Error> {
        if substeps == 0 || total < first {
            return Err(solver::Error::InvalidIterations);
        }
        Ok(Self {
            substeps,
            first,
            total,
        })
    }
    pub fn time_steps(self, frame_dt: f32) -> Result<OwnerTimeSteps, solver::Error> {
        OwnerTimeSteps::from_owner(frame_dt, self.substeps, self.first, self.total)
    }
}

/// Runtime/global/group identities and persistent state retain their genuine
/// producers. There is intentionally no Default or partial-settings fallback.
#[derive(Clone, Debug)]
pub struct Input {
    pub wheel_phase: WheelPhaseSettings,
    pub dynamics: DynamicsInput,
    pub chassis_runtime: selected_chassis::Runtime,
    pub contact_report_groups: [usize; WHEEL_COUNT],
    pub report_group_count: usize,
    pub wheel_memory: [machine::WheelMemory; WHEEL_COUNT],
    pub slope_cache: f32,
    pub accepted_frames: u64,
    pub squared_alignment_threshold: f32,
    pub static_normal_policy: NormalPolicy,
    pub force_wheel_lock: bool,
    pub world: WorldSettings,
}

#[derive(Clone, Debug)]
pub struct SelectedMachine<Q> {
    pub state: machine::State,
    pub settings: machine::Settings,
    pub dynamics: Concrete,
    pub materials: SelectedMaterials<Q>,
    pub world: WorldSettings,
}

impl<Q: Clone> SelectedMachine<Q> {
    /// Explicit engine command after construction/mode application, which
    /// disables the native motor. Held movement input does not enable it.
    pub fn set_engine_enabled(&mut self, enabled: bool) -> Result<(), machine::Error> {
        let index = self.dynamics.motor_index();
        let body = self
            .state
            .bodies
            .get_mut(index)
            .ok_or(machine::Error::InvalidLayout)?;
        self.dynamics
            .drive
            .motor
            .set_enabled(&self.dynamics.settings.engine.motor_mode(), body, enabled)
            .map_err(Into::into)
    }

    /// Bodies are core, ten pair-major tracks, motor, then additional helper.
    /// All products stage locally; a late reader/layout failure changes neither
    /// the construction nor its material/query owner.
    pub fn build(
        construction: &SelectedConstruction<Q>,
        normal_mode: &serde_json::Value,
        input: Input,
    ) -> Result<Self, Error> {
        if input.report_group_count == 0
            || input
                .contact_report_groups
                .into_iter()
                .chain(input.wheel_phase.joint_report_groups)
                .any(|g| g >= input.report_group_count)
        {
            return Err(Error::Dynamics(machine::Error::InvalidLayout));
        }
        if !input.squared_alignment_threshold.is_finite() || !input.slope_cache.is_finite() {
            return Err(Error::Chassis(solver::Error::NonFiniteInput));
        }
        if input.squared_alignment_threshold < 0. {
            return Err(Error::Chassis(solver::Error::InvalidLimits));
        }
        match input.static_normal_policy {
            NormalPolicy::NormalizeSurface => {
                return Err(Error::Dynamics(machine::Error::InvalidLayout));
            }
            NormalPolicy::Blend { factor } if !factor.is_finite() => {
                return Err(Error::Chassis(solver::Error::NonFiniteInput));
            }
            _ => {}
        }
        let chassis = construction.chassis_settings()?;
        let built = construction.dynamics(normal_mode, input.wheel_phase, input.dynamics)?;
        let forces = chassis
            .gravity_forces(
                construction.settings.core.mass,
                built.wheels.map(|wheel| wheel.body_mass),
            )
            .map_err(Error::Chassis)?;
        let tracks = built
            .wheels
            .iter()
            .enumerate()
            .map(|(i, wheel)| Track {
                friction: input.wheel_memory[i].friction,
                report_group: input.contact_report_groups[i],
                active: false,
                impulse: ImpulseSource::Constant(0.),
                factor_index: wheel.drive_control,
                // Reset/registration lanes: machine overwrites these before an
                // active track's initial grip publication. They are not warm caches.
                longitudinal_scale: 1.,
                lateral_scale: 1.,
                longitudinal_constraint: 0,
                lateral_constraint: 0,
            })
            .collect();
        let callback = chassis
            .bind(input.chassis_runtime, tracks)
            .map_err(Error::Chassis)?;
        let mut bodies = Vec::with_capacity(WHEEL_COUNT + 3);
        bodies.push(construction.bodies.core.clone());
        bodies.extend(construction.wheels.iter().cloned());
        bodies.push(construction.bodies.motor_body.clone());
        bodies.push(built.helper_body);
        Ok(Self {
            state: machine::State {
                bodies,
                wheels: input.wheel_memory,
                accepted_frames: input.accepted_frames,
                slope_cache: input.slope_cache,
            },
            settings: machine::Settings {
                wheels: built.wheels,
                gravity_forces: forces,
                auxiliary_roles: vec![BodyRole::Vehicle, BodyRole::AdditionalHelper],
                squared_alignment_threshold: input.squared_alignment_threshold,
                static_normal_policy: input.static_normal_policy,
                chassis: callback,
                brake_factors: input.chassis_runtime.brake_factors,
                roller_friction: input.chassis_runtime.roller_friction,
                report_group_count: input.report_group_count,
                force_wheel_lock: input.force_wheel_lock,
            },
            dynamics: built.dynamics,
            materials: construction.settings.materials.clone(),
            world: input.world,
        })
    }
}

impl<Q: GroundQueries + Clone> SelectedMachine<Q> {
    /// Fresh owner timing per frame, retaining the existing whole-frame body,
    /// control, cache and material/query transaction and all work budgets.
    pub fn advance(
        &mut self,
        scene: &CollisionScene,
        frame_dt: f32,
        budgets: machine::Budgets,
    ) -> Result<FrameReport, machine::Error> {
        let timing = self.world.time_steps(frame_dt)?;
        self.state.advance(
            scene,
            &self.settings,
            &mut self.dynamics,
            &mut self.materials,
            timing,
            budgets,
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        drive_control,
        material_settings::{GROUND_FIELDS, GroundOwner, SceneGroundQueries},
        motor::MotorState,
        physics_runtime::{Override, RuntimeParameters, WheelResistanceParameter::*},
        selected_mode::{BodyMotion, ConstructionInput},
        solver::callbacks::BrakeFactors,
    };
    use serde_json::{Value, json};

    /// Explicit synthetic settings/runtime, not an installed vehicle profile.
    fn fixture() -> (SelectedConstruction<SceneGroundQueries>, Value, Input) {
        let modes: Value =
            serde_json::from_str(include_str!("../tests/fixtures/vehicle-modes-golden.json"))
                .unwrap();
        let mut mode = modes["modes"][0]["result"].clone();
        mode["fullMass"] = json!(10.);
        mode["gravity"] = json!(10.);
        mode["hullSize"] = json!([2., 1., 4.]);
        mode["hullCOMShiftY"] = json!(-0.3);
        let chassis = &mut mode["chassis"];
        for (name, value) in [
            ("chassisMass", 3.),
            ("chassisMassFraction", 0.3),
            ("wheelRadius", 0.4),
            ("clearance", 0.2),
            ("wheelPenetration", 0.02),
            ("stiffness0", 1000.),
            ("stiffness1", 100.),
            ("damping", 10.),
            ("trackGaugeFactor", 0.8),
            ("wheelDryFrictionFactor", 0.2),
            ("wheelSinkageResistFactor", 0.1),
        ] {
            chassis[name] = json!(value);
        }
        chassis["stiffnessFactors"] = json!([1., 2., 3., 2., 1.]);
        chassis["roadWheelPositions"] = json!([-1., -0.5, 0., 0.5, 1.]);
        for suffix in ["Terrain", "StaticObject", "DynamicObject"] {
            chassis[format!("slopeResist{suffix}")] = json!([1., 0.8, 0.1]);
            chassis[format!("slopeGripLng{suffix}")] = json!([0., 1., 1., 1.]);
            chassis[format!("slopeGripSdw{suffix}")] = json!([0., 1., 1., 1.]);
        }
        let record: Value = GROUND_FIELDS
            .iter()
            .map(|key| ((*key).into(), json!(1.)))
            .collect::<serde_json::Map<String, Value>>()
            .into();
        chassis["grounds"] = json!({"0":{"firm":record,"medium":record,"soft":record}});
        let initial: Value = serde_json::from_str(include_str!(
            "../tests/fixtures/physics-runtime-golden.json"
        ))
        .unwrap();
        let mut runtime = RuntimeParameters::read_initial(
            serde_json::to_vec(&initial["initial"]).unwrap().as_slice(),
        )
        .unwrap();
        runtime
            .apply_overrides(&[
                Override::GroundMaterialGroups(vec![vec![105]]),
                Override::WheelResistance(HullTiltCosineSlack, 0.),
                Override::WheelResistance(ArgOne, 0.5),
                Override::WheelResistance(ArgMax, 1.),
                Override::WheelResistance(ValMax, 2.),
            ])
            .unwrap();
        let motion = BodyMotion {
            basis: [[1., 0., 0.], [0., 1., 0.], [0., 0., 1.]],
            center: [10., 1., 10.],
            linear_velocity: [0.; 3],
            angular_velocity: [0.; 3],
            normalization_count: 0,
            record_history: true,
        };
        let motor = MotorState {
            enabled: true,
            throttle: 0.,
            power_factor: 1.,
            total_torque: 0.,
            losses: 0.,
            compensation: 0.,
            previous_speed: 0.,
            earlier_speed: 0.,
            previous_dt: 0.01,
        };
        let construction = SelectedConstruction::read(
            &mode,
            runtime,
            GroundOwner::native_initial(),
            [1.; 3],
            SceneGroundQueries,
            ConstructionInput {
                core_motion: motion.clone(),
                motor_motion: motion,
                motor,
                wheel_normalization_count: 0,
                wheel_record_history: true,
            },
        )
        .unwrap();
        let input = Input {
            wheel_phase: WheelPhaseSettings {
                joint_report_groups: std::array::from_fn(|i| i % 2),
                joint_limit_deadzone: 0.02,
            },
            dynamics: DynamicsInput {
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
                motor_caches: crate::motor_phase::Caches { soft: 0., hard: 0. },
                drive: crate::selected_drive::Input {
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
                parent: crate::selected_parent::Input {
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
                helper_caches: [0.; 3],
                aiming_state: crate::hull_aiming::State::native_initial(),
                anchor_factor: 0.,
                contact_bits: [false; 2],
                additional_eligibility: crate::selected_additional::Eligibility {
                    flag_b8: false,
                    flag_38: false,
                },
                additional_caches: [0.; 16],
            },
            chassis_runtime: selected_chassis::Runtime {
                impulse_cap_scale: 3.,
                roller_friction: crate::roller_friction::Settings {
                    gain_min: 0.05,
                    gain_max: 0.25,
                    angle_min_degrees: 20.,
                    angle_max_degrees: 45.,
                },
                brake_factors: BrakeFactors {
                    braked: 1.,
                    released: 1.,
                },
            },
            contact_report_groups: std::array::from_fn(|i| i % 2),
            report_group_count: 2,
            wheel_memory: [machine::WheelMemory {
                contact: None,
                last_contact_kind: None,
                contact_caches: crate::chassis::ContactCaches {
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
            }; 10],
            slope_cache: 0.,
            accepted_frames: 0,
            squared_alignment_threshold: 1e-8,
            static_normal_policy: NormalPolicy::CoreUp,
            force_wheel_lock: false,
            world: WorldSettings::new(2, 4, 20).unwrap(),
        };
        (construction, mode, input)
    }

    #[test]
    fn engine_command_after_mode_application_updates_the_owned_body_atomically() {
        let (construction, mode, input) = fixture();
        let mut machine = SelectedMachine::build(&construction, &mode, input).unwrap();
        let index = machine.dynamics.motor_index();
        let initial = machine.state.bodies[index].clone();
        assert!(!machine.dynamics.drive.motor.motor.enabled);
        machine.set_engine_enabled(true).unwrap();
        assert!(machine.dynamics.drive.motor.motor.enabled);
        assert_eq!(
            machine.state.bodies[index].angular_velocity[0],
            machine.dynamics.settings.engine.motor_mode().idle_speed
        );
        assert_eq!(machine.state.bodies[index].frame, initial.frame);
        let enabled_body = machine.state.bodies[index].clone();
        machine.set_engine_enabled(true).unwrap();
        assert_eq!(machine.state.bodies[index], enabled_body);
        let mode = machine.dynamics.settings.engine.motor_mode();
        machine
            .dynamics
            .drive
            .motor
            .begin(&mode, &enabled_body, 0)
            .unwrap();
        let before = machine.dynamics.drive.motor.clone();
        assert!(machine.set_engine_enabled(false).is_err());
        assert_eq!(machine.dynamics.drive.motor, before);
        assert_eq!(machine.state.bodies[index], enabled_body);
    }

    #[test]
    fn selected_machine_joins_bodies_callbacks_materials_and_both_frame_phases() {
        let (construction, mode, input) = fixture();
        let saved = construction.bodies.clone();
        let mut machine = SelectedMachine::build(&construction, &mode, input).unwrap();
        assert_eq!(machine.state.bodies.len(), 13);
        assert_eq!(machine.settings.chassis.load_divisor, 5);
        assert_eq!(machine.settings.chassis.owner_mode_0, 10.);
        assert_eq!(machine.settings.chassis.owner_mode_4, 10.);
        assert_eq!(machine.settings.chassis.impulse_gain, 0.2);
        assert_eq!(machine.settings.chassis.load_gain, 0.1);
        assert_eq!(machine.settings.gravity_forces[0], [0., -70., 0.]);
        assert!(
            machine.settings.gravity_forces[1..11]
                .iter()
                .all(|v| *v == [0., -3., 0.])
        );
        let scene = crate::collision::tests::flat_scene(0.5);
        for _ in 0..2 {
            let report = machine
                .advance(
                    &scene,
                    0.01,
                    machine::Budgets {
                        phases: 3,
                        channel_updates: 100000,
                    },
                )
                .unwrap();
            assert_eq!(report.primary.len(), 2);
            assert!(report.additional.is_some());
        }
        assert_eq!(machine.state.accepted_frames, 2);
        assert_ne!(
            machine.state.bodies[0].frame.center,
            saved.core.frame.center
        );
        // Integration may separate individual tracks. The retained native
        // class proves that every wheel actually reached contact acquisition;
        // it must not be confused with its current active-contact identity.
        assert!(
            machine
                .state
                .wheels
                .iter()
                .all(|w| w.last_contact_kind.is_some())
        );
        assert_eq!(construction.bodies, saved);
        let before = machine.state.bodies.clone();
        let motor = machine.dynamics.drive.motor.clone();
        let ground = machine.materials.ground;
        let aiming = machine.dynamics.parent.aiming;
        machine.dynamics.parent.additional.mounts[9].damping = f32::NAN;
        assert!(
            machine
                .advance(
                    &scene,
                    0.01,
                    machine::Budgets {
                        phases: 3,
                        channel_updates: 100000
                    }
                )
                .is_err()
        );
        assert_eq!(machine.state.bodies, before);
        assert_eq!(machine.state.accepted_frames, 2);
        assert_eq!(machine.dynamics.drive.motor, motor);
        assert_eq!(machine.materials.ground, ground);
        assert_eq!(machine.dynamics.parent.aiming, aiming);
    }

    #[test]
    fn current_hull_correction_overwrites_spring_axes_and_relaxes_between_frames() {
        let (construction, mode, mut input) = fixture();
        input.dynamics.aiming_state.correction = 0.1;
        input.dynamics.parent.aiming.pitch_active = true;
        input.dynamics.parent.aiming.correction_enabled = true;
        // A synthetic X-axis target rotation, with a nonzero pitch error.
        let (s, c) = 0.25_f32.sin_cos();
        input.dynamics.parent.aiming.target = [[1., 0., 0.], [0., c, s], [0., -s, c]];
        let mut machine = SelectedMachine::build(&construction, &mode, input).unwrap();
        machine.dynamics.parent.settings.aiming = crate::hull_aiming::Settings {
            reference_axis: 0.,
            speed: 0.5,
            minimum: -0.4,
            maximum: 0.4,
            stiffness: 2.,
            damping: 0.5,
            scale: 0.8,
            yaw_push: 1.,
        };
        // A stale numeric lane must be replaced by concrete Dynamics before
        // either implicit spring rows or their finite-input checks consume it.
        for wheel in &mut machine.settings.wheels {
            wheel.spring.axis_factor = f32::NAN;
        }
        let scene = crate::collision::tests::flat_scene(0.5);
        let budgets = machine::Budgets {
            phases: 3,
            channel_updates: 100000,
        };
        machine.advance(&scene, 0.01, budgets).unwrap();
        assert!(machine.dynamics.parent.aiming.pitch_error.abs() > 0.1);
        assert!((-0.4..=0.4).contains(&machine.dynamics.parent.aiming.correction));
        assert_eq!(machine.dynamics.parent.aiming.angular_acceleration, [0.; 3]);
        machine.dynamics.parent.input.aiming.pitch_active = false;
        machine.dynamics.parent.input.aiming.target = [[f32::NAN; 3]; 3];
        machine.dynamics.parent.aiming.correction = 0.003;
        machine.advance(&scene, 0.01, budgets).unwrap();
        assert_eq!(machine.dynamics.parent.aiming.correction.to_bits(), 0);
        let saved = machine.dynamics.parent.aiming;
        machine.dynamics.parent.additional.mounts[9].damping = f32::NAN;
        assert!(machine.advance(&scene, 0.01, budgets).is_err());
        assert_eq!(machine.dynamics.parent.aiming, saved);
    }

    #[test]
    fn invalid_group_or_runtime_settings_publish_no_machine() {
        let (construction, mode, input) = fixture();
        let saved = construction.bodies.clone();
        let mut bad = input.clone();
        bad.contact_report_groups[9] = 2;
        assert!(SelectedMachine::build(&construction, &mode, bad).is_err());
        let mut bad = input.clone();
        bad.chassis_runtime.impulse_cap_scale = f32::NAN;
        assert!(SelectedMachine::build(&construction, &mode, bad).is_err());
        let mut bad = input.clone();
        bad.chassis_runtime.roller_friction.angle_max_degrees = f32::INFINITY;
        assert!(SelectedMachine::build(&construction, &mode, bad).is_err());
        let mut bad = input;
        bad.squared_alignment_threshold = -1.;
        assert!(SelectedMachine::build(&construction, &mode, bad).is_err());
        assert_eq!(construction.bodies, saved);
    }

    #[test]
    fn hydro_parent_derives_current_com_and_rolls_back_a_late_failure() {
        let (construction, mode, mut input) = fixture();
        input.dynamics.parent.hydro = crate::hydro_resistance::Parameters {
            linear: 0.2,
            angular: 0.5,
        };
        let mut machine = SelectedMachine::build(&construction, &mode, input).unwrap();
        machine.state.bodies[0].linear_velocity = [2., 0., 0.];
        machine.state.bodies[0].angular_velocity = [0., 0.2, 0.];
        let scene = crate::collision::tests::flat_scene(0.5);
        let budgets = machine::Budgets {
            phases: 3,
            channel_updates: 100000,
        };
        machine.advance(&scene, 0.01, budgets).unwrap();
        assert_eq!(machine.state.accepted_frames, 1);
        let saved = machine.state.bodies.clone();
        let aiming = machine.dynamics.parent.aiming;
        machine.dynamics.parent.additional.mounts[9].damping = f32::NAN;
        assert!(machine.advance(&scene, 0.01, budgets).is_err());
        assert_eq!(machine.state.bodies, saved);
        assert_eq!(machine.dynamics.parent.aiming, aiming);
    }
}
