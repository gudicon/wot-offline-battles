//! Composition uses reviewed configured modes and explicit synthetic runtime
//! and ground records. These cases do not establish stock vehicle handling.
use serde_json::{Value, json};
use wot_offline_server::{
    material_settings::{AssemblyError, GROUND_FIELDS, GroundOwner, SceneGroundQueries},
    motor::MotorState,
    physics_runtime::{Override, RuntimeParameters, WheelResistanceParameter::*},
    selected_mode::{BodyMotion, Error, SelectedMode},
};

fn inputs() -> (Value, RuntimeParameters) {
    let modes: Value =
        serde_json::from_slice(include_bytes!("fixtures/vehicle-modes-golden.json")).unwrap();
    let mut mode = modes["modes"][0]["result"].clone();
    let record: Value = GROUND_FIELDS
        .iter()
        .map(|key| ((*key).into(), json!(1.)))
        .collect::<serde_json::Map<String, Value>>()
        .into();
    mode["chassis"]["grounds"] = json!({"0": {"firm": record, "medium": record, "soft": record}});
    let fixture: Value =
        serde_json::from_slice(include_bytes!("fixtures/physics-runtime-golden.json")).unwrap();
    let mut runtime = RuntimeParameters::read_initial(
        serde_json::to_vec(&fixture["initial"]).unwrap().as_slice(),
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
    (mode, runtime)
}

fn motion(record_history: bool) -> BodyMotion {
    BodyMotion {
        basis: [[0., 0., -1.], [0., 1., 0.], [1., 0., 0.]],
        center: [7., 8., 9.],
        linear_velocity: [1., 2., 3.],
        angular_velocity: [12., 0., 0.],
        normalization_count: 17,
        record_history,
    }
}

fn motor(enabled: bool) -> MotorState {
    MotorState {
        enabled,
        throttle: 0.3,
        power_factor: 0.8,
        total_torque: 4.,
        losses: 5.,
        compensation: 0.25,
        previous_speed: 6.,
        earlier_speed: 7.,
        previous_dt: 0.02,
    }
}

#[test]
fn selected_drive_composes_signals_planning_limits_solver_and_acceptance() {
    use wot_offline_server::{
        drive_control, motor_phase, selected_drive, simulation, solver::passes::PassSettings,
    };
    let (mode, runtime) = inputs();
    let selected = SelectedMode::read(
        &mode,
        runtime,
        GroundOwner::native_initial(),
        [1.; 3],
        SceneGroundQueries,
    )
    .unwrap();
    let config = selected_drive::Settings::read(&mode).unwrap();
    let settings = PassSettings::from_owner(0.01, 1, 2).unwrap();
    for requested in [0, 1, 2, 4, 8] {
        let mut bodies = selected
            .construct_core_and_motor(motion(true), motion(true), motor(true))
            .unwrap();
        let mut drive = selected_drive::State {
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
                    release_timers: [0.015, 0.005],
                },
            },
            motor: motor_phase::State::new(
                bodies.motor.clone(),
                motor_phase::Caches { soft: 0., hard: 0. },
            ),
        };
        let input = selected_drive::Input {
            requested,
            core_mode: 0,
            vehicle_state: 0,
            idle_only: false,
            bounds: [[-1., -0.5, -2.], [1., 0.5, 2.]],
            ground_factor: 1.,
            require_both_contacts: true,
            disabled_torque: [0.; 3],
        };
        let mut rows = Vec::new();
        let plan = drive
            .begin_primary(
                &config,
                input,
                selected_drive::Primary {
                    core: &bodies.core,
                    motor_body: &mut bodies.motor_body,
                    motor_index: 0,
                    ground_rotation_factor: GroundOwner::native_initial().record.fields[9],
                    settings,
                    rows: &mut rows,
                },
            )
            .unwrap();
        assert_eq!(plan.controls.len(), 2);
        assert!(plan.require_both_contacts);
        let turn_time = if requested & 0xc != 0 {
            settings.dt()
        } else {
            0.
        };
        assert_eq!(drive.controller.turn_time, turn_time);
        assert!(!rows.is_empty());
        let before = bodies.motor_body.clone();
        assert!(
            drive
                .begin_primary(
                    &config,
                    input,
                    selected_drive::Primary {
                        core: &bodies.core,
                        motor_body: &mut bodies.motor_body,
                        motor_index: 0,
                        ground_rotation_factor: GroundOwner::native_initial().record.fields[9],
                        settings,
                        rows: &mut rows
                    }
                )
                .is_err()
        );
        assert_eq!(bodies.motor_body, before);
        assert_eq!(drive.controller.turn_time, turn_time);
        let mut motor_bodies = vec![bodies.motor_body];
        let report = simulation::advance(
            &mut motor_bodies,
            &[settings.dt()],
            &rows,
            settings,
            None,
            100_000,
        )
        .unwrap();
        let center = motor_bodies[0].frame.center;
        drive.accept_primary(&mut motor_bodies[0], &report).unwrap();
        assert_eq!(motor_bodies[0].frame.center, center);
        assert!(drive.accept_primary(&mut motor_bodies[0], &report).is_err());
    }
}

