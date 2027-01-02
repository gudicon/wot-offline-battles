use serde::Deserialize;
use wot_offline_server::{
    body::lifecycle::RigidBody,
    motor::{MotorMode, MotorState, PointCurve, SpeedLimit},
    orientation::FrameState,
    solver::{mixed::MixedSurfaceConstraint, passes::PassSettings, prepare::Correction},
};

#[derive(Deserialize)]
struct Input {
    power: f32,
    idle_speed: f32,
    speed: f32,
    power_factor: f32,
    points: Vec<[f32; 2]>,
    include_idle: bool,
    enabled: bool,
    throttle: f32,
    compensation: f32,
    include_compensation: bool,
    initial_torque: [f32; 3],
    basis: [[f32; 3]; 3],
    minimum_speed: f32,
    dt: f32,
    limit_target: f32,
    hard_limit: bool,
    limit_cache: f32,
    extra_torque: f32,
}
#[derive(Deserialize)]
struct Descriptor {
    coefficients_bits: [u32; 6],
    limits_bits: [u32; 2],
    correction: [u32; 3],
    cache_softness_bits: [u32; 2],
    error_bits: u32,
}
#[derive(Deserialize)]
struct Case {
    input: Input,
    cache_bits: [u32; 2],
    torque_bits: [u32; 3],
    minimum_row: Descriptor,
    limit_row: Option<Descriptor>,
}
#[derive(Deserialize)]
struct Corpus {
    format: String,
    curve_speed_minimum: f32,
    disabled_torque: [f32; 3],
    cases: Vec<Case>,
}

fn state() -> MotorState {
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
    }
}
fn body(basis: [[f32; 3]; 3]) -> RigidBody {
    RigidBody::new(
        FrameState {
            basis,
            center: [0.; 3],
            local_inverse_inertia: [[1., 0., 0.], [0., 1., 0.], [0., 0., 1.]],
            normalization_count: 100,
        },
        1.,
        [0.; 3],
        [0.; 3],
        true,
    )
    .unwrap()
}
fn check(bytes: &[u8]) {
    let corpus: Corpus = serde_json::from_slice(bytes).unwrap();
    assert_eq!(corpus.format, "wot-native-motor-v1");
    assert!(!corpus.cases.is_empty());
    for (index, case) in corpus.cases.iter().enumerate() {
        let c = &case.input;
        let mode = MotorMode {
            power: c.power,
            idle_speed: c.idle_speed,
            inertia: 1.,
            losses: PointCurve {
                points: c.points.clone(),
            },
            curve_speed_minimum: corpus.curve_speed_minimum,
        };
        let mut state = state();
        state.enabled = c.enabled;
        state.throttle = c.throttle;
        state.power_factor = c.power_factor;
        state.compensation = c.compensation;
        state.refresh(&mode, c.speed, c.include_idle).unwrap();
        assert_eq!(
            [state.total_torque.to_bits(), state.losses.to_bits()],
            case.cache_bits,
            "motor cache {index}"
        );
        let mut body = body(c.basis);
        body.buffers.torque = c.initial_torque;
        state
            .apply_torque(&mut body, c.include_compensation, corpus.disabled_torque)
            .unwrap();
        assert_eq!(
            body.buffers.torque.map(f32::to_bits),
            case.torque_bits,
            "motor torque {index}"
        );
        assert_eq!(body.buffers.force, [0.; 3]);
        let settings = PassSettings::from_owner(c.dt, 0, 2).unwrap();
        let minimum = MotorState::minimum_speed_row(0, c.minimum_speed, settings).unwrap();
        check_descriptor(&minimum, &case.minimum_row);
        let limit = state
            .speed_limit_row(
                0,
                SpeedLimit {
                    speed: c.speed,
                    target: c.limit_target,
                    hard: c.hard_limit,
                    extra_torque: c.extra_torque,
                    cached_impulse: c.limit_cache,
                },
                settings,
            )
            .unwrap();
        assert_eq!(
            limit.is_some(),
            case.limit_row.is_some(),
            "limiter eligibility {index}"
        );
        if let (Some(actual), Some(expected)) = (limit, case.limit_row.as_ref()) {
            check_descriptor(&actual, expected);
        }
    }
}

