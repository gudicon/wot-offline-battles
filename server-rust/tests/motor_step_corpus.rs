use serde::Deserialize;
use wot_offline_server::{
    body::lifecycle::RigidBody,
    motor::{MotorMode, MotorState, PointCurve},
    orientation::FrameState,
};

#[derive(Deserialize)]
struct Initial {
    basis: [[f32; 3]; 3],
    center: [f32; 3],
    local_inverse_inertia: [[f32; 3]; 3],
    inverse_mass: f32,
    linear_velocity: [f32; 3],
    angular_velocity: [f32; 3],
    normalization_count: u32,
    record_history: bool,
}
#[derive(Deserialize)]
struct Input {
    initial: Initial,
    buffers: [f32; 18],
    dt: f32,
    inertia: f32,
    idle_speed: f32,
    brake_cache: f32,
    previous_speed: f32,
}
#[derive(Deserialize)]
struct Case {
    input: Input,
    result_bits: Vec<u32>,
    motor_bits: [u32; 3],
    compensation_bits: u32,
    normalization_count: u32,
    next_slot: usize,
}
#[derive(Deserialize)]
struct Corpus {
    format: String,
    cases: Vec<Case>,
}

#[test]
#[ignore = "requires WOT_0922_MOTOR_STEP_CORPUS from same-host native/D3DX motor step audit"]
fn native_motor_body_steps_and_compensation_bits() {
    let corpus: Corpus = serde_json::from_slice(
        &std::fs::read(std::env::var("WOT_0922_MOTOR_STEP_CORPUS").unwrap()).unwrap(),
    )
    .unwrap();
    assert_eq!(corpus.format, "wot-native-motor-step-v1");
    assert!(!corpus.cases.is_empty());
    for (index, case) in corpus.cases.iter().enumerate() {
        let c = &case.input;
        let i = &c.initial;
        let mut body = RigidBody::new(
            FrameState {
                basis: i.basis,
                center: i.center,
                local_inverse_inertia: i.local_inverse_inertia,
                normalization_count: i.normalization_count,
            },
            i.inverse_mass,
            i.linear_velocity,
            i.angular_velocity,
            i.record_history,
        )
        .unwrap();
        body.buffers.force = c.buffers[0..3].try_into().unwrap();
        body.buffers.torque = c.buffers[3..6].try_into().unwrap();
        body.buffers.main.linear = c.buffers[6..9].try_into().unwrap();
        body.buffers.main.angular = c.buffers[9..12].try_into().unwrap();
        body.buffers.split.linear = c.buffers[12..15].try_into().unwrap();
        body.buffers.split.angular = c.buffers[15..18].try_into().unwrap();
        let mode = MotorMode {
            power: 1.,
            idle_speed: c.idle_speed,
            inertia: c.inertia,
            losses: PointCurve { points: vec![] },
            curve_speed_minimum: 1.,
        };
        let mut state = MotorState {
            enabled: true,
            throttle: 0.,
            power_factor: 1.,
            total_torque: 0.,
            losses: 0.,
            compensation: 0.,
            previous_speed: c.previous_speed,
            earlier_speed: 0.,
            previous_dt: 0.,
        };
        let mut externally_integrated = body.clone();
        let mut external_state = state.clone();
        let before = externally_integrated.angular_velocity[0];
        externally_integrated.advance(c.dt).unwrap();
        externally_integrated.buffers.clear_forces_and_main();
        external_state
            .accept_motion(
                &mode,
                before,
                externally_integrated.angular_velocity[0],
                c.dt,
                c.brake_cache,
            )
            .unwrap();
        state
            .advance(&mode, &mut body, c.dt, c.brake_cache)
            .unwrap();
        assert_eq!(externally_integrated, body, "external owner body {index}");
        assert_eq!(external_state, state, "external owner motor {index}");
        let actual: Vec<_> = body
            .frame
            .basis
            .into_iter()
            .flatten()
            .chain(body.frame.center)
            .chain(
                body.frame
                    .world_inverse_inertia()
                    .unwrap()
                    .into_iter()
                    .flatten(),
            )
            .chain(body.linear_velocity)
            .chain(body.angular_velocity)
            .chain(body.buffers.force)
            .chain(body.buffers.torque)
            .chain(body.buffers.main.linear)
            .chain(body.buffers.main.angular)
            .chain(body.buffers.split.linear)
            .chain(body.buffers.split.angular)
            .map(f32::to_bits)
            .collect();
        assert_eq!(actual, case.result_bits[..45], "motor body {index}");
        assert_eq!(
            [
                state.previous_speed.to_bits(),
                state.earlier_speed.to_bits(),
                state.previous_dt.to_bits()
            ],
            case.motor_bits,
            "motor history {index}"
        );
        assert_eq!(
            state.compensation.to_bits(),
            case.compensation_bits,
            "compensation {index}"
        );
        assert_eq!(body.frame.normalization_count, case.normalization_count);
        assert_eq!(body.history().unwrap().next_slot(), case.next_slot);
    }
}