#[test]
fn selected_construction_joins_one_mode_and_contains_late_placement_failure() {
    use wot_offline_server::selected_mode::{ConstructionInput, SelectedConstruction};
    let (mut mode, runtime) = inputs();
    mode["gravity"] = json!(10.);
    mode["chassis"]["stiffness0"] = json!(100.);
    mode["chassis"]["stiffness1"] = json!(0.);
    mode["chassis"]["damping"] = json!(3.);
    mode["chassis"]["stiffnessFactors"] = json!([1., 2., 3., 4., 5.]);
    mode["chassis"]["roadWheelPositions"] = json!([-2., -1., 0., 1., 2.]);
    mode["chassis"]["trackGaugeFactor"] = json!(0.8);
    mode["chassis"]["wheelPenetration"] = json!(0.04);
    mode["chassis"]["clearance"] = json!(0.3);
    mode["chassis"]["wheelRadius"] = json!(0.2);
    let input = ConstructionInput {
        dimensions: [4., 2.],
        vertical_offset: 0.25,
        load_weights: [1.; 5],
        core_motion: motion(true),
        motor_motion: motion(true),
        motor: motor(true),
        wheel_normalization_count: 0,
        wheel_record_history: true,
    };
    let build = |input| {
        SelectedConstruction::read(
            &mode,
            runtime.clone(),
            GroundOwner::native_initial(),
            [1.; 3],
            SceneGroundQueries,
            input,
        )
    };
    let result = build(input.clone()).unwrap();
    let selected_drive = result.drive_settings().unwrap();
    let parent = result.parent_settings(&mode).unwrap();
    assert_eq!(parent.core_mass, result.settings.core.mass);
    assert_eq!(parent.wheel_mass, result.settings.wheel.mass);
    assert_eq!(
        parent.helpers.full_mass,
        mode["fullMass"].as_f64().unwrap() as f32
    );
    assert_eq!(selected_drive.engine, result.settings.engine);
    assert_eq!(selected_drive.drive, result.settings.drive);
    assert_eq!(
        selected_drive.limits.vehicle_factors[1],
        mode["fullMass"].as_f64().unwrap() as f32
    );
    let centers = result
        .layout
        .world_centers(&result.bodies.core.frame)
        .unwrap();
    for (index, wheel) in result.wheels.iter().enumerate() {
        assert_eq!(wheel.frame.center, centers[index]);
        assert_eq!(wheel.inverse_mass, result.settings.wheel.inverse_mass);
        assert_eq!(wheel.linear_velocity, [0.; 3]);
    }
    assert_eq!(result.suspension.springs[4].factor, 5.);
    let mut geometry = mode.clone();
    geometry["chassis"]["wheelPenetration"] = json!(0.04);
    geometry["chassis"]["clearance"] = json!(0.3);
    geometry["chassis"]["wheelRadius"] = json!(0.2);
    let mounts = result
        .suspension
        .spring_mounts(
            &geometry,
            &result.layout,
            0.75,
            std::array::from_fn(|index| index as f32 * 0.1),
        )
        .unwrap();
    let phase = wot_offline_server::selected_mode::WheelPhaseSettings {
        reference_axis: 0.75,
        axis_factors: [0.2; 10],
        joint_offsets: std::array::from_fn(|wheel| wheel as f32 * 0.01),
        joint_report_groups: std::array::from_fn(|wheel| 20 + wheel),
        query_extension: 0.05,
        joint_limit_deadzone: 0.003,
    };
    let wheel_settings = result.wheel_settings(phase).unwrap();
    let dynamics_input = wot_offline_server::selected_mode::DynamicsInput {
        controller: wot_offline_server::drive_control::Controller {
            requested: 0,
            turn_time: 0.,
            planner: wot_offline_server::drive_control::State {
                gear: 0,
                throttle: 0.,
                sides: [wot_offline_server::drive_control::Side {
                    ratio: 0.,
                    torque_limit: 0.,
                    brake: 0.,
                    brake_flag: false,
                }; 2],
                brake_latched: [false; 2],
                release_timers: [0.; 2],
            },
        },
        motor_caches: wot_offline_server::motor_phase::Caches { soft: 0., hard: 0. },
        drive: wot_offline_server::selected_drive::Input {
            requested: 1,
            core_mode: 0,
            vehicle_state: 0,
            idle_only: false,
            bounds: [[-1., -0.5, -2.], [1., 0.5, 2.]],
            ground_factor: 1.,
            require_both_contacts: true,
            disabled_torque: [0.; 3],
        },
        parent: wot_offline_server::selected_parent::Input {
            flag_610: false,
            flag_730: false,
            idle_predicate: false,
            yaw_active: false,
            yaw: 0.,
            category_factors: [1.; 3],
        },
        helper_caches: [0.; 3],
        anchor_factor: 0.,
        contact_bits: [false; 2],
        additional_settings: wot_offline_server::additional_rows::Settings {
            collision_extend: phase.query_extension,
            stiffness0: 1.,
            stiffness1: 1.,
            damping: 1.,
            max_pitch: 0.1,
            max_roll: 0.,
            restitution: 0.8,
        },
        additional_eligibility: wot_offline_server::selected_additional::Eligibility {
            flag_b8: false,
            flag_38: false,
        },
        additional_caches: [0.; 16],
    };
    let composed = result
        .dynamics(&mode, phase, dynamics_input.clone())
        .unwrap();
    assert_eq!(composed.dynamics.motor_index(), 11);
    assert_eq!(composed.dynamics.parent.additional.helper_index(), 12);
    assert_eq!(composed.dynamics.drive.motor.motor, result.bodies.motor);
    assert_eq!(composed.helper_body.frame, result.bodies.core.frame);
    assert_eq!(
        composed.helper_body.inverse_mass,
        result.bodies.core.inverse_mass
    );
    assert_eq!(composed.helper_body.linear_velocity, [0.; 3]);
    assert_eq!(composed.helper_body.angular_velocity, [0.; 3]);
    assert_eq!(
        composed.wheels[9].spring.local_mount,
        wheel_settings[9].spring.local_mount
    );
    assert_eq!(
        composed.dynamics.parent.additional.mounts[9].local_mount,
        wheel_settings[9].spring.local_mount
    );
    let saved = result.bodies.clone();
    let mut inconsistent = dynamics_input.clone();
    inconsistent.additional_settings.collision_extend += 1.;
    assert!(matches!(
        result.dynamics(&mode, phase, inconsistent),
        Err(Error::Dynamics(_))
    ));
    let mut missing_normal = mode.clone();
    missing_normal["anchor"]
        .as_object_mut()
        .unwrap()
        .remove("anchorVelFactor");
    assert!(
        result
            .dynamics(&missing_normal, phase, dynamics_input)
            .is_err()
    );
    assert_eq!(result.bodies, saved);
    for (wheel, settings) in wheel_settings.iter().enumerate() {
        assert_eq!(settings.drive_control, wheel % 2);
        assert_eq!(settings.joint_report_group, 20 + wheel);
        assert_eq!(settings.joint_offset, wheel as f32 * 0.01);
        assert_eq!(settings.body_mass, result.settings.wheel.mass);
        assert_eq!(settings.spring.local_mount, result.layout.mounts[wheel]);
        assert_eq!(settings.spring.radius, 0.2);
        assert_eq!(
            settings.spring.rest_compression,
            result.suspension.rest_compressions[wheel / 2]
        );
    }
    let mut bad_phase = phase;
    bad_phase.joint_offsets[9] = f32::NAN;
    assert!(matches!(
        result.wheel_settings(bad_phase),
        Err(Error::WheelSettings(_))
    ));
    for (wheel, mount) in mounts.iter().enumerate() {
        assert_eq!(mount.local_mount, result.layout.mounts[wheel]);
        assert_eq!(mount.reference_axis, 0.75);
        assert_eq!(mount.axis_factor, wheel as f32 * 0.1);
        assert_eq!(
            mount.rest_compression,
            result.suspension.rest_compressions[wheel / 2]
        );
        assert_eq!(mount.spring.factor, (wheel / 2 + 1) as f32);
        assert_eq!(mount.penetration, 0.04);
        assert_eq!(mount.clearance, 0.3);
        assert_eq!(mount.radius, 0.2);
    }
    assert!(
        result
            .suspension
            .spring_mounts(&geometry, &result.layout, f32::NAN, [0.; 10])
            .is_err()
    );
    geometry["chassis"]
        .as_object_mut()
        .unwrap()
        .remove("wheelPenetration");
    assert!(
        result
            .suspension
            .spring_mounts(&geometry, &result.layout, 0., [0.; 10])
            .is_err()
    );
    let mut bad = input;
    bad.core_motion.center = [f32::MAX; 3];
    bad.core_motion.basis = [[f32::MAX; 3]; 3];
    assert!(build(bad).is_err());
    assert_eq!(result.wheels[9].frame.center, centers[9]);
    mode["chassis"]["wheelRadius"] = json!(999.);
    mode["chassis"]["clearance"] = json!(888.);
    let retained = result.wheel_settings(phase).unwrap();
    assert_eq!(retained[9].spring.radius, 0.2);
    assert_eq!(retained[9].spring.clearance, 0.3);
}

