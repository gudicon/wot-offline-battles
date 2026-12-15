use wot_offline_server::{
    body::lifecycle::RigidBody,
    motor::{MotorMode, MotorState, PointCurve},
    motor_limits,
    motor_phase::{Caches, Preparation, State},
    orientation::FrameState,
    simulation::{self, Constraint},
    solver::passes::PassSettings,
};

fn fixture() -> (State, RigidBody, MotorMode, Preparation, PassSettings) {
    let identity = [[1., 0., 0.], [0., 1., 0.], [0., 0., 1.]];
    let body = RigidBody::new(
        FrameState {
            basis: identity,
            center: [0.; 3],
            local_inverse_inertia: identity,
            normalization_count: 100,
        },
        1.,
        [0.; 3],
        [100., 0., 0.],
        true,
    )
    .unwrap();
    let mode = MotorMode {
        power: 1200.,
        idle_speed: 10.,
        inertia: 1.,
        losses: PointCurve {
            points: vec![[0., 2.]],
        },
        curve_speed_minimum: 1.,
    };
    let state = State::new(
        MotorState {
            enabled: true,
            throttle: 1.,
            power_factor: 1.,
            total_torque: 0.,
            losses: 0.,
            compensation: 3.,
            previous_speed: 0.,
            earlier_speed: 0.,
            previous_dt: 0.,
        },
        Caches {
            soft: 0.25,
            hard: -0.5,
        },
    );
    let preparation = Preparation {
        body: 0,
        limits: motor_limits::Settings {
            engine_targets: [80.; 3],
            speed_limits: [10., 5., 4.],
            hard_multiplier: 1.2,
            overspeed_gain: 1.,
            vehicle_factors: [1.; 2],
            chassis_factors: [1.; 3],
            engine_field_28: 1.,
        },
        input: motor_limits::Input {
            additional: false,
            gear: 1,
            effective_signals: 0,
            requested_forward: false,
            requested_backward: false,
            linear_velocity: [0.; 3],
            forward: [0., 0., 1.],
        },
        minimum_speed: 0.,
        disabled_torque: [0.; 3],
    };
    (
        state,
        body,
        mode,
        preparation,
        PassSettings::from_owner(0.01, 2, 8).unwrap(),
    )
}

#[test]
fn prefix_rows_caches_and_motion_tail_have_one_owner() {
    let (mut state, mut body, mode, preparation, settings) = fixture();
    // Native prefix uses the OLD gear, before the control planner changes it.
    state.begin(&mode, &body, 3).unwrap();
    assert_eq!(state.motor.total_torque, 122.);
    let mut constraints = vec![Constraint::MixedSurface(
        MotorState::minimum_speed_row(0, 0., settings).unwrap(),
    )];
    state
        .produce(&mut body, preparation, settings, &mut constraints)
        .unwrap();
    assert_eq!(constraints.len(), 4); // Prefix row, soft, hard, then minimum.
    assert_eq!(body.buffers.torque, [123., 0., 0.]);
    let pending = state.clone();
    let pending_body = body.clone();
    let (_, _, _, retry, _) = fixture();
    assert!(
        state
            .produce(&mut body, retry, settings, &mut constraints)
            .is_err()
    );
    assert_eq!(body, pending_body);
    assert_eq!(state, pending);
    let mut bodies = vec![body];
    let report = simulation::advance(
        &mut bodies,
        &[settings.dt()],
        &constraints,
        settings,
        None,
        10000,
    )
    .unwrap();
    let history_slot = bodies[0].history().unwrap().next_slot();
    assert_eq!(history_slot, 1);
    assert!(report.rows[2].impulse() != 0.);
    let mut broken = report.clone();
    broken.rows.truncate(2);
    let integrated = bodies[0].clone();
    assert!(state.accept(&mut bodies[0], &broken).is_err());
    assert_eq!(state, pending);
    assert_eq!(bodies[0], integrated);
    state.accept(&mut bodies[0], &report).unwrap();
    assert_eq!(state.caches.soft, report.rows[1].impulse());
    assert_eq!(state.caches.hard, report.rows[2].impulse());
    assert_eq!(state.motor.compensation, 0.);
    assert_eq!(state.motor.previous_speed, 100.);
    assert_eq!(bodies[0].buffers, Default::default());
    assert_eq!(bodies[0].history().unwrap().next_slot(), history_slot);
    let accepted = state.clone();
    let accepted_body = bodies[0].clone();
    assert!(state.accept(&mut bodies[0], &report).is_err());
    assert_eq!(state, accepted);
    assert_eq!(bodies[0], accepted_body);
}

#[test]
fn failed_limit_selection_publishes_neither_torque_nor_rows() {
    let (mut state, mut body, mode, mut preparation, settings) = fixture();
    state.begin(&mode, &body, 0).unwrap();
    preparation.limits.speed_limits[0] = 0.;
    preparation.input.effective_signals = 1;
    let before = state.clone();
    let original = body.clone();
    let mut constraints = vec![];
    assert!(
        state
            .produce(&mut body, preparation, settings, &mut constraints)
            .is_err()
    );
    assert_eq!(state, before);
    assert_eq!(body, original);
    assert!(constraints.is_empty());
}

#[test]
fn additional_preparation_skips_limit_resources_and_gear_zero_skips_compensation() {
    let (mut state, mut body, mode, mut preparation, settings) = fixture();
    state.begin(&mode, &body, 0).unwrap();
    preparation.input.additional = true;
    preparation.input.gear = 0;
    preparation.limits.engine_targets = [f32::NAN; 3];
    preparation.minimum_speed = f32::NAN;
    let mut constraints = vec![];
    state
        .produce(&mut body, preparation, settings, &mut constraints)
        .unwrap();
    assert!(constraints.is_empty());
    assert_eq!(body.buffers.torque, [12., 0., 0.]);
    let mut bodies = vec![body];
    // This test explicitly chooses motor integration. Native additional-pass
    // eligibility is a separate caller contract, not inferred by State.
    let report = simulation::advance(
        &mut bodies,
        &[settings.dt()],
        &constraints,
        settings,
        None,
        1000,
    )
    .unwrap();
    state.accept(&mut bodies[0], &report).unwrap();
    assert_eq!(
        state.caches,
        Caches {
            soft: 0.25,
            hard: -0.5
        }
    );
    assert_eq!(bodies[0].history().unwrap().next_slot(), 1);
    assert_eq!(bodies[0].buffers, Default::default());
}
