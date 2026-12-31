//! Explicit controlled scenario state; not an observed/resumed native vehicle.
use wot_offline_server::{
    chassis::NormalPolicy,
    drive_control, machine,
    physics_runtime::DynamicsGlobals,
    selected_machine::{Input, WorldSettings},
    selected_mode::{DynamicsInput, WheelPhaseSettings},
};

pub fn scripted_input(globals: DynamicsGlobals, bounds: [[f32; 3]; 2]) -> Input {
    Input {
        wheel_phase: WheelPhaseSettings {
            joint_report_groups: std::array::from_fn(|i| 10 + i),
            joint_limit_deadzone: globals.joint_limit_deadzone,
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
            motor_caches: wot_offline_server::motor_phase::Caches { soft: 0., hard: 0. },
            drive: wot_offline_server::selected_drive::Input {
                requested: 1,
                cruise: 0,
                core_mode: 0,
                vehicle_state: 0,
                idle_only: false,
                bounds,
                ground_factor: 1.,
                require_both_contacts: true,
                disabled_torque: [0.; 3],
            },
            parent: wot_offline_server::selected_parent::Input {
                flag_610: false,
                flag_730: false,
                idle_predicate: false,
                aiming: wot_offline_server::hull_aiming::Input {
                    pitch_active: false,
                    yaw_active: false,
                    correction_enabled: false,
                    target: [[1., 0., 0.], [0., 1., 0.], [0., 0., 1.]],
                },
                category_factors: [1.; 3],
                hydro: wot_offline_server::hydro_resistance::Parameters {
                    linear: 0.,
                    angular: 0.,
                },
            },
            helper_caches: [0.; 3],
            aiming_state: wot_offline_server::hull_aiming::State::native_initial(),
            anchor_factor: 0.,
            contact_bits: [false; 2],
            additional_eligibility: wot_offline_server::selected_additional::Eligibility {
                flag_b8: false,
                flag_38: false,
            },
            additional_caches: [0.; 16],
        },
        chassis_runtime: globals.chassis,
        contact_report_groups: std::array::from_fn(|i| i),
        report_group_count: 20,
        wheel_memory: [machine::WheelMemory {
            contact: None,
            last_contact_kind: None,
            contact_caches: wot_offline_server::chassis::ContactCaches {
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
        squared_alignment_threshold: globals.squared_alignment_threshold,
        static_normal_policy: NormalPolicy::CoreUp,
        force_wheel_lock: globals.force_wheel_lock,
        world: WorldSettings::native_creation(),
    }
}