#[test]
fn placed_wheels_use_explicit_frame_without_replacing_motion_owners() {
    use wot_offline_server::{orientation::FrameState, wheel_layout::WheelLayout};
    let (mode, runtime) = inputs();
    let selected = SelectedMode::read(
        &mode,
        runtime,
        GroundOwner::native_initial(),
        [1.; 3],
        SceneGroundQueries,
    )
    .unwrap();
    let layout = WheelLayout {
        mounts: std::array::from_fn(|i| [i as f32, 2., 3.]),
    };
    let frame = FrameState {
        basis: [[0., 0., -1.], [0., 1., 0.], [1., 0., 0.]],
        center: [10., 20., 30.],
        local_inverse_inertia: selected.core.local_inverse_inertia,
        normalization_count: 0,
    };
    let motions = std::array::from_fn(|_| motion(true));
    let wheels = selected
        .construct_placed_wheels(&layout, &frame, motions)
        .unwrap();
    let core = selected
        .construct_core_and_motor(motion(true), motion(true), motor(true))
        .unwrap()
        .core;
    let initial = selected
        .construct_wheels_for_core(&layout, &core, 0, true)
        .unwrap();
    for (index, wheel) in initial.iter().enumerate() {
        assert_eq!(wheel.frame.center, [10., 10., 9. - index as f32]);
        assert_eq!(wheel.frame.basis, core.frame.basis);
        assert_eq!(wheel.linear_velocity, [0.; 3]);
        assert_eq!(wheel.angular_velocity, [0.; 3]);
        for entry in wheel.history().unwrap().entries() {
            assert_eq!(entry.center, wheel.frame.center);
            assert_eq!(entry.linear_velocity, [0.; 3]);
            assert_eq!(entry.angular_velocity, [0.; 3]);
        }
    }
    for (index, wheel) in wheels.iter().enumerate() {
        assert_eq!(wheel.frame.center, [13., 22., 30. - index as f32]);
        assert_eq!(wheel.frame.basis, motion(true).basis);
        assert_eq!(wheel.linear_velocity, motion(true).linear_velocity);
        assert_eq!(wheel.angular_velocity, motion(true).angular_velocity);
        assert_eq!(wheel.frame.normalization_count, 17);
        assert_eq!(
            wheel.history().unwrap().entries()[0].center,
            wheel.frame.center
        );
    }
    let mut bad = layout;
    bad.mounts[9][2] = f32::NAN;
    assert!(matches!(
        selected.construct_placed_wheels(&bad, &frame, std::array::from_fn(|_| motion(true))),
        Err(Error::WheelPlacement(_))
    ));
}

