use wot_offline_server::{
    body::lifecycle::RigidBody,
    orientation::FrameState,
    simulation::{self, Constraint},
    solver::{
        Error,
        callbacks::ReportGroup,
        friction::{FrictionLink, SurfaceFrictionConstraint},
        passes::{PassSettings, TrackPhaseState},
        prepare::Correction,
        surface::SurfaceConstraint,
    },
};

fn body() -> RigidBody {
    let identity = [[1., 0., 0.], [0., 1., 0.], [0., 0., 1.]];
    RigidBody::new(
        FrameState {
            basis: identity,
            center: [0.; 3],
            local_inverse_inertia: identity,
            normalization_count: 100,
        },
        1.,
        [0.; 3],
        [0.; 3],
        true,
    )
    .unwrap()
}

fn support(body: &RigidBody, cache: f32) -> SurfaceConstraint {
    SurfaceConstraint {
        body: 0,
        axis: [0., -1., 0.],
        anchor: body.frame.center,
        // Deliberately invalid: the step must use selected solver timing.
        inverse_dt: f32::NAN,
        softness: 0.,
        cached_impulse: cache,
        correction: Correction::None,
        lower: 0.,
        upper: f32::MAX,
    }
}

#[test]
fn drive_coast_brake_and_contact_loss_use_current_motion_across_steps() {
    let mut bodies = [body()];
    let settings = PassSettings::from_owner(1. / 32., 1, 3).unwrap();
    let mut cache = 0.;
    // Explicit test forces and a supplied centered contact; not tank engine
    // coefficients or a substitute for terrain/contact production.
    for tick in 0..128 {
        bodies[0].buffers.clear_forces_and_main();
        let drive = match tick {
            0..32 => 2.,
            64..96 => -2.,
            _ => 0.,
        };
        bodies[0].buffers.force = [drive, -8., 0.];
        let constraints = [Constraint::Surface(support(&bodies[0], cache))];
        let report = simulation::advance(
            &mut bodies,
            &[settings.dt()],
            &constraints,
            settings,
            None,
            3,
        )
        .unwrap();
        cache = report.rows[0].impulse();
        assert_eq!(cache, 8.);
        assert_eq!(bodies[0].frame.center[1], 0.);
        assert_eq!(bodies[0].linear_velocity[1], 0.);
        if tick == 31 || tick == 63 {
            assert_eq!(bodies[0].linear_velocity[0], 2.);
        }
    }
    assert_eq!(bodies[0].frame.center, [4., 0., 0.]);
    assert_eq!(bodies[0].linear_velocity, [0.; 3]);
    bodies[0].buffers.clear_forces_and_main();
    bodies[0].buffers.force[1] = -8.;
    let report =
        simulation::advance(&mut bodies, &[settings.dt()], &[], settings, None, 0).unwrap();
    assert!(report.rows.is_empty());
    assert_eq!(bodies[0].linear_velocity[1], -0.25);
    assert_eq!(bodies[0].frame.center[1], -1. / 128.);
}

#[test]
fn preparation_seeding_and_friction_share_the_original_constraint_order() {
    let mut bodies = [body()];
    bodies[0].linear_velocity[0] = 1.;
    bodies[0].buffers.force[1] = -8.;
    let constraints = [
        Constraint::SurfaceFriction(SurfaceFrictionConstraint {
            body: 0,
            axis: [-1., 0., 0.],
            anchor: [0.; 3],
            inverse_dt: f32::NAN,
            link: FrictionLink {
                normal_constraint: 1,
                negative_coefficient: 1.,
                positive_coefficient: 1.,
            },
        }),
        Constraint::Surface(support(&bodies[0], 8.)),
    ];
    let settings = PassSettings::from_owner(1. / 32., 1, 3).unwrap();
    let report = simulation::advance(
        &mut bodies,
        &[settings.dt()],
        &constraints,
        settings,
        None,
        5,
    )
    .unwrap();
    assert_eq!(report.rows[1].impulse(), 8.);
    assert_eq!(report.rows[0].impulse(), -8.);
    assert_eq!(bodies[0].linear_velocity, [0.75, 0., 0.]);
}

