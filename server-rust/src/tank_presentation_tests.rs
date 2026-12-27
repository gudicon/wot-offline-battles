//! Output selection follows the configured native core/helper boundary.
use super::*;

fn definition() -> Definition {
    Definition::read(include_bytes!("../tests/fixtures/controlled-ms1-profile.json").as_slice())
        .unwrap()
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