#[test]
fn combined_settings_and_suspension_use_one_mode_and_contain_setup_failure() {
    let (mut mode, runtime) = inputs();
    mode["gravity"] = json!(10.);
    mode["fullMass"] = json!(20.);
    mode["chassis"]["chassisMassFraction"] = json!(0.25);
    mode["chassis"]["stiffness0"] = json!(100.);
    mode["chassis"]["stiffness1"] = json!(0.);
    mode["chassis"]["damping"] = json!(3.);
    mode["chassis"]["stiffnessFactors"] = json!([1., 2., 3., 4., 5.]);
    let assemble = |value: &Value, weights| {
        SelectedMode::read_with_suspension(
            value,
            runtime.clone(),
            GroundOwner::native_initial(),
            [1.; 3],
            SceneGroundQueries,
            weights,
        )
    };
    let original = mode.clone();
    let (selected, suspension) = assemble(&mode, [1., 2., 3., 4., 5.]).unwrap();
    assert_eq!(selected.core.mass, 15.);
    assert_eq!(suspension.load_scale, 150.);
    for index in 0..5 {
        assert_eq!(suspension.springs[index].factor, (index + 1) as f32);
        let expected = suspension.springs[index]
            .static_compression(suspension.load_scale, suspension.load_shares[index])
            .unwrap();
        assert_eq!(
            suspension.rest_compressions[index].to_bits(),
            expected.to_bits()
        );
    }
    assert!(matches!(
        assemble(&mode, [0.; 5]),
        Err(Error::Suspension(_))
    ));
    mode["chassis"]["stiffnessFactors"][4] = json!(0.);
    assert!(matches!(
        assemble(&mode, [1.; 5]),
        Err(Error::Suspension(_))
    ));
    assert_eq!(original["chassis"]["stiffnessFactors"][4], json!(5.));
    // A failed later setup does not invalidate the previously returned owner.
    assert_eq!(suspension.springs[4].factor, 5.);
    assert_eq!(selected.core.mass, 15.);
}

