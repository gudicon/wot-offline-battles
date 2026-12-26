//! Native-reader projections applied to original configured mode dictionaries.
use serde::Deserialize;
use serde_json::Value;
use wot_offline_server::{
    core_mass::CoreMass, drive_control, engine_settings::EngineSettings, solver::Error,
};

#[derive(Deserialize)]
struct ModeCase {
    result: Value,
}
#[derive(Deserialize)]
struct References {
    modes: Vec<ModeCase>,
}

fn narrowed(owner: &Value, key: &str) -> f32 {
    owner[key].as_f64().unwrap() as f32
}

#[test]
fn configured_modes_supply_engine_drive_and_core_settings() {
    let references: References =
        serde_json::from_slice(include_bytes!("fixtures/vehicle-modes-golden.json")).unwrap();
    assert!(!references.modes.is_empty());
    for case in &references.modes {
        let mode = &case.result;
        let engine = EngineSettings::read(&mode["engine"]).unwrap();
        let drive = drive_control::Mode::read(mode, &engine.scalars).unwrap();
        let chassis = &mode["chassis"];
        assert_eq!(
            drive.engine_ratio,
            narrowed(&mode["engine"], "smplEngJoinRatio")
        );
        assert_eq!(drive.idle_target_speed, engine.scalars.idle_speed);
        assert_ne!(drive.idle_target_speed, engine.motor_mode().idle_speed);
        assert_eq!(drive.idle_choker, narrowed(&mode["engine"], "idleChoker"));
        assert_eq!(
            drive.turning_choker,
            narrowed(&mode["engine"], "rotationChoker")
        );
        assert_eq!(
            drive.moving_pivot_choker,
            narrowed(&mode["engine"], "rotationByLockChoker")
        );
        assert_eq!(drive.neutral_brake, narrowed(chassis, "brake"));
        assert_eq!(drive.moving_pivot_brake, narrowed(chassis, "rotationBrake"));
        assert_eq!(
            drive.brake_release_time,
            narrowed(chassis, "trackToBeLockedDelay")
        );
        assert_eq!(drive.wheel_radius, narrowed(chassis, "wheelRadius"));
        assert_eq!(
            drive.counter_rotation,
            mode["isRotationAroundCenter"].as_bool().unwrap()
        );
        assert_eq!(
            drive.pivot_speed_threshold,
            narrowed(mode, "centerRotationFwdSpeed")
        );
        assert_eq!(
            drive.reverse_speed_threshold,
            narrowed(mode, "movementRevertSpeed")
        );
        assert_eq!(
            drive.turning_radius_factor,
            narrowed(mode, "angVelocityFactor")
        );

        let core = CoreMass::from_mode(mode).unwrap();
        let hull = (1. - narrowed(chassis, "chassisMassFraction")) * narrowed(mode, "fullMass");
        assert_eq!(core.mass, hull);
        assert!(
            core.local_inverse_inertia
                .iter()
                .enumerate()
                .all(|(i, row)| row[i] > 0.)
        );

        for (owner, key) in [
            (None, "isRotationAroundCenter"),
            (None, "centerRotationFwdSpeed"),
            (None, "movementRevertSpeed"),
            (None, "angVelocityFactor"),
            (Some("chassis"), "brake"),
            (Some("chassis"), "rotationBrake"),
            (Some("chassis"), "trackToBeLockedDelay"),
            (Some("chassis"), "wheelRadius"),
        ] {
            let mut missing = mode.clone();
            let target = match owner {
                Some(name) => &mut missing[name],
                None => &mut missing,
            };
            target.as_object_mut().unwrap().remove(key);
            assert_eq!(
                drive_control::Mode::read(&missing, &engine.scalars).err(),
                Some(Error::MissingMaterial),
                "{key}"
            );
        }
        for (owner, key) in [
            (None, "fullMass"),
            (None, "hullInertiaFactors"),
            (None, "hullSize"),
            (Some("chassis"), "chassisMassFraction"),
        ] {
            let mut missing = mode.clone();
            let target = match owner {
                Some(name) => &mut missing[name],
                None => &mut missing,
            };
            target.as_object_mut().unwrap().remove(key);
            assert_eq!(
                CoreMass::from_mode(&missing),
                Err(Error::MissingMaterial),
                "{key}"
            );
        }
        let mut short = mode.clone();
        short["hullSize"].as_array_mut().unwrap().pop();
        assert_eq!(CoreMass::from_mode(&short), Err(Error::MissingMaterial));
    }
}

