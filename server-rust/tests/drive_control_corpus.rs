use serde::Deserialize;
use serde_json::{Value, json};
use wot_offline_server::{
    drive_control::{Input, Mode, State},
    motor::{MotorMode, MotorState, PointCurve},
};

#[derive(Deserialize)]
struct Motor {
    enabled: bool,
    power_factor: f32,
    total_torque: f32,
    losses: f32,
}
#[derive(Deserialize)]
struct CaseInput {
    mode: Mode,
    state: State,
    input: Input,
    motor: Motor,
}
#[derive(Deserialize)]
struct Case {
    input: CaseInput,
    result: Value,
}
#[derive(Deserialize)]
struct Corpus {
    format: String,
    cases: Vec<Case>,
}

fn check(bytes: &[u8]) {
    let corpus: Corpus = serde_json::from_slice(bytes).unwrap();
    assert_eq!(corpus.format, "wot-drive-control-v1");
    let motor_mode = MotorMode {
        power: 1.,
        idle_speed: 10.,
        inertia: 1.,
        losses: PointCurve {
            points: vec![[-1000., 1.], [1000., 4.]],
        },
        curve_speed_minimum: 31.415928,
    };
    for (index, case) in corpus.cases.into_iter().enumerate() {
        let c = case.input;
        let mut state = c.state;
        let motor = MotorState {
            enabled: c.motor.enabled,
            power_factor: c.motor.power_factor,
            total_torque: c.motor.total_torque,
            losses: c.motor.losses,
            throttle: state.throttle,
            compensation: 0.,
            previous_speed: 0.,
            earlier_speed: 0.,
            previous_dt: 0.,
        };
        let action = state.advance(c.mode, &motor_mode, &motor, c.input).unwrap();
        let result = json!({"gear":state.gear,"throttle":state.throttle.to_bits(),
            "side_bits":state.sides.map(|s| [s.ratio.to_bits(),s.torque_limit.to_bits(),s.brake.to_bits()]),
            "brake_latched":state.brake_latched.map(u8::from),
            "release_timers":state.release_timers.map(f32::to_bits),"disabled":action.disable});
        assert_eq!(result, case.result, "native control plan {index}");
    }
}

#[test]
fn included_original_tank_control_plans() {
    check(include_bytes!("fixtures/drive-control-native.json"));
}

#[test]
#[ignore = "requires WOT_0922_DRIVE_CONTROL_CORPUS from audit_native_drive_control_0922.py"]
fn full_original_tank_control_plans() {
    check(&std::fs::read(std::env::var("WOT_0922_DRIVE_CONTROL_CORPUS").unwrap()).unwrap());
}

#[test]
fn motor_disable_and_failed_plan_publish_state_atomically() {
    use wot_offline_server::{body::lifecycle::RigidBody, orientation::FrameState};
    let corpus: Corpus =
        serde_json::from_slice(include_bytes!("fixtures/drive-control-native.json")).unwrap();
    let mut case = corpus
        .cases
        .into_iter()
        .find(|case| {
            case.input.input.requested == 1
                && case.input.input.core_mode == 0
                && !case.input.input.idle_only
        })
        .unwrap()
        .input;
    case.input.forward_speed = 0.;
    let mut state = case.state;
    let mode = MotorMode {
        power: 1.,
        idle_speed: 10.,
        inertia: 1.,
        losses: PointCurve {
            points: vec![[-1000., 1.], [1000., 4.]],
        },
        curve_speed_minimum: 31.415928,
    };
    let mut motor = MotorState {
        enabled: true,
        power_factor: 1.,
        total_torque: 0.,
        losses: 1.,
        throttle: state.throttle,
        compensation: 3.,
        previous_speed: 25.,
        earlier_speed: 24.,
        previous_dt: 0.01,
    };
    let identity = [[1., 0., 0.], [0., 1., 0.], [0., 0., 1.]];
    let mut body = RigidBody::new(
        FrameState {
            basis: identity,
            center: [0.; 3],
            local_inverse_inertia: identity,
            normalization_count: 100,
        },
        1.,
        [0.; 3],
        [30., 0., 0.],
        true,
    )
    .unwrap();
    let saved_state = state.clone();
    let saved_motor = motor.clone();
    let saved_body = body.clone();
    assert!(
        state
            .advance_motor(case.mode, &mode, &mut motor, &mut body, case.input)
            .is_err()
    );
    assert_eq!(state, saved_state);
    assert_eq!(motor, saved_motor);
    assert_eq!(body, saved_body);
    motor.total_torque = 10.;
    for side in &mut state.sides {
        side.brake_flag = true;
    }
    let action = state
        .advance_motor(case.mode, &mode, &mut motor, &mut body, case.input)
        .unwrap();
    assert!(action.disable);
    assert!(!motor.enabled);
    assert_eq!(motor.throttle, 0.);
    assert_eq!(motor.compensation, 0.);
    assert_eq!(body.angular_velocity, [0.; 3]);
    assert!(
        body.history()
            .unwrap()
            .entries()
            .iter()
            .all(|snapshot| snapshot.angular_velocity == [0.; 3])
    );
    assert!(
        state
            .sides
            .iter()
            .all(|side| side.brake == f32::MAX && side.ratio == 0.)
    );
    let mut controller = wot_offline_server::drive_control::Controller {
        planner: state,
        requested: 0,
        turn_time: 0.25,
    };
    controller
        .set_signals(1, 0, &mode, &mut motor, &mut body)
        .unwrap();
    assert_eq!(body.angular_velocity[0], 10.);
    assert!(
        !motor.enabled,
        "movement-signal restart does not enable a disabled engine"
    );
    body.angular_velocity[0] = 2.;
    motor.compensation = 2.;
    controller
        .set_signals(1, 0, &mode, &mut motor, &mut body)
        .unwrap();
    assert_eq!(
        body.angular_velocity[0], 2.,
        "held input must not repeatedly reset motor speed"
    );
    assert_eq!(motor.compensation, 2.);
}