fn check_descriptor(row: &MixedSurfaceConstraint, expected: &Descriptor) {
    assert_eq!(
        row.coefficients.map(f32::to_bits),
        expected.coefficients_bits
    );
    assert_eq!(
        [row.lower.to_bits(), row.upper.to_bits()],
        expected.limits_bits
    );
    assert_eq!(
        [row.cached_impulse.to_bits(), row.softness.to_bits()],
        expected.cache_softness_bits
    );
    let Correction::Position {
        factor,
        deadzone,
        error,
    } = row.correction
    else {
        panic!("missing motor bias")
    };
    assert_eq!(
        [1, factor.to_bits(), deadzone.to_bits()],
        expected.correction
    );
    assert_eq!(error.to_bits(), expected.error_bits);
}

#[test]
fn included_motor_caches_and_torque_match_original_instructions() {
    check(include_bytes!("fixtures/motor-golden.json"));
}
#[test]
#[ignore = "requires WOT_0922_MOTOR_CORPUS from audit_native_motor_0922.py"]
fn full_motor_caches_and_torque_match_original_instructions() {
    check(&std::fs::read(std::env::var("WOT_0922_MOTOR_CORPUS").unwrap()).unwrap());
}

#[test]
fn motor_deceleration_compensation_stops_at_idle_and_brake_cache_blocks_it() {
    let mode = MotorMode {
        power: 4.,
        idle_speed: 10.,
        inertia: 2.,
        losses: PointCurve { points: vec![] },
        curve_speed_minimum: 1.,
    };
    let mut motor = state();
    let mut body = body([[1., 0., 0.], [0., 1., 0.], [0., 0., 1.]]);
    body.angular_velocity[0] = 10.1;
    body.buffers.torque[0] = -1.;
    motor.advance(&mode, &mut body, 0.2, 0.).unwrap();
    assert!(motor.compensation < 0.);
    assert!(motor.compensation > -1.1);
    assert_eq!(body.buffers.torque, [0.; 3]);
    body.buffers.torque[0] = -1.;
    motor.advance(&mode, &mut body, 0.2, 0.).unwrap();
    assert_eq!(motor.compensation, 0.);
    body.angular_velocity[0] = 11.;
    body.buffers.torque[0] = -1.;
    motor.advance(&mode, &mut body, 0.2, 1.).unwrap();
    assert_eq!(motor.compensation, 0.);
}

#[test]
fn motor_restart_resets_recorded_angular_motion_without_rewinding_pose() {
    let mut motor = state();
    let mut body = body([[1., 0., 0.], [0., 1., 0.], [0., 0., 1.]]);
    body.advance(0.01).unwrap();
    let saved = body.clone();
    motor.compensation = -3.;
    motor.set_speed(&mut body, 12.).unwrap();
    assert_eq!(body.angular_velocity, [12., 0., 0.]);
    assert_eq!(body.frame, saved.frame);
    assert_eq!(body.linear_velocity, saved.linear_velocity);
    assert_eq!(body.buffers, saved.buffers);
    assert_eq!(motor.compensation, 0.);
    if let Some(history) = body.history() {
        assert_eq!(history.next_slot(), saved.history().unwrap().next_slot());
        for (current, previous) in history
            .entries()
            .iter()
            .zip(saved.history().unwrap().entries())
        {
            assert_eq!(current.angular_velocity, [12., 0., 0.]);
            assert_eq!(current.basis, previous.basis);
            assert_eq!(current.center, previous.center);
            assert_eq!(current.linear_velocity, previous.linear_velocity);
        }
    }
    let saved_body = body.clone();
    let saved_motor = motor.clone();
    assert!(motor.set_speed(&mut body, f32::NAN).is_err());
    assert_eq!(body, saved_body);
    assert_eq!(motor, saved_motor);
}

#[test]
fn rejected_external_motor_step_preserves_history_and_compensation() {
    let mode = MotorMode {
        power: 4.,
        idle_speed: 10.,
        inertia: 2.,
        losses: PointCurve { points: vec![] },
        curve_speed_minimum: 1.,
    };
    let mut motor = state();
    let saved = motor.clone();
    for dt in [0., -1., f32::NAN, f32::INFINITY] {
        assert!(motor.accept_motion(&mode, 11., 10., dt, 0.).is_err());
        assert_eq!(motor, saved);
    }
}