/// Installed MS-1 client resources, joined to the explicit development ground
/// model, pass the original configuration assembly and every settings reader.
/// The hull-aiming descriptor is exported from the same installed MS-1 type.
/// The complete shared
/// configuration is the locally baked `physics.json`, not a repository fixture.
#[test]
#[ignore = "requires WOT_0922_PHYSICS_CORPUS with the baked physics.json"]
fn stock_ms1_client_resources_assemble_complete_machine_settings() {
    use wot_offline_server::{
        development_grounds::{DevelopmentGrounds, selected_grounds},
        material_kinds::EFFECT_MATERIALS,
        material_settings::ChassisMaterials,
        vehicle::{Catalogue, Selection, TurretSelection},
        vehicle_modes::{self, DescriptorGeometry, ModeDescriptor, SelectedModules},
    };
    #[derive(Deserialize)]
    struct GeometryCase {
        geometry: DescriptorGeometry,
    }
    #[derive(Deserialize)]
    struct GeometryReferences {
        cases: Vec<GeometryCase>,
    }

    let catalogue =
        Catalogue::read(include_bytes!("fixtures/bare-vehicles.json").as_slice()).unwrap();
    let selection = Selection {
        vehicle: "ussr:R11_MS-1".into(),
        chassis: "T-18Bis".into(),
        engine: "GAZ-M1".into(),
        fuel_tank: "Small".into(),
        radio: "_71-TK-1".into(),
        turrets: vec![TurretSelection {
            turret: "T-18_mod".into(),
            gun: "_37mm_Gochkins".into(),
        }],
    };
    let model =
        DevelopmentGrounds::read(include_bytes!("../development-ground-model.json")).unwrap();
    let client = catalogue.resolve_client_physics(&selection).unwrap();
    let drive = catalogue.resolve(&selection).unwrap();
    // The flat shape `_readXPhysicsClient` returns, with complete grounds.
    let base = serde_json::json!({
        "engines": {"GAZ-M1": {"smplEnginePower": client.smpl_engine_power}},
        "chassis": {"T-18Bis": {
            "grounds": selected_grounds(&catalogue, &selection, &model).unwrap()}}
    });
    let material_map: Value = EFFECT_MATERIALS
        .iter()
        .enumerate()
        .map(|(index, name)| ((*name).to_string(), Value::from(index)))
        .collect::<serde_json::Map<String, Value>>()
        .into();
    let root = std::path::PathBuf::from(
        std::env::var_os("WOT_0922_PHYSICS_CORPUS").expect("set WOT_0922_PHYSICS_CORPUS"),
    );
    let physics: Value =
        serde_json::from_reader(std::fs::File::open(root.join("physics.json")).unwrap()).unwrap();
    assert_eq!(physics["default_tank"].as_object().unwrap().len(), 43);
    let assembled = vehicle_modes::assemble_configuration(
        &physics["default_tank"],
        &base,
        &SelectedModules {
            base: &base,
            detailed: &base,
            engine: "GAZ-M1",
            chassis: "T-18Bis",
        },
        None,
        false,
        &material_map,
    )
    .unwrap();

    let geometry: GeometryReferences = serde_json::from_slice(include_bytes!(
        "fixtures/ms1-loader-geometry-reference.json"
    ))
    .unwrap();
    let descriptor = ModeDescriptor::from_hull_aiming_resource(
        &selection.vehicle,
        drive.mass_kg,
        false,
        include_bytes!("fixtures/ms1-hull-aiming.json").as_slice(),
    )
    .unwrap();
    let configured = vehicle_modes::configure_modes_from_bounds(
        &assembled.configuration,
        &descriptor,
        &geometry.cases[0].geometry,
        1.,
    )
    .unwrap();
    let mode = &configured["modes"]["normal"];
    assert_eq!(mode["enableSabilization"], true);

    let engine = EngineSettings::read(&mode["engine"]).unwrap();
    assert_eq!(engine.losses.points.len(), 3);
    assert!(engine.scalars.power > 0.);
    let drive_mode = drive_control::Mode::read(mode, &engine.scalars).unwrap();
    assert!(drive_mode.wheel_radius > 0.);
    let core = CoreMass::from_mode(mode).unwrap();
    // 4.759 t with the shared default chassis mass fraction.
    let fraction = mode["chassis"]["chassisMassFraction"].as_f64().unwrap() as f32;
    assert_eq!(core.mass, (1. - fraction) * 4.759_f32);
    let wheel = wot_offline_server::wheel_mass::WheelMass::from_mode(mode).unwrap();
    assert_eq!(wheel.mass, narrowed(&mode["chassis"], "chassisMass") / 10.);
    assert!(wheel.inverse_mass > 0.);
    let callback = wot_offline_server::selected_chassis::Settings::read(mode).unwrap();
    assert_eq!(callback.gravity, 9.81_f32);
    assert_eq!(callback.full_mass, 4.759_f32);
    assert_eq!(
        callback.impulse_gain,
        narrowed(&mode["chassis"], "wheelDryFrictionFactor")
    );
    assert_eq!(
        callback.load_gain,
        narrowed(&mode["chassis"], "wheelSinkageResistFactor")
    );
    let forces = callback
        .gravity_forces(core.mass, [wheel.mass; 10])
        .unwrap();
    assert_eq!(forces[0][1], 0.0_f32 - (core.mass * 9.81_f32));
    assert_eq!(forces[1][1], 0.0_f32 - (wheel.mass * 9.81_f32));

    let materials = ChassisMaterials::read(&mode["chassis"], 6).unwrap();
    let grounds = &mode["chassis"]["grounds"];
    assert_eq!(grounds.as_object().unwrap().len(), 6);
    for group in 0..6 {
        let medium = &grounds[group.to_string()]["medium"];
        assert_eq!(
            medium["rollingFriction"],
            client.ground_rolling_friction["ground"]
        );
        assert_eq!(
            medium["sideFriction"],
            f64::from(model.medium.side_friction)
        );
    }
    drop(materials);

    // Without the development model the same client data cannot assemble.
    let client_only = serde_json::json!({
        "engines": base["engines"],
        "chassis": {"T-18Bis": {"grounds": client.ground_rolling_friction}}
    });
    assert!(
        vehicle_modes::assemble_configuration(
            &physics["default_tank"],
            &client_only,
            &SelectedModules {
                base: &client_only,
                detailed: &client_only,
                engine: "GAZ-M1",
                chassis: "T-18Bis"
            },
            None,
            false,
            &material_map,
        )
        .is_err()
    );
}