#[test]
fn a_late_body_failure_rolls_back_earlier_motion_history_and_callbacks() {
    let mut bodies = [body(), body()];
    bodies[0].buffers.force[1] = -8.;
    bodies[1].linear_velocity[0] = 100_000.;
    let before = bodies.clone();
    let constraints = [Constraint::Surface(support(&bodies[0], 0.))];
    let mut phase = TrackPhaseState {
        groups: vec![ReportGroup {
            constraints: vec![0],
        }],
        chassis: vec![],
        report_sums: vec![123.],
        track_loads: vec![],
        anchors: vec![],
        gimlets: vec![],
        rails: vec![],
    };
    let before_phase = phase.clone();
    let settings = PassSettings::from_owner(1. / 32., 1, 3).unwrap();
    assert_eq!(
        simulation::advance(
            &mut bodies,
            &[settings.dt(); 2],
            &constraints,
            settings,
            Some(&mut phase),
            3,
        )
        .unwrap_err(),
        Error::NativeMotionLimit
    );
    assert_eq!(bodies, before);
    assert_eq!(phase, before_phase);
}

#[test]
fn body_timestep_and_solver_timestep_remain_distinct() {
    let mut bodies = [body()];
    bodies[0].buffers.force[0] = 2.;
    let settings = PassSettings::from_owner(0.00001, 0, 2).unwrap();
    simulation::advance(&mut bodies, &[0.00001], &[], settings, None, 0).unwrap();
    assert_eq!(bodies[0].last_dt(), Some(0.00001));
    assert_eq!(bodies[0].linear_velocity[0], 2. * 0.00001);
    let before = bodies.clone();
    assert_eq!(
        simulation::advance(&mut bodies, &[0.], &[], settings, None, 0,).unwrap_err(),
        Error::InvalidTimeStep
    );
    assert_eq!(bodies, before);
}

#[test]
fn split_contact_moves_pose_without_inventing_a_physical_launch_velocity() {
    let mut bodies = [body()];
    let mut contact = support(&bodies[0], 0.);
    contact.correction = Correction::Position {
        factor: 0.5,
        deadzone: 0.,
        error: 0.25,
    };
    let settings = PassSettings::from_owner(1. / 32., 1, 3).unwrap();
    simulation::advance(
        &mut bodies,
        &[settings.dt()],
        &[Constraint::SplitSurface(contact)],
        settings,
        None,
        6,
    )
    .unwrap();
    assert_eq!(bodies[0].frame.center, [0., 0.125, 0.]);
    assert_eq!(bodies[0].linear_velocity, [0.; 3]);
    simulation::advance(&mut bodies, &[settings.dt()], &[], settings, None, 0).unwrap();
    assert_eq!(bodies[0].frame.center, [0., 0.125, 0.]);
}

#[test]
fn preparation_and_budget_failures_preserve_warm_start_and_body_state() {
    let mut bodies = [body()];
    bodies[0].buffers.force[1] = -8.;
    let before = bodies.clone();
    let good = support(&bodies[0], 8.);
    let mut bad = good.clone();
    bad.body = 9;
    let settings = PassSettings::from_owner(1. / 32., 1, 3).unwrap();
    assert_eq!(
        simulation::advance(
            &mut bodies,
            &[settings.dt()],
            &[Constraint::Surface(good.clone()), Constraint::Surface(bad)],
            settings,
            None,
            6,
        )
        .unwrap_err(),
        Error::InvalidBody
    );
    assert_eq!(bodies, before);
    assert_eq!(
        simulation::advance(
            &mut bodies,
            &[settings.dt()],
            &[Constraint::Surface(good)],
            settings,
            None,
            2,
        )
        .unwrap_err(),
        Error::WorkBudgetExceeded
    );
    assert_eq!(bodies, before);
}
