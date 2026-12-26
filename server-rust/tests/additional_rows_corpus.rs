use serde_json::Value;
use wot_offline_server::{
    additional_rows::{self, Plane, Settings},
    body::lifecycle::RigidBody,
    orientation::FrameState,
    simulation::Constraint,
    solver::{passes::PassSettings, prepare::Correction},
    spring::Spring,
    suspension::SpringMount,
};

fn scalar(v: &Value, key: &str) -> f32 {
    v[key].as_f64().unwrap() as f32
}
fn check(corpus: Value, exact: bool) {
    assert_eq!(corpus["format"], "wot-additional-rows-v1");
    for (case_index, case) in corpus["cases"].as_array().unwrap().iter().enumerate() {
        let c = &case["input"];
        let s = &c["settings"];
        let m = &c["mount"];
        let cfg = Settings {
            collision_extend: scalar(s, "collision_extend"),
            stiffness0: scalar(s, "stiffness0"),
            stiffness1: scalar(s, "stiffness1"),
            damping: scalar(s, "damping"),
            max_pitch: scalar(s, "max_pitch"),
            max_roll: scalar(s, "max_roll"),
            restitution: scalar(s, "restitution"),
        };
        let frame = |basis| FrameState {
            basis,
            center: [0.; 3],
            local_inverse_inertia: [[1., 0., 0.], [0., 1., 0.], [0., 0., 1.]],
            normalization_count: 0,
        };
        let mut core = RigidBody::new(
            frame(serde_json::from_value(c["core_basis"].clone()).unwrap()),
            1.,
            [0.; 3],
            serde_json::from_value(c["angular_velocity"].clone()).unwrap(),
            false,
        )
        .unwrap();
        let mut helper = core.clone();
        helper.frame = frame(serde_json::from_value(c["helper_basis"].clone()).unwrap());
        let settings = PassSettings::from_owner(scalar(c, "dt"), 0, 2).unwrap();
        let angular = additional_rows::angular(
            12,
            &core,
            &helper,
            cfg,
            serde_json::from_value(c["caches"].clone()).unwrap(),
            settings,
        )
        .unwrap();
        let expected = case["angular"].as_array().unwrap();
        assert_eq!(angular.len(), expected.len(), "case {case_index}");
        let compare = |actual: f32, expected: u32, word: usize| {
            if exact {
                assert_eq!(actual.to_bits(), expected, "case {case_index} word {word}");
            } else {
                let b = f32::from_bits(expected);
                assert!(
                    (actual - b).abs() <= 1e-5 * (1. + actual.abs().max(b.abs())),
                    "case {case_index} word {word}: {actual} {b}"
                );
            }
        };
        let correction = |v: Correction| match v {
            Correction::None => (0, [0.; 3]),
            Correction::Position {
                factor,
                deadzone,
                error,
            } => (1, [factor, deadzone, error]),
        };
        for ((_, row), expected) in angular.into_iter().zip(expected) {
            let Constraint::MixedSurface(row) = row else {
                panic!()
            };
            for (word, value) in row.coefficients.into_iter().enumerate() {
                compare(value, expected[word].as_u64().unwrap() as u32, word);
            }
            for (word, value) in [
                (14, row.lower),
                (15, row.upper),
                (20, row.cached_impulse),
                (21, row.softness),
            ] {
                compare(value, expected[word].as_u64().unwrap() as u32, word);
            }
            let (kind, terms) = correction(row.correction);
            assert_eq!(expected[17].as_u64().unwrap(), kind);
            if kind != 0 {
                for (word, value) in [(18, terms[0]), (19, terms[1]), (16, terms[2])] {
                    compare(value, expected[word].as_u64().unwrap() as u32, word);
                }
            }
        }
        helper.frame.center = serde_json::from_value(c["anchor"].clone()).unwrap();
        // The native audit starts after the mount transform with an explicit
        // provider plane; local origin makes that transformed mount identical.
        let mount = SpringMount {
            local_mount: [0.; 3],
            reference_axis: 0.,
            axis_factor: 1.,
            penetration: scalar(m, "penetration"),
            clearance: scalar(m, "clearance"),
            radius: scalar(m, "radius"),
            rest_compression: scalar(m, "rest_compression"),
            spring: Spring {
                stiffness0: scalar(m, "stiffness0"),
                stiffness1: scalar(m, "stiffness1"),
                factor: scalar(m, "factor"),
            },
            damping: scalar(m, "damping"),
        };
        core.frame.center = [0.; 3];
        let plane = if c["plane"].is_null() {
            None
        } else {
            Some(Plane {
                point: serde_json::from_value(c["plane"]["point"].clone()).unwrap(),
                normal: serde_json::from_value(c["plane"]["normal"].clone()).unwrap(),
            })
        };
        let row = additional_rows::spring(
            12,
            &core,
            &helper,
            additional_rows::Wheel {
                center: serde_json::from_value(c["wheel_center"].clone()).unwrap(),
                mount,
                plane,
                cache: scalar(c, "spring_cache"),
            },
            cfg,
            settings,
        )
        .unwrap();
        let e = &case["spring"];
        for (word, value) in row
            .axis
            .into_iter()
            .enumerate()
            .chain(row.anchor.into_iter().enumerate().map(|(i, v)| (i + 4, v)))
            .chain([
                (14, row.lower),
                (15, row.upper),
                (20, row.cached_impulse),
                (21, row.softness),
            ])
        {
            compare(value, e[word].as_u64().unwrap() as u32, word);
        }
        let (kind, terms) = correction(row.correction);
        assert_eq!(e[17].as_u64().unwrap(), kind);
        compare(terms[0], e[18].as_u64().unwrap() as u32, 18);
        compare(terms[1], e[19].as_u64().unwrap() as u32, 19);
        compare(terms[2], case["spring_error"].as_u64().unwrap() as u32, 24);
    }
}

#[test]
fn included_additional_rows_match_native_geometry() {
    check(
        serde_json::from_slice(include_bytes!("fixtures/additional-rows-golden.json")).unwrap(),
        false,
    );
}
#[test]
#[ignore = "requires WOT_0922_ADDITIONAL_ROWS_CORPUS captured on this D3DX/CPU host"]
fn full_additional_rows_match_native_bits() {
    let path = std::env::var_os("WOT_0922_ADDITIONAL_ROWS_CORPUS").unwrap();
    check(
        serde_json::from_reader(std::fs::File::open(path).unwrap()).unwrap(),
        true,
    );
}
