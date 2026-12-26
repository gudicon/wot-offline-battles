use serde_json::Value;
use wot_offline_server::{material_settings::ContactKind, roller_friction::Settings};

fn check(corpus: Value) {
    assert_eq!(corpus["format"], "wot-roller-friction-v1");
    for (index, case) in corpus["acos_cases"].as_array().unwrap().iter().enumerate() {
        let input = f32::from_bits(case["input_bits"].as_u64().unwrap() as u32);
        let expected = f32::from_bits(case["result_bits"].as_u64().unwrap() as u32);
        let actual = f64::from(input).acos() as f32;
        // The installed SSE2 CRT and double-acos/narrowing differ by one ULP
        // on some inputs. Exact composite mode does not claim exact acos.
        assert!(
            actual.to_bits().abs_diff(expected.to_bits()) <= 1,
            "acos {index}: {input}"
        );
    }
    for (index, case) in corpus["cases"].as_array().unwrap().iter().enumerate() {
        let input = &case["input"];
        let s = &input["settings"];
        let field = |key: &str| s[key].as_f64().unwrap() as f32;
        let settings = Settings {
            gain_min: field("gain_min"),
            gain_max: field("gain_max"),
            angle_min_degrees: field("angle_min_degrees"),
            angle_max_degrees: field("angle_max_degrees"),
        };
        let contacts = input["contacts"]
            .as_array()
            .unwrap()
            .iter()
            .filter_map(|c| {
                if c.is_null() {
                    return None;
                }
                let kind = match c["kind"].as_u64().unwrap() {
                    1 => ContactKind::Terrain,
                    2 => ContactKind::StaticObject,
                    3 => ContactKind::DynamicObject,
                    _ => panic!(),
                };
                Some((
                    kind,
                    serde_json::from_value::<[f32; 3]>(c["normal"].clone()).unwrap(),
                ))
            });
        let actual = settings
            .scale(
                contacts,
                serde_json::from_value(input["core_up"].clone()).unwrap(),
            )
            .unwrap();
        let expected = f32::from_bits(case["result_bits"][0].as_u64().unwrap() as u32);
        assert_eq!(case["result_bits"][0], case["result_bits"][1]);
        if std::env::var_os("WOT_0922_ROLLER_EXACT").is_some() {
            assert_eq!(
                actual.to_bits(),
                expected.to_bits(),
                "case {index}: {actual} vs {expected}"
            );
        } else {
            assert!(
                (actual - expected).abs() <= 2e-6 * expected.abs().max(1.),
                "case {index}: {actual} vs {expected}"
            );
        }
    }
}

#[test]
fn installed_math_profile_contact_scale_corpus() {
    let corpus = if let Some(path) = std::env::var_os("WOT_0922_ROLLER_CORPUS") {
        std::fs::read(path).unwrap()
    } else {
        include_bytes!("fixtures/roller-friction-golden.json").to_vec()
    };
    check(serde_json::from_slice(&corpus).unwrap());
}