#[test]
fn selected_body_creation_applies_mass_and_motor_reset_with_explicit_motion() {
    let (mode, runtime) = inputs();
    let selected = SelectedMode::read(
        &mode,
        runtime,
        GroundOwner::native_initial(),
        [1.; 3],
        SceneGroundQueries,
    )
    .unwrap();
    for enabled in [false, true] {
        for record in [false, true] {
            let initial = motor(enabled);
            let bodies = selected
                .construct_core_and_motor(motion(record), motion(record), initial.clone())
                .unwrap();
            assert_eq!(bodies.core.inverse_mass, selected.core.inverse_mass);
            assert_eq!(
                bodies.core.frame.local_inverse_inertia,
                selected.core.local_inverse_inertia
            );
            assert_eq!(bodies.core.frame.basis, motion(record).basis);
            assert_eq!(bodies.core.frame.center, motion(record).center);
            assert_eq!(bodies.core.linear_velocity, [1., 2., 3.]);
            assert_eq!(bodies.core.angular_velocity, [12., 0., 0.]);
            assert_eq!(bodies.core.frame.normalization_count, 17);
            assert_eq!(bodies.motor_body.inverse_mass, 1.);
            assert_eq!(bodies.motor_body.frame.center, motion(record).center);
            assert_eq!(bodies.motor_body.frame.basis, motion(record).basis);
            let speed = if enabled { [0.; 3] } else { [12., 0., 0.] };
            assert_eq!(bodies.motor_body.angular_velocity, speed);
            assert_eq!(bodies.motor_body.linear_velocity, [1., 2., 3.]);
            assert!(!bodies.motor.enabled);
            let mut expected = initial;
            expected.enabled = false;
            if enabled {
                expected.compensation = 0.;
            }
            assert_eq!(bodies.motor, expected);
            assert_eq!(bodies.core.last_dt(), None);
            assert_eq!(bodies.motor_body.last_dt(), None);
            assert_eq!(bodies.core.history().is_some(), record);
            assert_eq!(bodies.motor_body.history().is_some(), record);
            if record {
                for saved in bodies.motor_body.history().unwrap().entries() {
                    assert_eq!(saved.angular_velocity, speed);
                    assert_eq!(saved.center, motion(true).center);
                    assert_eq!(saved.linear_velocity, [1., 2., 3.]);
                }
            }
        }
    }
}

