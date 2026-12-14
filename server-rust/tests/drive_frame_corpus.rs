use serde::Deserialize;
use wot_offline_server::drive_frame;

#[derive(Deserialize)]
struct Motion {
    #[serde(flatten)]
    frame: drive_frame::Input,
    angular_velocity: [f32; 3],
    up: [f32; 3],
    linear_velocity: [f32; 3],
    forward: [f32; 3],
}
#[derive(Deserialize)]
struct Case {
    input: Motion,
    flags: [bool; 6],
}
#[derive(Deserialize)]
struct Corpus {
    format: String,
    cases: Vec<Case>,
}

fn check(corpus: Corpus) {
    assert_eq!(corpus.format, "wot-drive-frame-v1");
    assert!(!corpus.cases.is_empty());
    for (i, case) in corpus.cases.into_iter().enumerate() {
        let c = case.input;
        let f = c
            .frame
            .from_motion(c.angular_velocity, c.up, c.linear_velocity, c.forward)
            .unwrap();
        assert_eq!(
            [
                f.paired_mode,
                f.special_mode,
                f.turn_response,
                f.turning,
                f.moving,
                f.low_forward_speed
            ],
            case.flags,
            "native pre-step flags case {i}"
        );
    }
}

#[test]
fn included_flags_match_original_tank_and_chassis_instructions() {
    check(serde_json::from_slice(include_bytes!("fixtures/drive-frame-native.json")).unwrap());
}

#[test]
#[ignore = "requires WOT_0922_DRIVE_FRAME_CORPUS from audit_native_drive_frame_0922.py"]
fn pinned_flags_match_original_tank_and_chassis_instructions() {
    let path =
        std::env::var_os("WOT_0922_DRIVE_FRAME_CORPUS").expect("set WOT_0922_DRIVE_FRAME_CORPUS");
    check(serde_json::from_reader(std::fs::File::open(path).unwrap()).unwrap());
}
