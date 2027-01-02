//! Parity with the working adapter's tank_collision.py.
use serde_json::Value;
use wot_offline_server::hull_contact::{Body, Shape, resolve};

fn numbers<const N: usize>(value: &Value) -> [f64; N] {
    std::array::from_fn(|i| value[i].as_f64().unwrap())
}

fn shape(value: &Value) -> Shape {
    let [half_width, half_length, lower, upper] = numbers(value);
    Shape {
        half_width,
        half_length,
        lower,
        upper,
    }
}

#[test]
fn shapes_and_reciprocal_responses_match_the_working_adapter() {
    let corpus: Value =
        serde_json::from_str(include_str!("fixtures/hull-contact-reference.json")).unwrap();
    for row in corpus["shapes"].as_array().unwrap() {
        let chassis = [numbers(&row["chassis"][0]), numbers(&row["chassis"][1])];
        let actual = Shape::from_boxes(
            chassis,
            row["hull_top"].as_f64().unwrap(),
            row["hull_mount_y"].as_f64().unwrap(),
        );
        assert_eq!(actual, shape(&row["shape"]));
    }
    let mut contacts = 0;
    for case in corpus["cases"].as_array().unwrap() {
        let bodies: [Body; 2] = std::array::from_fn(|i| {
            let row = &case["bodies"][i];
            Body {
                position: numbers(&row["position"]),
                yaw: row["yaw"].as_f64().unwrap(),
                velocity: numbers(&row["velocity"]),
                mass: row["mass"].as_f64().unwrap(),
                shape: shape(&row["shape"]),
            }
        });
        let actual = resolve(&bodies[0], &bodies[1]);
        contacts += usize::from(actual.is_some());
        for (response, expected) in actual
            .unwrap_or_default()
            .iter()
            .zip(case["responses"].as_array().unwrap())
        {
            for (actual, expected) in [
                (response.correction, numbers::<2>(&expected["correction"])),
                (
                    response.delta_velocity,
                    numbers::<2>(&expected["delta_velocity"]),
                ),
            ] {
                for axis in 0..2 {
                    assert!((actual[axis] - expected[axis]).abs() < 1e-9, "{case}");
                }
            }
        }
    }
    assert!((100..400).contains(&contacts), "{contacts}");
}

#[test]
fn an_unintegrated_hull_takes_no_share_and_two_of_them_have_no_response() {
    let hull = |z: f64, mass: f64| Body {
        position: [0., 0., z],
        yaw: 0.,
        velocity: [0., if z < 0. { 4. } else { 0. }],
        mass,
        shape: Shape {
            half_width: 1.,
            half_length: 2.,
            lower: 0.,
            upper: 2.,
        },
    };
    let [moving, fixed] = resolve(&hull(-1.9, 5000.), &hull(1.9, f64::INFINITY)).unwrap();
    assert_eq!(moving.delta_velocity, [0., -4.]);
    assert!(moving.correction[1] < -0.17);
    assert_eq!(fixed.delta_velocity.map(f64::abs), [0., 0.]);
    assert_eq!(fixed.correction.map(f64::abs), [0., 0.]);
    assert!(resolve(&hull(-1.9, f64::INFINITY), &hull(1.9, f64::INFINITY)).is_none());
}
