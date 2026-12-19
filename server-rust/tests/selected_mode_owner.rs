//! Composition uses reviewed configured modes and explicit synthetic runtime
//! and ground records. These cases do not establish stock vehicle handling.
use serde_json::{Value, json};
use wot_offline_server::{
    material_settings::{AssemblyError, GROUND_FIELDS, GroundOwner, SceneGroundQueries},
    physics_runtime::{Override, RuntimeParameters, WheelResistanceParameter::*},
    selected_mode::{Error, SelectedMode},
};

fn inputs() -> (Value, RuntimeParameters) {
    let modes: Value =
        serde_json::from_slice(include_bytes!("fixtures/vehicle-modes-golden.json")).unwrap();
    let mut mode = modes["modes"][0]["result"].clone();
    let record: Value = GROUND_FIELDS
        .iter()
        .map(|key| ((*key).into(), json!(1.)))
        .collect::<serde_json::Map<String, Value>>()
        .into();
    mode["chassis"]["grounds"] = json!({"0": {"firm": record, "medium": record, "soft": record}});
    let fixture: Value =
        serde_json::from_slice(include_bytes!("fixtures/physics-runtime-golden.json")).unwrap();
    let mut runtime = RuntimeParameters::read_initial(
        serde_json::to_vec(&fixture["initial"]).unwrap().as_slice(),
    )
    .unwrap();
    runtime
        .apply_overrides(&[
            Override::GroundMaterialGroups(vec![vec![105]]),
            Override::WheelResistance(HullTiltCosineSlack, 0.),
            Override::WheelResistance(ArgOne, 0.5),
            Override::WheelResistance(ArgMax, 1.),
            Override::WheelResistance(ValMax, 2.),
        ])
        .unwrap();
    (mode, runtime)
}

#[test]
fn rejected_mode_change_preserves_every_settings_owner() {
    let (mode, runtime) = inputs();
    let mut selected = SelectedMode::read(
        &mode,
        runtime.clone(),
        GroundOwner::native_initial(),
        [1., 2., 3.],
        vec![42_u32],
    )
    .unwrap();
    let engine = selected.engine.clone();
    let drive = selected.drive;
    let core = selected.core;
    let ground = selected.materials.ground;
    let mut changed = mode.clone();
    changed["engine"]["smplEnginePower"] = json!(123.);
    changed["chassis"]["grounds"]["0"]["firm"]
        .as_object_mut()
        .unwrap()
        .remove("sideFriction");
    assert!(matches!(
        selected.reconfigure(&changed, runtime.clone(), [4.; 3]),
        Err(Error::Materials(AssemblyError::Materials(_)))
    ));
    assert_eq!(selected.engine, engine);
    assert_eq!(selected.drive, drive);
    assert_eq!(selected.core, core);
    assert_eq!(selected.materials.runtime, runtime);
    assert_eq!(selected.materials.ground, ground);
    assert_eq!(selected.materials.category_factors, [1., 2., 3.]);
    assert_eq!(selected.materials.queries, vec![42]);

    changed["chassis"]["grounds"] = mode["chassis"]["grounds"].clone();
    selected.reconfigure(&changed, runtime, [4.; 3]).unwrap();
    assert_ne!(selected.engine, engine);
    assert_eq!(selected.materials.ground, ground);
    assert_eq!(selected.materials.queries, vec![42]);
    assert_eq!(selected.materials.category_factors, [4.; 3]);
}

#[test]
fn incomplete_mode_reports_the_failing_reader() {
    let (mode, runtime) = inputs();
    for (owner, key, reader) in [
        (Some("engine"), "engineLoses", "engine"),
        (Some("chassis"), "brake", "drive"),
        (None, "hullSize", "core"),
        (Some("chassis"), "grounds", "materials"),
    ] {
        let mut missing = mode.clone();
        let target = match owner {
            Some(name) => &mut missing[name],
            None => &mut missing,
        };
        target.as_object_mut().unwrap().remove(key);
        let error = SelectedMode::read(
            &missing,
            runtime.clone(),
            GroundOwner::native_initial(),
            [1.; 3],
            SceneGroundQueries,
        )
        .unwrap_err();
        assert!(
            matches!(
                (reader, error),
                ("engine", Error::Engine(_))
                    | ("drive", Error::Drive(_))
                    | ("core", Error::Core(_))
                    | ("materials", Error::Materials(_))
            ),
            "{key}"
        );
    }
}

#[test]
fn loader_initial_runtime_does_not_supply_missing_effective_overrides() {
    let (mode, _) = inputs();
    let fixture: Value =
        serde_json::from_slice(include_bytes!("fixtures/physics-runtime-golden.json")).unwrap();
    let mut runtime = RuntimeParameters::read_initial(
        serde_json::to_vec(&fixture["initial"]).unwrap().as_slice(),
    )
    .unwrap();
    runtime
        .apply_overrides(&[Override::GroundMaterialGroups(vec![vec![105]])])
        .unwrap();
    let error = SelectedMode::read(
        &mode,
        runtime,
        GroundOwner::native_initial(),
        [1.; 3],
        SceneGroundQueries,
    )
    .unwrap_err();
    assert_eq!(
        error,
        Error::Materials(AssemblyError::Runtime(
            wot_offline_server::physics_runtime::Error::MissingWheelResistanceParameter
        ))
    );
}
