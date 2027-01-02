use serde::Deserialize;
use wot_offline_server::{
    body::lifecycle::RigidBody,
    motor::MotorState,
    orientation::FrameState,
    simulation::Constraint,
    solver::passes::PassSettings,
    wheel_resistance::{Effect, Input, Settings},
};

#[derive(Deserialize)]
struct Fields {
    #[serde(flatten)]
    settings: Settings,
    #[serde(flatten)]
    wheel: Input,
    initial_torque: [f32; 3],
}
#[derive(Deserialize)]
struct Case {
    input: Fields,
    torque_bits: [u32; 3],
    bounds_bits: [u32; 2],
}
#[derive(Deserialize)]
struct Corpus {
    format: String,
    cases: Vec<Case>,
}
fn check(bytes: &[u8]) {
    let corpus: Corpus = serde_json::from_slice(bytes).unwrap();
    assert_eq!(corpus.format, "wot-wheel-resistance-v1");
    for (index, case) in corpus.cases.into_iter().enumerate() {
        let mut body = body();
        body.buffers.torque = case.input.initial_torque;
        let mut row =
            MotorState::minimum_speed_row(0, 0., PassSettings::from_owner(0.01, 1, 1).unwrap())
                .unwrap();
        row.lower = -7.;
        row.upper = 7.;
        row.cached_impulse = 3.;
        let mut lock_row = Constraint::MixedSurface(row);
        case.input
            .settings
            .evaluate(case.input.wheel)
            .unwrap()
            .apply(
                &mut body,
                case.input.wheel.has_lock_row.then_some(&mut lock_row),
            )
            .unwrap();
        let Constraint::MixedSurface(row) = lock_row else {
            unreachable!()
        };
        let bounds = [row.lower, row.upper];
        assert_eq!(row.cached_impulse, 3.);
        assert_eq!(
            body.buffers.torque.map(f32::to_bits),
            case.torque_bits,
            "torque {index}"
        );
        assert_eq!(bounds.map(f32::to_bits), case.bounds_bits, "bounds {index}");
    }
}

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
#[test]
fn included_native_wheel_resistance() {
    check(include_bytes!("fixtures/wheel-resistance-native.json"));
}
#[test]
#[ignore = "requires WOT_0922_WHEEL_RESISTANCE_CORPUS from audit_native_wheel_resistance_0922.py"]
fn full_native_wheel_resistance() {
    check(&std::fs::read(std::env::var("WOT_0922_WHEEL_RESISTANCE_CORPUS").unwrap()).unwrap());
}

#[test]
fn unavailable_contact_does_not_read_resources_and_bad_ramp_is_contained() {
    let corpus: Corpus =
        serde_json::from_slice(include_bytes!("fixtures/wheel-resistance-native.json")).unwrap();
    let Fields {
        mut settings,
        mut wheel,
        ..
    } = corpus.cases.into_iter().next().unwrap().input;
    wheel.contact = false;
    settings.rolling_friction = f32::NAN;
    assert_eq!(settings.evaluate(wheel).unwrap(), Effect::Inactive);
    wheel.contact = true;
    wheel.brake = 0.;
    assert_eq!(
        settings.evaluate(wheel),
        Err(wot_offline_server::solver::Error::NonFiniteInput)
    );
    settings.rolling_friction = 1.;
    wheel.core_up_y = 0.;
    settings.slope_threshold = 1.;
    settings.slope_factor = 2.;
    settings.slope_start = -1.;
    settings.slope_end = -1.;
    assert_eq!(
        settings.evaluate(wheel),
        Err(wot_offline_server::solver::Error::UndefinedResult)
    );
}

#[test]
fn resistance_changes_physical_spin_and_failed_application_preserves_body() {
    let mut body = body();
    body.angular_velocity = [2., 0., 0.];
    Settings {
        rolling_friction: 1.,
        mode_factor: 1.,
        slope_threshold: 0.,
        slope_start: 0.,
        slope_end: 1.,
        slope_factor: 1.,
    }
    .evaluate(Input {
        contact: true,
        core_up_y: 1.,
        ratio: 1.,
        brake: 0.,
        axis: [1., 0., 0.],
        contact_normal: [0., 1., 0.],
        angular_velocity: body.angular_velocity,
        normal_cache: 10.,
        ground_factor: 0.1,
        has_lock_row: false,
    })
    .unwrap()
    .apply(&mut body, None)
    .unwrap();
    body.advance(0.1).unwrap();
    assert!(body.angular_velocity[0] > 0. && body.angular_velocity[0] < 2.);
    let original = body.clone();
    assert!(Effect::Bounds([-1., 1.]).apply(&mut body, None).is_err());
    assert_eq!(body, original);
    assert!(
        Effect::Torque([f32::NAN, 0., 0.])
            .apply(&mut body, None)
            .is_err()
    );
    assert_eq!(body, original);
}