#[test]
fn selected_wheel_construction_uses_all_explicit_motions_and_contains_late_failure() {
    let (mode, runtime) = inputs();
    let selected = SelectedMode::read(
        &mode,
        runtime,
        GroundOwner::native_initial(),
        [1.; 3],
        SceneGroundQueries,
    )
    .unwrap();
    let seeds = std::array::from_fn(|index| {
        let mut seed = motion(index % 2 == 0);
        seed.center[0] += index as f32;
        seed.angular_velocity[0] += index as f32;
        seed
    });
    let wheels = selected.construct_wheels(seeds.clone()).unwrap();
    assert_eq!(wheels.len(), wot_offline_server::machine::WHEEL_COUNT);
    for (index, (wheel, seed)) in wheels.iter().zip(&seeds).enumerate() {
        assert_eq!(wheel.inverse_mass, selected.wheel.inverse_mass);
        assert_eq!(
            wheel.frame.local_inverse_inertia,
            selected.wheel.local_inverse_inertia
        );
        assert_eq!(wheel.frame.center, seed.center);
        assert_eq!(wheel.frame.basis, seed.basis);
        assert_eq!(wheel.linear_velocity, seed.linear_velocity);
        assert_eq!(wheel.angular_velocity, seed.angular_velocity);
        assert_eq!(wheel.frame.normalization_count, seed.normalization_count);
        assert_eq!(wheel.history().is_some(), index % 2 == 0);
        assert_eq!(wheel.last_dt(), None);
        if let Some(history) = wheel.history() {
            for snapshot in history.entries() {
                assert_eq!(snapshot.center, seed.center);
                assert_eq!(snapshot.angular_velocity, seed.angular_velocity);
            }
        }
    }
    let mut invalid = seeds.clone();
    invalid[9].center[0] = f32::INFINITY;
    assert!(matches!(
        selected.construct_wheels(invalid),
        Err(Error::WheelBody { wheel: 9, .. })
    ));
    assert_eq!(selected.construct_wheels(seeds).unwrap(), wheels);
}

#[test]
fn body_reconfiguration_rolls_back_late_motor_failure_then_preserves_motion_history() {
    let (mode, runtime) = inputs();
    let mut selected = SelectedMode::read(
        &mode,
        runtime.clone(),
        GroundOwner::native_initial(),
        [1.; 3],
        vec![42_u32],
    )
    .unwrap();
    let mut bodies = selected
        .construct_core_and_motor(motion(true), motion(true), motor(false))
        .unwrap();
    bodies.core.advance(0.01).unwrap();
    bodies.motor_body.advance(0.01).unwrap();
    bodies.core.buffers.force = [1., 2., 3.];
    bodies.motor_body.buffers.torque = [4., 5., 6.];
    bodies.motor.enabled = true;
    let before = bodies.clone();
    let old_engine = selected.engine.clone();
    let old_core = selected.core;
    let old_ground = selected.materials.ground;
    let mut changed = mode.clone();
    changed["fullMass"] = json!(mode["fullMass"].as_f64().unwrap() * 2.);
    // The scalar reader accepts zero; the later motor tensor inverse rejects it.
    changed["engine"]["engineInertia"] = json!(0.);
    assert!(matches!(
        selected.reconfigure_core_and_motor(&mut bodies, &changed, runtime.clone(), [2.; 3]),
        Err(Error::MotorBody(_))
    ));
    assert_eq!(bodies, before);
    assert_eq!(selected.engine, old_engine);
    assert_eq!(selected.core, old_core);
    assert_eq!(selected.materials.ground, old_ground);
    assert_eq!(selected.materials.runtime, runtime);
    assert_eq!(selected.materials.category_factors, [1.; 3]);
    assert_eq!(selected.materials.queries, vec![42]);

    changed["engine"]["engineInertia"] =
        json!(mode["engine"]["engineInertia"].as_f64().unwrap() * 2.);
    selected
        .reconfigure_core_and_motor(&mut bodies, &changed, runtime, [2.; 3])
        .unwrap();
    assert_eq!(selected.core.mass, old_core.mass * 2.);
    assert_eq!(bodies.core.inverse_mass, selected.core.inverse_mass);
    assert_eq!(
        bodies.core.frame.local_inverse_inertia,
        selected.core.local_inverse_inertia
    );
    let mut expected_core = before.core.clone();
    expected_core.inverse_mass = selected.core.inverse_mass;
    expected_core.frame.local_inverse_inertia = selected.core.local_inverse_inertia;
    assert_eq!(bodies.core, expected_core);
    let mut expected_motor_body = before.motor_body.clone();
    expected_motor_body.frame.local_inverse_inertia =
        wot_offline_server::orientation::scaling_inverse([selected.engine.scalars.inertia; 3])
            .unwrap();
    expected_motor_body
        .set_angular_velocity_with_history([0.; 3])
        .unwrap();
    assert_eq!(bodies.motor_body, expected_motor_body);
    assert!(!bodies.motor.enabled);
    assert_eq!(bodies.motor.compensation, 0.);
    assert_eq!(selected.materials.ground, old_ground);
    assert_eq!(selected.materials.queries, vec![42]);
    assert_eq!(selected.materials.category_factors, [2.; 3]);
}

