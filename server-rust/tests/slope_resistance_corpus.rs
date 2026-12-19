use serde::Deserialize;
use serde_json::{Value, json};
use wot_offline_server::{
    slope_resistance::{self, Input, Parameters},
    solver::passes::PassSettings,
};

#[derive(Deserialize)]
struct Wheel {
    mass: f32,
    center: [f32; 3],
    axis: [f32; 3],
    normal: [f32; 3],
    material: usize,
    contact: bool,
    normal_cache: f32,
}
#[derive(Deserialize)]
struct Fields {
    core_up_y: f32,
    velocity: [f32; 3],
    forward: [f32; 3],
    row_cache: f32,
    materials: Vec<[f32; 3]>,
    wheels: Vec<Wheel>,
}
#[derive(Deserialize)]
struct Output {
    center: [u32; 3],
    descriptor: Option<Value>,
    creations: usize,
    bounds: [u32; 2],
}
#[derive(Deserialize)]
struct Case {
    input: Fields,
    result: Output,
}
#[derive(Deserialize)]
struct Corpus {
    format: String,
    cases: Vec<Case>,
}
fn check(bytes: &[u8]) {
    let corpus: Corpus = serde_json::from_slice(bytes).unwrap();
    assert_eq!(corpus.format, "wot-slope-resistance-v1");
    for (index, case) in corpus.cases.into_iter().enumerate() {
        let c = case.input;
        let center = slope_resistance::wheel_center(
            &c.wheels
                .iter()
                .map(|w| (w.mass, w.center))
                .collect::<Vec<_>>(),
        )
        .unwrap();
        assert_eq!(
            center.map(f32::to_bits),
            case.result.center,
            "wheel COM {index}"
        );
        let mut row = None;
        for wheel in c.wheels {
            let [gain, up_y_limit, minimum_slope] = c.materials[wheel.material];
            if let Some(contribution) = (Parameters {
                gain,
                up_y_limit,
                minimum_slope,
            })
            .contribution(Input {
                contact: wheel.contact,
                core_up_y: c.core_up_y,
                core_velocity: c.velocity,
                core_forward: c.forward,
                wheel_axis: wheel.axis,
                contact_normal: wheel.normal,
                normal_cache: wheel.normal_cache,
            })
            .unwrap()
            {
                let row = row.get_or_insert_with(|| {
                    slope_resistance::row(
                        0,
                        c.forward,
                        center,
                        c.row_cache,
                        PassSettings::from_owner(0.01, 2, 8).unwrap(),
                    )
                    .unwrap()
                });
                [row.lower, row.upper] =
                    slope_resistance::add_bounds([row.lower, row.upper], contribution).unwrap();
            }
        }
        assert_eq!(usize::from(row.is_some()), case.result.creations);
        let actual = row.as_ref().map(|r| {
            json!({ "axis": r.axis.map(f32::to_bits),
            "anchor_a": r.anchor.map(f32::to_bits), "anchor_b": r.anchor.map(f32::to_bits),
            "cache": r.cached_impulse.to_bits(), "kind": 0, "error": 0,
            "softness": r.softness.to_bits(), "flags": 0, "core": r.body == 0, "other": 0 })
        });
        assert_eq!(actual, case.result.descriptor, "slope descriptor {index}");
        let bounds = row.map_or([0.; 2], |r| [r.lower, r.upper]);
        assert_eq!(
            bounds.map(f32::to_bits),
            case.result.bounds,
            "slope bounds {index}"
        );
    }
}
#[test]
fn included_original_slope_resistance() {
    check(include_bytes!("fixtures/slope-resistance-native.json"));
}
#[test]
#[ignore = "requires WOT_0922_SLOPE_RESISTANCE_CORPUS from audit_native_slope_resistance_0922.py"]
fn full_original_slope_resistance() {
    check(&std::fs::read(std::env::var("WOT_0922_SLOPE_RESISTANCE_CORPUS").unwrap()).unwrap());
}

#[test]
fn zero_total_wheel_mass_is_contained_and_com_is_not_the_core_center() {
    assert!(slope_resistance::wheel_center(&[(0., [1.; 3])]).is_err());
    assert_eq!(
        slope_resistance::wheel_center(&[(1., [0.; 3]), (3., [4.; 3])]).unwrap(),
        [3.; 3]
    );
}

#[test]
fn shared_forward_row_reduces_physical_speed_with_a_bounded_load() {
    use wot_offline_server::{
        body::lifecycle::RigidBody,
        orientation::FrameState,
        simulation::{self, Constraint},
    };
    let identity = [[1., 0., 0.], [0., 1., 0.], [0., 0., 1.]];
    let mut bodies = [RigidBody::new(
        FrameState {
            basis: identity,
            center: [0.; 3],
            local_inverse_inertia: identity,
            normalization_count: 100,
        },
        1.,
        [0., 0., 3.],
        [0.; 3],
        true,
    )
    .unwrap()];
    let settings = PassSettings::from_owner(0.01, 2, 8).unwrap();
    let input = Input {
        contact: true,
        core_up_y: 0.5,
        core_velocity: [0., 0., 3.],
        core_forward: [0., 0., 1.],
        wheel_axis: [1., 0., 0.],
        contact_normal: [0., 0.8, -0.6],
        normal_cache: 10.,
    };
    let contribution = Parameters {
        gain: 1.,
        up_y_limit: 0.9,
        minimum_slope: 0.1,
    }
    .contribution(input)
    .unwrap()
    .unwrap();
    let mut row = slope_resistance::row(0, input.core_forward, [0.; 3], 0.4, settings).unwrap();
    [row.lower, row.upper] =
        slope_resistance::add_bounds([row.lower, row.upper], contribution).unwrap();
    let report = simulation::advance(
        &mut bodies,
        &[0.01],
        &[Constraint::Surface(row)],
        settings,
        None,
        1000,
    )
    .unwrap();
    assert!((bodies[0].linear_velocity[2] - 2.94).abs() < 1e-5);
    assert!(report.rows[0].impulse().abs() <= 6.);
    assert_eq!(bodies[0].angular_velocity, [0.; 3]);
}
