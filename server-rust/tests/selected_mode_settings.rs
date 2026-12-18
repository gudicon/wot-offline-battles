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
