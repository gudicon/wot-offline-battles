//! Prepare an explicit controlled vehicle profile from exact locally exported
//! data: the stock MS-1, or another selection whose exports are present.
//! This is a development scenario, not a retail creation-state capture.
mod support {
    pub mod selected_scenario;
}
use serde_json::{Value, json};
use std::{
    fs::File,
    path::{Path, PathBuf},
};
use wot_offline_server::{
    copied_suspension,
    development_grounds::{DevelopmentGrounds, selected_grounds},
    environment::Environment,
    material_kinds::EFFECT_MATERIALS,
    motor::MotorState,
    physics_runtime::RuntimeParameters,
    selected_mode::{BodyMotion, ConstructionInput},
    tank::{Definition, Initial, Limits},
    vehicle::{Catalogue, Selection, TurretSelection},
    vehicle_modes::{self, DescriptorGeometry, ModeDescriptor, SelectedModules},
};

/// The stock MS-1 modules; another single-turret vehicle comes as a file.
fn ms1() -> Selection {
    Selection {
        vehicle: "ussr:R11_MS-1".into(),
        chassis: "T-18Bis".into(),
        engine: "GAZ-M1".into(),
        fuel_tank: "Small".into(),
        radio: "_71-TK-1".into(),
        turrets: vec![TurretSelection {
            turret: "T-18_mod".into(),
            gun: "_37mm_Gochkins".into(),
        }],
    }
}

