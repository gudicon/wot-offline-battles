//! Output selection follows the configured native core/helper boundary.
use super::*;

fn definition() -> Definition {
    Definition::read(include_bytes!("../tests/fixtures/controlled-ms1-profile.json").as_slice())
        .unwrap()
}

#[test]
fn gun_configuration_requires_current_selection_and_cannot_refill_a_generation() {
    let template = definition().build().unwrap();
    let selection = template.selection.clone();
    let mut session = template.start(7, 3);
    let gun = crate::gun::Definition {
        shells: vec![crate::gun::Shell {
            id: 101,
            ammunition: 2,
            speed: 100.,
            gravity: 9.81,
            max_distance: 50.,
            impact: crate::armor::Shell {
                kind: crate::armor::Kind::ArmorPiercing,
                caliber: 37.,
                damage: 30.,
                devices: 20.,
                piercing: [46., 39.],
                explosion: None,
                stun: None,
                device_chance: 0.,
            },
        }],
        selected: 0,
        clip_size: 1,
        reload_us: 1000000,
        clip_reload_us: 0,
        burst: crate::gun::Burst {
            count: 1,
            interval_us: 0,
        },
    };
    assert_eq!(
        session.configure_gun(8, 3, &selection, &gun),
        Err("tank_not_owned")
    );
    assert_eq!(
        session.configure_gun(7, 2, &selection, &gun),
        Err("stale_tank_generation")
    );
    let mut other = selection.clone();
    other.turrets[0].gun.push_str("-other");
    assert_eq!(
        session.configure_gun(7, 3, &other, &gun),
        Err("gun_selection_mismatch")
    );
    let mut invalid = gun.clone();
    invalid.clip_size = 0;
    assert_eq!(
        session.configure_gun(7, 3, &selection, &invalid),
        Err("invalid_gun_definition")
    );
    assert!(session.snapshot()["gun_state"].is_null());
    session.configure_gun(7, 3, &selection, &gun).unwrap();
    let state = session.snapshot()["gun_state"].clone();
    assert_eq!(
        session.configure_gun(7, 3, &selection, &gun),
        Err("gun_already_configured")
    );
    assert_eq!(session.snapshot()["gun_state"], state);
}

#[test]
fn measured_gun_angles_have_independent_sequence_and_transactional_rejection() {
    let template = definition().build().unwrap();
    let mut session = template.start(7, 3);
    assert!(session.snapshot()["gun_angles"].is_null());
    assert_eq!(session.aim(8, 3, 1, [0.2, -0.1]), Err("tank_not_owned"));
    assert_eq!(
        session.aim(7, 2, 1, [0.2, -0.1]),
        Err("stale_tank_generation")
    );
    assert_eq!(session.aim(7, 3, 0, [0.2, -0.1]), Err("stale_tank_aim"));
    session.aim(7, 3, 1, [0.2, -0.1]).unwrap();
    for invalid in [[f64::NAN, 0.], [0., f64::INFINITY]] {
        assert_eq!(session.aim(7, 3, 2, invalid), Err("invalid_tank_aim"));
    }
    assert_eq!(session.snapshot()["gun_angles"], json!([0.2, -0.1]));
    session.input(7, 3, 1, 1, true).unwrap();
    session.aim(7, 3, 2, [-0.3, 0.2]).unwrap();
    assert_eq!(session.input_sequence, 1);
    assert_eq!(session.snapshot()["aim_sequence"], 2);
    session.fault = Some("local frame failure".into());
    assert_eq!(session.aim(7, 3, 3, [0., 0.]), Err("tank_faulted"));
    assert_eq!(session.snapshot()["gun_angles"], json!([-0.3, 0.2]));
    let fresh = template.start(7, 4).snapshot();
    assert_eq!(fresh["aim_sequence"], 0);
    assert!(fresh["gun_angles"].is_null());
}

#[test]
fn configured_stabilization_selects_output_orientation_and_keeps_physical_state() {
    let core = [[0.8, 0.6, 0.], [-0.6, 0.8, 0.], [0., 0., 1.]];
    let helper = [[1., 0., 0.], [0., 0.8, 0.6], [0., -0.6, 0.8]];
    for enabled in [false, true] {
        let mut profile = definition();
        profile.mode["enableSabilization"] = json!(enabled);
        let mut session = profile.build().unwrap().start(1, 1);
        let machine = &mut session.template.machine;
        let additional = machine.dynamics.parent.additional.helper_index();
        machine.state.bodies[0].frame.basis = core;
        machine.state.bodies[0].frame.center = [1., 2., 3.];
        machine.state.bodies[0].linear_velocity = [4., 5., 6.];
        machine.state.bodies[additional].frame.basis = helper;
        machine.state.bodies[additional].frame.center = [100., 200., 300.];
        let snapshot = session.snapshot();
        assert_eq!(snapshot["basis"], json!(core));
        assert_eq!(
            snapshot["presentation_basis"],
            json!(if enabled { helper } else { core })
        );
        assert_eq!(snapshot["center"], json!([1., 2., 3.]));
        assert_eq!(snapshot["linear_velocity"], json!([4., 5., 6.]));
    }
}

#[test]
fn missing_or_non_boolean_stabilization_is_not_a_default() {
    for value in [Value::Null, json!(0), json!("true")] {
        let mut profile = definition();
        profile.mode["enableSabilization"] = value;
        assert!(profile.build().is_err());
    }
}
