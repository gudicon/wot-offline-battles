use serde_json::Value;
use wot_offline_server::{
    body::lifecycle::RigidBody,
    hydro_resistance::{self, Parameters},
    orientation::FrameState,
    simulation::{self, Constraint},
    solver::{Error, passes::PassSettings},
};

fn body() -> RigidBody {
    let identity = [[1., 0., 0.], [0., 1., 0.], [0., 0., 1.]];
    RigidBody::new(
        FrameState {
            basis: identity,
            center: [0.; 3],
            local_inverse_inertia: identity,
            normalization_count: 0,
        },
        1.,
        [0.; 3],
        [0.; 3],
        false,
    )
    .unwrap()
}

fn check(corpus: Value) {
    assert_eq!(corpus["format"], "wot-hydro-resistance-v1");
    assert_eq!(
        corpus["dispatch_order"],
        serde_json::json!(["minimum", "anchor", "gimlet", "rail", "fake_gear_box"])
    );
    let pass = PassSettings::from_owner(0.02, 2, 20).unwrap();
    for (index, case) in corpus["cases"].as_array().unwrap().iter().enumerate() {
        let c = &case["input"];
        let mut core = body();
        core.linear_velocity = serde_json::from_value(c["linear_velocity"].clone()).unwrap();
        core.angular_velocity = serde_json::from_value(c["angular_velocity"].clone()).unwrap();
        let rows = hydro_resistance::rows(
            0,
            &core,
            serde_json::from_value(c["hull_size"].clone()).unwrap(),
            Parameters {
                linear: c["linear"].as_f64().unwrap() as f32,
                angular: c["angular"].as_f64().unwrap() as f32,
            },
            serde_json::from_value(c["center"].clone()).unwrap(),
            pass,
        )
        .unwrap();
        let expected = case["rows"].as_array().unwrap();
        assert_eq!(rows.len(), expected.len(), "admission {index}");
        for (row, expected) in rows.iter().zip(expected) {
            let (coefficients, limits, cache) = match row {
                Constraint::Surface(row) => {
                    assert_eq!(expected["kind"], "linear");
                    assert_eq!(
                        row.anchor.map(f32::to_bits),
                        serde_json::from_value::<[u32; 3]>(expected["anchor_bits"].clone())
                            .unwrap()
                    );
                    (
                        row.axis.to_vec(),
                        [row.lower, row.upper],
                        row.cached_impulse,
                    )
                }
                Constraint::MixedSurface(row) => {
                    assert_eq!(expected["kind"], "angular");
                    (
                        row.coefficients.to_vec(),
                        [row.lower, row.upper],
                        row.cached_impulse,
                    )
                }
                _ => panic!(),
            };
            assert_eq!(
                coefficients
                    .into_iter()
                    .map(f32::to_bits)
                    .collect::<Vec<_>>(),
                serde_json::from_value::<Vec<u32>>(expected["coefficient_bits"].clone()).unwrap(),
                "coefficients {index}"
            );
            assert_eq!(
                limits.map(f32::to_bits),
                serde_json::from_value::<[u32; 2]>(expected["limit_bits"].clone()).unwrap(),
                "limits {index}"
            );
            assert_eq!(
                cache.to_bits(),
                expected["cache_bits"].as_u64().unwrap() as u32
            );
        }
    }
}

#[test]
fn original_hydro_row_producer_matches_exact_float_order() {
    let bytes = std::env::var_os("WOT_0922_HYDRO_RESISTANCE_CORPUS")
        .map(|p| std::fs::read(p).unwrap())
        .unwrap_or_else(|| include_bytes!("fixtures/hydro-resistance-golden.json").to_vec());
    check(serde_json::from_slice(&bytes).unwrap());
}

#[test]
fn hydro_rows_reduce_physical_motion_and_reject_an_invalid_anchor() {
    let pass = PassSettings::from_owner(0.02, 2, 20).unwrap();
    let mut core = body();
    core.linear_velocity = [3., -2., 1.];
    core.angular_velocity = [1., 2., -1.];
    let parameters = Parameters {
        linear: 0.2,
        angular: 0.5,
    };
    assert!(matches!(
        hydro_resistance::rows(0, &core, [2.; 3], parameters, [f32::NAN; 3], pass),
        Err(Error::NonFiniteInput)
    ));
    let rows = hydro_resistance::rows(0, &core, [2.; 3], parameters, [0.; 3], pass).unwrap();
    let mut bodies = vec![core.clone()];
    simulation::advance(&mut bodies, &[0.02], &rows, pass, None, 10000).unwrap();
    let square = |v: [f32; 3]| v.into_iter().map(|x| x * x).sum::<f32>();
    assert!(square(bodies[0].linear_velocity) < square(core.linear_velocity));
    assert!(square(bodies[0].angular_velocity) < square(core.angular_velocity));
    core.linear_velocity = [f32::NAN; 3];
    core.angular_velocity = [f32::NAN; 3];
    assert!(
        hydro_resistance::rows(
            0,
            &core,
            [f32::NAN; 3],
            Parameters {
                linear: 0.,
                angular: 0.
            },
            [f32::NAN; 3],
            pass
        )
        .unwrap()
        .is_empty()
    );
}