/// `name` prefixes the vehicle's own geometry and hull-aiming exports.
fn prepare(
    root: &Path,
    capture: &Path,
    selection: Selection,
    name: &str,
    environment: &Path,
) -> Result<Definition, Box<dyn std::error::Error>> {
    let catalogue = Catalogue::read(File::open(root.join("vehicles.json"))?)?;
    let model = DevelopmentGrounds::read(include_bytes!("../development-ground-model.json"))
        .map_err(|e| format!("ground model: {e:?}"))?;
    let client = catalogue.resolve_client_physics(&selection)?;
    let drive = catalogue.resolve(&selection)?;
    // #1513 ships no server speed limits or traverse in its physics sections.
    // The same vehicle's authored limits take the places of the server's keys,
    // instead of one shared default for every tank.
    let base = json!({
        "engines":{&selection.engine:{
            "smplEnginePower":client.smpl_engine_power,
            "smplFwMaxSpeed":drive.speed_m_s[0],
            "smplBkMaxSpeed":drive.speed_m_s[1]}},
        "chassis":{&selection.chassis:{
            "grounds":selected_grounds(&catalogue,&selection,&model)?,
            "isRotationAroundCenter":drive.rotation_is_around_center
                .ok_or("export vehicles.json again: it has no pivot kind")?,
            "angVelocityFactor":drive.rotation_rad_s,
            "angVelocityFactor0":drive.rotation_rad_s,
            "gimletGoalWOnSpot":drive.rotation_rad_s,
            "gimletGoalWOnMove":drive.rotation_rad_s}}});
    let material_map: Value = EFFECT_MATERIALS
        .iter()
        .enumerate()
        .map(|(i, name)| (name.to_string(), Value::from(i)))
        .collect::<serde_json::Map<String, Value>>()
        .into();
    let physics: Value = serde_json::from_reader(File::open(root.join("physics.json"))?)?;
    let assembled = vehicle_modes::assemble_configuration(
        &physics["default_tank"],
        &base,
        &SelectedModules {
            base: &base,
            detailed: &base,
            engine: &selection.engine,
            chassis: &selection.chassis,
        },
        None,
        false,
        &material_map,
    )
    .map_err(|e| format!("selected resources: {e:?}"))?;
    let geometry: DescriptorGeometry = serde_json::from_reader(File::open(
        root.join(format!("{name}-descriptor-geometry.json")),
    )?)?;
    let parameters =
        wot_offline_server::physics::Parameters::read(File::open(root.join("physics.json"))?)?;
    let suspension =
        copied_suspension::Projection::from_geometry(&parameters, drive.mass_kg, &geometry)
            .map_err(std::io::Error::other)?;
    let configuration = suspension
        .configuration(&assembled.configuration)
        .map_err(std::io::Error::other)?;
    let descriptor = ModeDescriptor::from_hull_aiming_resource(
        &selection.vehicle,
        drive.mass_kg,
        false,
        File::open(root.join(format!("{name}-hull-aiming.json")))?,
    )
    .map_err(|e| format!("hull aiming: {e:?}"))?;
    let configured = vehicle_modes::configure_modes_from_bounds(
        &configuration,
        &descriptor,
        &geometry,
        copied_suspension::GRAVITY_FACTOR,
    )
    .map_err(|e| format!("configured mode: {e:?}"))?;
    let mut mode = configured["modes"]["normal"].clone();
    // No client resource gives this server key, and its shared 1 m/s ends the
    // pivot gear of a light tank too early. The user approved a rule of our own
    // on 2027-01-01: width times traverse, the outer track's speed in a pivot.
    mode["centerRotationFwdSpeed"] = mode["smplRotSpeed"].clone();
    mode["chassis"]["centerRotationFwdSpeed"] = mode["smplRotSpeed"].clone();
    let runtime: Value = serde_json::from_reader(File::open(capture)?)?;
    let (_, globals) =
        RuntimeParameters::read_live_dynamics(serde_json::to_vec(&runtime)?.as_slice())?;
    let environment = Environment::read(File::open(environment)?)?;
    let mut spawn = None;
    for x in (-400..=400).step_by(20) {
        for z in (-400..=400).step_by(20) {
            let sample = environment.query(f64::from(x), f64::from(z))?;
            if sample.water_depth.is_some_and(|v| v > 0.) {
                continue;
            }
            if let Some(point) = sample.terrain {
                if point.normal.0[1] > 0.999 {
                    spawn = Some([x as f32, point.height as f32, z as f32]);
                    break;
                }
            }
        }
        if spawn.is_some() {
            break;
        }
    }
    let mut center = spawn.ok_or("no dry nearly horizontal scenario spawn")?;
    center[1] += mode["hullSize"][1].as_f64().ok_or("missing hull size")? as f32 * 0.5
        + mode["hullCOMShiftY"].as_f64().ok_or("missing COM shift")? as f32
        + mode["chassis"]["wheelRadius"]
            .as_f64()
            .ok_or("missing wheel radius")? as f32;
    let motion = BodyMotion {
        basis: [[1., 0., 0.], [0., 1., 0.], [0., 0., 1.]],
        center,
        linear_velocity: [0.; 3],
        angular_velocity: [0.; 3],
        normalization_count: 0,
        record_history: true,
    };
    let input = support::selected_scenario::scripted_input(globals, geometry.chassis_bounds);
    let [substeps, first_iterations, total_iterations] = input.world.counts();
    Ok(Definition {
        format: "wot-selected-tank-profile-v1".into(),
        client_build: wot_offline_server::CLIENT_BUILD.into(),
        state_scope: "controlled_development_scenario".into(),
        map_identity: environment.identity().clone(),
        selection,
        mode: mode.clone(),
        normal_mode: mode.clone(),
        runtime,
        reduce_uniform_grounds: true,
        geometry,
        limits: Some(Limits {
            forward: drive.speed_m_s[0],
            backward: drive.speed_m_s[1],
            traverse: drive.rotation_rad_s,
        }),
        compression: Some(parameters.compression_law()),
        step_us: 10_000,
        max_steps_per_tick: 8,
        budgets: wot_offline_server::machine::Budgets {
            phases: 2,
            channel_updates: 100_000,
        },
        initial: Initial {
            construction: ConstructionInput {
                core_motion: motion.clone(),
                motor_motion: motion,
                motor: MotorState {
                    enabled: true,
                    throttle: 0.,
                    power_factor: 1.,
                    total_torque: 0.,
                    losses: 0.,
                    compensation: 0.,
                    previous_speed: 0.,
                    earlier_speed: 0.,
                    previous_dt: 0.01,
                },
                wheel_normalization_count: 0,
                wheel_record_history: true,
            },
            category_factors: input.dynamics.parent.category_factors,
            dynamics: input.dynamics,
            contact_report_groups: input.contact_report_groups,
            joint_report_groups: input.wheel_phase.joint_report_groups,
            report_group_count: input.report_group_count,
            wheel_memory: input.wheel_memory,
            slope_cache: input.slope_cache,
            accepted_frames: input.accepted_frames,
            static_normal_policy: input.static_normal_policy,
            substeps,
            first_iterations,
            total_iterations,
            engine_enabled: true,
        },
    })
}
fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args: Vec<_> = std::env::args().skip(1).collect();
    let (selection, name) = match args.as_slice() {
        [_, _, _] => (ms1(), "ms1"),
        [_, _, _, selection, name] | [_, _, _, selection, name, _] => (
            serde_json::from_reader(File::open(selection)?)?,
            name.as_str(),
        ),
        _ => return Err("usage: selected_ms1_profile <export directory> <observed globals JSON> <new output JSON> [<selection JSON> <export name prefix> [<environment JSON>]]".into()),
    };
    let root = Path::new(&args[0]);
    let environment = args.get(5).map_or_else(
        || root.join("environment/38_mannerheim_line.json"),
        PathBuf::from,
    );
    let definition = prepare(root, Path::new(&args[1]), selection, name, &environment)?;
    definition.build().map_err(std::io::Error::other)?;
    let output = std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&args[2])?;
    serde_json::to_writer_pretty(output, &definition)?;
    println!(
        "Prepared controlled development {} profile: {}",
        definition.selection.vehicle, args[2]
    );
    Ok(())
}