#[test]
fn invalid_explicit_body_motion_is_rejected_without_changing_the_inputs() {
    let (mode, runtime) = inputs();
    let selected = SelectedMode::read(
        &mode,
        runtime,
        GroundOwner::native_initial(),
        [1.; 3],
        SceneGroundQueries,
    )
    .unwrap();
    let mut invalid = motion(true);
    invalid.center[0] = f32::INFINITY;
    assert!(matches!(
        selected.construct_core_and_motor(invalid.clone(), motion(true), motor(true)),
        Err(Error::CoreBody(_))
    ));
    assert!(matches!(
        selected.construct_core_and_motor(motion(true), invalid, motor(true)),
        Err(Error::MotorBody(_))
    ));
    let mut bodies = selected
        .construct_core_and_motor(motion(true), motion(true), motor(true))
        .unwrap();
    bodies.motor_body.frame.center[0] = f32::INFINITY;
    bodies.motor.enabled = true;
    bodies.motor.compensation = 9.;
    let before = bodies.clone();
    assert!(matches!(
        selected.apply_core_and_motor(&mut bodies),
        Err(Error::MotorBody(_))
    ));
    assert_eq!(bodies, before);
}

#[test]
fn rejected_mode_change_preserves_every_settings_owner() {
    let (mode, runtime) = inputs();
    let mut selected = SelectedMode::read(
        &mode,
        runtime.clone(),
        GroundOwner::native_initial(),
        [1., 2., 3.],
        vec![42_u32],
    )
    .unwrap();
    let engine = selected.engine.clone();
    let drive = selected.drive;
    let core = selected.core;
    let wheel = selected.wheel;
    let ground = selected.materials.ground;
    let mut changed = mode.clone();
    changed["engine"]["smplEnginePower"] = json!(123.);
    changed["chassis"]["grounds"]["0"]["firm"]
        .as_object_mut()
        .unwrap()
        .remove("sideFriction");
    assert!(matches!(
        selected.reconfigure(&changed, runtime.clone(), [4.; 3]),
        Err(Error::Materials(AssemblyError::Materials(_)))
    ));
    assert_eq!(selected.engine, engine);
    assert_eq!(selected.drive, drive);
    assert_eq!(selected.core, core);
    assert_eq!(selected.wheel, wheel);
    assert_eq!(selected.materials.runtime, runtime);
    assert_eq!(selected.materials.ground, ground);
    assert_eq!(selected.materials.category_factors, [1., 2., 3.]);
    assert_eq!(selected.materials.queries, vec![42]);

    changed["chassis"]["grounds"] = mode["chassis"]["grounds"].clone();
    selected.reconfigure(&changed, runtime, [4.; 3]).unwrap();
    assert_ne!(selected.engine, engine);
    assert_eq!(selected.materials.ground, ground);
    assert_eq!(selected.materials.queries, vec![42]);
    assert_eq!(selected.materials.category_factors, [4.; 3]);
}

#[test]
fn incomplete_mode_reports_the_failing_reader() {
    let (mode, runtime) = inputs();
    for (owner, key, reader) in [
        (Some("engine"), "engineLoses", "engine"),
        (Some("chassis"), "brake", "drive"),
        (None, "hullSize", "core"),
        (Some("chassis"), "wheelInertiaFactor", "wheels"),
        (Some("chassis"), "grounds", "materials"),
    ] {
        let mut missing = mode.clone();
        let target = match owner {
            Some(name) => &mut missing[name],
            None => &mut missing,
        };
        target.as_object_mut().unwrap().remove(key);
        let error = SelectedMode::read(
            &missing,
            runtime.clone(),
            GroundOwner::native_initial(),
            [1.; 3],
            SceneGroundQueries,
        )
        .unwrap_err();
        assert!(
            matches!(
                (reader, error),
                ("engine", Error::Engine(_))
                    | ("drive", Error::Drive(_))
                    | ("core", Error::Core(_))
                    | ("wheels", Error::Wheels(_))
                    | ("materials", Error::Materials(_))
            ),
            "{key}"
        );
    }
}

