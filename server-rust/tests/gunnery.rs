//! Parity with the working adapter's Bot gun-laying laws.
use serde_json::Value;
use wot_offline_server::{
    geometry::Vec3,
    gunnery::{AimError, Arc, Bloom, Gunnery, Skill, bias_epoch, intercept},
};

fn corpus() -> Value {
    serde_json::from_str(include_str!("fixtures/gunnery-reference.json")).unwrap()
}

fn number(value: &Value) -> f64 {
    value.as_f64().unwrap()
}

fn numbers<const N: usize>(value: &Value) -> [f64; N] {
    std::array::from_fn(|i| number(&value[i]))
}

#[test]
fn intercepts_lead_moving_targets_or_report_no_solution() {
    let mut solved = 0;
    let corpus = corpus();
    for (case, arc, expected) in corpus["intercepts"]
        .as_array()
        .unwrap()
        .iter()
        .flat_map(|v| [(v, Arc::Low, &v["expected"]), (v, Arc::High, &v["high"])])
    {
        let point = |name: &str| Vec3(numbers(&case[name]));
        let actual = intercept(
            point("origin"),
            point("target"),
            point("velocity"),
            number(&case["speed"]),
            number(&case["gravity"]),
            arc,
        );
        assert_eq!(actual.is_none(), expected.is_null(), "{case}");
        if let Some((aim, pitch, seconds)) = actual {
            solved += 1;
            assert!((aim - Vec3(numbers(&expected[0]))).length() < 1e-9);
            assert!((pitch - number(&expected[1])).abs() < 1e-12);
            assert!((seconds - number(&expected[2])).abs() < 1e-12);
        }
    }
    assert!((60..160).contains(&solved), "{solved}");
}

#[test]
fn slew_limits_and_dispersion_follow_the_descriptor() {
    for gun in corpus()["guns"].as_array().unwrap() {
        let gunnery: Gunnery = serde_json::from_value(gun["definition"].clone()).unwrap();
        gunnery.validate().unwrap();
        let (mut angles, mut bloom) = ([0.; 2], Bloom::default());
        for step in gun["steps"].as_array().unwrap() {
            angles = gunnery.slew(angles, numbers(&step["wanted"]), 1. / 30.);
            bloom.advance(&gunnery, 1., 1. / 30., numbers(&step["rates"]));
            if let Some(round) = step["shot"].as_str() {
                bloom.shot(&gunnery, 1., round == "last");
            }
            for (actual, expected) in angles.iter().zip(numbers::<2>(&step["angles"])) {
                assert!((actual - expected).abs() < 1e-9, "{angles:?} {step}");
            }
            assert!((bloom.factor - number(&step["factor"])).abs() < 1e-9);
        }
    }
}

#[test]
fn only_a_gun_outside_its_arc_turns_the_hull() {
    let corpus = corpus();
    let mut gunnery: Gunnery =
        serde_json::from_value(corpus["guns"][0]["definition"].clone()).unwrap();
    let mut turns = 0;
    for case in corpus["hull_turns"].as_array().unwrap() {
        gunnery.yaw_limits = Some(numbers(&case["limits"]));
        let actual = gunnery.hull_turn(number(&case["wanted"]));
        assert_eq!(actual.is_none(), case["expected"].is_null(), "{case}");
        if let Some(turn) = actual {
            turns += 1;
            assert!((turn - number(&case["expected"])).abs() < 1e-12, "{case}");
        }
    }
    assert!((30..90).contains(&turns), "{turns}");
    gunnery.yaw_limits = None;
    assert_eq!(gunnery.hull_turn(3.), None);
}

#[test]
fn a_gunner_of_any_rating_reacts_lays_and_misses_like_the_adapter() {
    let corpus = corpus();
    for case in corpus["gunner"].as_array().unwrap() {
        let skill = Skill::of(number(&case["rating"]));
        assert_eq!(skill.lead_error, number(&case["lead_error"]));
        assert_eq!(skill.crew_level(), case["crew_level"]);
        assert_eq!(skill.chance(0.505), number(&case["human"]));
        let error = AimError {
            radius: number(&case["error"]["radius"]),
            azimuth: number(&case["error"]["azimuth"]),
            lead_scale: 1.,
        };
        let actual = skill.offset(
            &error,
            number(&case["dispersion"]),
            number(&case["distance"]),
        );
        for (actual, expected) in actual.iter().zip(numbers::<2>(&case["offset"])) {
            assert!((actual - expected).abs() < 1e-9);
        }
        let hold = &case["hold"];
        assert_eq!(bias_epoch(number(&hold[0])), case["epoch"]);
        assert_eq!(
            skill.may_fire(
                number(&hold[0]),
                number(&hold[1]),
                number(&hold[2]),
                hold[3] == true
            ),
            case["fires"] == true
        );
    }
}
