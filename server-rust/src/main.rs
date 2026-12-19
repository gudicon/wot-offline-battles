use std::env;
use std::fs::File;
use std::net::TcpListener;
use std::process::ExitCode;
use std::sync::{Arc, atomic::AtomicBool};
use wot_offline_server::{environment::Environment, geometry::World, transport};

fn run() -> Result<(), Box<dyn std::error::Error>> {
    let mut args = env::args().skip(1);
    let mut bind = "127.0.0.1:28783".to_owned();
    let mut collision = None;
    let mut environment = None;
    let mut inspect_environment = None;
    let mut vehicles = None;
    let mut physics = None;
    let mut vehicle_geometry = None;
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--vehicle-geometry" => {
                vehicle_geometry = Some(args.next().ok_or("--vehicle-geometry requires a path")?)
            }
            "--physics" => physics = Some(args.next().ok_or("--physics requires a path")?),
            "--vehicles" => vehicles = Some(args.next().ok_or("--vehicles requires a path")?),
            "--bind" => bind = args.next().ok_or("--bind requires an address")?,
            "--collision" => collision = Some(args.next().ok_or("--collision requires a path")?),
            "--environment" => {
                environment = Some(args.next().ok_or("--environment requires a path")?)
            }
            "--inspect-environment" => {
                inspect_environment =
                    Some(args.next().ok_or("--inspect-environment requires a path")?)
            }
            "--help" | "-h" => {
                println!(
                    "wot-offline-server --collision <WOTCOLL2 file> [--environment <environment JSON>] [--vehicles <bare drive JSON>] [--physics <physics JSON>] [--vehicle-geometry <BSP bounds JSON>] [--bind 127.0.0.1:28783]\n\
                    wot-offline-server --inspect-environment <environment JSON>\n\
                    Development protocol 6: rooms, map, vehicle and chassis scalar queries.\n\
                    This build cannot run a complete WoT battle or accept the stock protocol-5 mod."
                );
                return Ok(());
            }
            _ => return Err(format!("unknown argument: {arg}").into()),
        }
    }
    if let Some(path) = inspect_environment {
        if collision.is_some()
            || environment.is_some()
            || vehicles.is_some()
            || physics.is_some()
            || vehicle_geometry.is_some()
        {
            return Err("--inspect-environment cannot be combined with server resources".into());
        }
        let asset = Environment::read(File::open(path)?)?;
        println!(
            "{}",
            serde_json::json!({"identity":asset.identity(),"height_chunks":asset.chunk_count(),"water_cells":asset.water_cell_count(),"gameplay_ready":false})
        );
        return Ok(());
    }
    let environment = environment
        .map(|path| -> Result<_, Box<dyn std::error::Error>> {
            Ok(Environment::read(File::open(path)?)?)
        })
        .transpose()?;
    let collision =
        collision.ok_or("--collision is required; an absent map is not an empty world")?;
    let vehicles = vehicles
        .map(|path| -> Result<_, Box<dyn std::error::Error>> {
            Ok(wot_offline_server::vehicle::Catalogue::read(File::open(
                path,
            )?)?)
        })
        .transpose()?;
    let world = World::read(File::open(collision)?)?;
    let vehicle_geometry = vehicle_geometry
        .map(|path| -> Result<_, Box<dyn std::error::Error>> {
            Ok(wot_offline_server::vehicle_geometry::GeometryCatalogue::read(File::open(path)?)?)
        })
        .transpose()?;
    let physics = physics
        .map(|path| -> Result<_, Box<dyn std::error::Error>> {
            Ok(wot_offline_server::physics::Parameters::read(File::open(
                path,
            )?)?)
        })
        .transpose()?;
    if let Some(environment) = &environment {
        if world.identity() != Some(environment.identity()) {
            return Err("collision/environment map identities disagree".into());
        }
    }
    let count = world.triangle_count();
    let listener = TcpListener::bind(bind)?;
    eprintln!(
        "Rust development server listening on {}; triangles={count}; protocol=6; gameplay_ready=false",
        listener.local_addr()?
    );
    transport::serve(
        listener,
        world,
        environment,
        vehicles,
        physics,
        vehicle_geometry,
        Arc::new(AtomicBool::new(false)),
    )?;
    Ok(())
}

fn main() -> ExitCode {
    match run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("ERROR: {error}");
            ExitCode::FAILURE
        }
    }
}