#[test]
fn loader_initial_runtime_does_not_supply_missing_effective_overrides() {
    let (mode, _) = inputs();
    let fixture: Value =
        serde_json::from_slice(include_bytes!("fixtures/physics-runtime-golden.json")).unwrap();
    let mut runtime = RuntimeParameters::read_initial(
        serde_json::to_vec(&fixture["initial"]).unwrap().as_slice(),
    )
    .unwrap();
    runtime
        .apply_overrides(&[Override::GroundMaterialGroups(vec![vec![105]])])
        .unwrap();
    let error = SelectedMode::read(
        &mode,
        runtime,
        GroundOwner::native_initial(),
        [1.; 3],
        SceneGroundQueries,
    )
    .unwrap_err();
    assert_eq!(
        error,
        Error::Materials(AssemblyError::Runtime(
            wot_offline_server::physics_runtime::Error::MissingWheelResistanceParameter
        ))
    );
}

#[test]
#[ignore = "requires WOT_0922_CORE_MASS_CORPUS and WOT_0922_ENGINE_RESET_CORPUS from the reviewed same-host D3DX audits"]
fn selected_body_construction_matches_native_corpora() {
    use wot_offline_server::orientation::Mat3;
    let (base, runtime) = inputs();
    let load = |key| -> Value {
        serde_json::from_reader(std::fs::File::open(std::env::var_os(key).expect(key)).unwrap())
            .unwrap()
    };
    let words = |value: &Value| -> Vec<u32> { serde_json::from_value(value.clone()).unwrap() };
    let bits =
        |matrix: Mat3| -> Vec<u32> { matrix.into_iter().flatten().map(f32::to_bits).collect() };
    for (key, format, is_core) in [
        (
            "WOT_0922_CORE_MASS_CORPUS",
            "wot-core-mass-reference-v1",
            true,
        ),
        (
            "WOT_0922_ENGINE_RESET_CORPUS",
            "wot-engine-reset-reference-v1",
            false,
        ),
    ] {
        let corpus = load(key);
        assert_eq!(corpus["format"], format);
        assert_eq!(corpus["profile"][0], "fpcw 639");
        assert_eq!(corpus["profile"][1], "mxcsr_control 8064");
        let cases = corpus["cases"].as_array().unwrap();
        assert!(!cases.is_empty());
        for (index, case) in cases.iter().enumerate() {
            let input = &case["input"];
            let mut mode = base.clone();
            let mut seed = motion(true);
            seed.basis = serde_json::from_value(input["basis"].clone()).unwrap();
            if is_core {
                mode["fullMass"] = input["full_mass"].clone();
                mode["hullInertiaFactors"] = input["inertia_factors"].clone();
                mode["hullSize"] = input["hull_size"].clone();
                mode["chassis"]["chassisMassFraction"] = input["chassis_mass_fraction"].clone();
            } else {
                mode["engine"]["engineInertia"] = input["inertia"].clone();
                seed.center = serde_json::from_value(input["center"].clone()).unwrap();
                seed.angular_velocity = serde_json::from_value(input["speed"].clone()).unwrap();
            }
            let selected = SelectedMode::read(
                &mode,
                runtime.clone(),
                GroundOwner::native_initial(),
                [1.; 3],
                SceneGroundQueries,
            )
            .unwrap();
            let bodies = selected
                .construct_core_and_motor(
                    seed.clone(),
                    seed,
                    motor(!is_core && input["enabled"].as_bool().unwrap()),
                )
                .unwrap();
            let body = if is_core {
                &bodies.core
            } else {
                &bodies.motor_body
            };
            let mass = if is_core { selected.core.mass } else { 1. };
            assert_eq!(
                vec![mass.to_bits(), body.inverse_mass.to_bits()],
                words(&case["mass_bits"]),
                "mass {key} {index}"
            );
            assert_eq!(
                bits(body.frame.local_inverse_inertia),
                words(&case["local_bits"]),
                "local {key} {index}"
            );
            assert_eq!(
                bits(body.frame.world_inverse_inertia().unwrap()),
                words(&case["world_bits"]),
                "world {key} {index}"
            );
            if !is_core {
                assert_eq!(bodies.motor.enabled, case["enabled"].as_bool().unwrap());
                assert_eq!(
                    bodies.motor.compensation.to_bits(),
                    case["compensation_bits"].as_u64().unwrap() as u32
                );
                assert_eq!(
                    body.angular_velocity.map(f32::to_bits).to_vec(),
                    words(&case["angular_bits"])
                );
                let history: Vec<u32> = body
                    .history()
                    .unwrap()
                    .entries()
                    .iter()
                    .flat_map(|entry| entry.angular_velocity.map(f32::to_bits))
                    .collect();
                assert_eq!(history, words(&case["history_bits"]), "history {index}");
            }
        }
        eprintln!(
            "Validated {} native cases through selected body construction: {key}",
            cases.len()
        );
    }
}
