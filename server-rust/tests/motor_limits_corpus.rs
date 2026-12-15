use serde::Deserialize;
use serde_json::{Value, json};
use wot_offline_server::motor_limits::{Input, Settings};

#[derive(Deserialize)]
struct Fields {
    #[serde(flatten)]
    settings: Settings,
    #[serde(flatten)]
    input: Input,
    gear_before: u32,
}
#[derive(Deserialize)]
struct Case {
    input: Fields,
    events: Vec<Value>,
}
#[derive(Deserialize)]
struct Corpus {
    format: String,
    cases: Vec<Case>,
}
fn check(bytes: &[u8]) {
    let corpus: Corpus = serde_json::from_slice(bytes).unwrap();
    assert_eq!(corpus.format, "wot-motor-limits-v1");
    for (index, case) in corpus.cases.into_iter().enumerate() {
        let c = case.input;
        let mut events = vec![
            json!(["refresh", u32::from(c.gear_before == 3)]),
            json!(["control", u32::from(c.input.additional)]),
            json!(["torque", c.input.gear]),
        ];
        for request in c.settings.requests(c.input).unwrap() {
            events.push(json!([
                "limit",
                request.target.to_bits(),
                u32::from(request.hard),
                request.extra_torque.to_bits()
            ]));
        }
        if !c.input.additional {
            events.push(json!(["minimum"]));
        }
        assert_eq!(events, case.events, "motor phase case {index}");
    }
}
#[test]
fn included_original_motor_limit_plans() {
    check(include_bytes!("fixtures/motor-limits-native.json"));
}
#[test]
#[ignore = "requires WOT_0922_MOTOR_LIMITS_CORPUS from audit_native_motor_limits_0922.py"]
fn full_original_motor_limit_plans() {
    check(&std::fs::read(std::env::var("WOT_0922_MOTOR_LIMITS_CORPUS").unwrap()).unwrap());
}
