//! Original Engine mode application composed with the system-D3DX profile.
use serde::Deserialize;
use std::fs::File;
use wot_offline_server::{
    body::lifecycle::RigidBody,
    motor::{MotorMode, MotorState, PointCurve},
    orientation::{FrameState, Mat3},
};

#[derive(Deserialize)]
struct Input {
    enabled: bool,
    inertia: f32,
    speed: [f32; 3],
    basis: Mat3,
    center: [f32; 3],
}
#[derive(Deserialize)]
struct Case {
    input: Input,
    enabled: bool,
    mass_bits: [u32; 2],
    compensation_bits: u32,
    local_bits: [u32; 9],
    world_bits: [u32; 9],
    angular_bits: [u32; 3],
    history_bits: [u32; 9],
}
#[derive(Deserialize)]
struct References {
    format: String,
    profile: Vec<String>,
    cases: Vec<Case>,
}

fn bits(matrix: Mat3) -> Vec<u32> {
    matrix.into_iter().flatten().map(f32::to_bits).collect()
}

#[test]
#[ignore = "requires WOT_0922_ENGINE_RESET_CORPUS generated with the reviewed x86 system-D3DX helper"]
fn original_engine_mode_application_bits() {
    let path =
        std::env::var_os("WOT_0922_ENGINE_RESET_CORPUS").expect("set WOT_0922_ENGINE_RESET_CORPUS");
    let refs: References = serde_json::from_reader(File::open(path).unwrap()).unwrap();
    assert_eq!(refs.format, "wot-engine-reset-reference-v1");
    assert_eq!(refs.profile[0], "fpcw 639");
    assert_eq!(refs.profile[1], "mxcsr_control 8064");
    assert!(!refs.cases.is_empty());
    for (i, case) in refs.cases.iter().enumerate() {
        let input = &case.input;
        let frame = FrameState {
            basis: input.basis,
            center: input.center,
            local_inverse_inertia: [[3., 1., 2.], [1., 4., 5.], [2., 5., 6.]],
            normalization_count: 0,
        };
        let mut body = RigidBody::new(frame, 9., [0.; 3], input.speed, true).unwrap();
        let mode = MotorMode {
            power: 1.,
            idle_speed: 1.,
            inertia: input.inertia,
            losses: PointCurve { points: vec![] },
            curve_speed_minimum: 1.,
        };
        let mut motor = MotorState {
            enabled: input.enabled,
            throttle: 0.,
            power_factor: 1.,
            total_torque: 0.,
            losses: 0.,
            compensation: 0.25,
            previous_speed: 0.,
            earlier_speed: 0.,
            previous_dt: 0.,
        };
        motor.apply_mode(&mode, &mut body).unwrap();
        assert_eq!(motor.enabled, case.enabled, "enabled {i}");
        assert_eq!(case.mass_bits[0], 1_f32.to_bits(), "mass {i}");
        assert_eq!(
            body.inverse_mass.to_bits(),
            case.mass_bits[1],
            "inverse mass {i}"
        );
        assert_eq!(
            motor.compensation.to_bits(),
            case.compensation_bits,
            "compensation {i}"
        );
        assert_eq!(
            bits(body.frame.local_inverse_inertia),
            case.local_bits,
            "local {i}"
        );
        assert_eq!(
            bits(body.frame.world_inverse_inertia().unwrap()),
            case.world_bits,
            "world {i}"
        );
        assert_eq!(
            body.angular_velocity.map(f32::to_bits),
            case.angular_bits,
            "speed {i}"
        );
        let history: Vec<u32> = body
            .history()
            .unwrap()
            .entries()
            .iter()
            .flat_map(|entry| entry.angular_velocity.map(f32::to_bits))
            .collect();
        assert_eq!(history, case.history_bits, "history {i}");
    }
    eprintln!(
        "Validated {} original Engine mode applications",
        refs.cases.len()
    );
}

#[test]
fn mode_application_stops_the_motor_and_rejected_inertia_publishes_nothing() {
    let frame = FrameState {
        basis: [[1., 0., 0.], [0., 1., 0.], [0., 0., 1.]],
        center: [0.; 3],
        local_inverse_inertia: [[3., 0., 0.], [0., 4., 0.], [0., 0., 5.]],
        normalization_count: 0,
    };
    let mut body = RigidBody::new(frame, 9., [0.; 3], [120., 0., 0.], true).unwrap();
    let mut mode = MotorMode {
        power: 1.,
        idle_speed: 1.,
        inertia: 0.,
        losses: PointCurve { points: vec![] },
        curve_speed_minimum: 1.,
    };
    let mut motor = MotorState {
        enabled: true,
        throttle: 0.5,
        power_factor: 1.,
        total_torque: 0.,
        losses: 0.,
        compensation: 0.25,
        previous_speed: 0.,
        earlier_speed: 0.,
        previous_dt: 0.,
    };
    let (before_motor, before_body) = (motor.clone(), body.clone());
    assert!(motor.apply_mode(&mode, &mut body).is_err());
    assert_eq!((&motor, &body), (&before_motor, &before_body));

    mode.inertia = 0.5;
    motor.apply_mode(&mode, &mut body).unwrap();
    assert!(!motor.enabled);
    assert_eq!(motor.compensation, 0.);
    assert_eq!(motor.throttle, 0.5);
    assert_eq!(body.angular_velocity, [0.; 3]);
    assert_eq!(body.inverse_mass, 1.);
    let inertia = body.frame.local_inverse_inertia;
    for (row, values) in inertia.iter().enumerate() {
        for (column, value) in values.iter().enumerate() {
            let expected = if row == column { 2. } else { 0. };
            assert!((value - expected).abs() < 1e-6);
        }
    }
    // A disabled motor keeps its body speed: 0xf560d0 runs only when enabled.
    body.set_angular_velocity_with_history([7., 0., 0.])
        .unwrap();
    motor.apply_mode(&mode, &mut body).unwrap();
    assert_eq!(body.angular_velocity, [7., 0., 0.]);
}
