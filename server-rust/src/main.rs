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
    let mut tank_profile = None;
    let mut target = None;
    let mut destructibles = None;
    let mut foliage = None;
    let mut navigation = None;
    let mut battle_seconds = None;
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--tank-profile" => {
                tank_profile = Some(args.next().ok_or("--tank-profile requires a path")?)
            }
            "--destructibles" => {
                destructibles = Some(args.next().ok_or("--destructibles requires a path")?)
            }
            "--foliage" => foliage = Some(args.next().ok_or("--foliage requires a path")?),
            "--navigation" => navigation = Some(args.next().ok_or("--navigation requires a path")?),
            "--battle-seconds" => {
                battle_seconds = Some(
                    args.next()
                        .ok_or("--battle-seconds requires a number")?
                        .parse()?,
                )
            }
            "--target" => target = Some(args.next().ok_or("--target requires a path")?),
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
                    "wot-offline-server --collision <WOTCOLL4 file> [--environment <environment JSON>] [--vehicles <bare drive JSON>] [--physics <physics JSON>] [--vehicle-geometry <BSP bounds JSON>] [--bind 127.0.0.1:28783]\n\
                    wot-offline-server --inspect-environment <environment JSON>\n\
                    Optional --tank-profile <explicit selected tank JSON> enables one controlled development tank.\n\
                    Optional --target <development target JSON> adds one physical damageable vehicle.\n\
                    Optional --destructibles <destructibles JSON> lets tanks and shells break map objects.\n\
                    Optional --foliage <foliage JSON> lets bushes and felled crowns hide vehicles.\n\
                    Optional --navigation <navgraphs JSON> lets a target crew with a lane find its way.\n\
                    Optional --battle-seconds <60..14400> changes the battle length of 900 seconds.\n\
                    Development protocol 6: rooms, map, selected tank input/snapshots and chassis queries.\n\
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
            || tank_profile.is_some()
            || target.is_some()
            || destructibles.is_some()
            || foliage.is_some()
            || navigation.is_some()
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
    let mut room = wot_offline_server::room::Room::new(
        world,
        environment,
        vehicles,
        physics,
        vehicle_geometry,
    )?;
    if let Some(seconds) = battle_seconds {
        room = room.with_battle_seconds(seconds)?;
    }
    let breakable = destructibles.is_some();
    if let Some(path) = destructibles {
        room = room.with_destructibles(wot_offline_server::destructibles::Destructibles::read(
            File::open(path)?,
        )?)?;
    }
    if let Some(path) = foliage {
        room = room.with_foliage(wot_offline_server::spotting::Foliage::read(File::open(
            path,
        )?)?)?;
    }
    if let Some(path) = navigation {
        room = room.with_navigation(wot_offline_server::navigation::Graph::read(File::open(
            path,
        )?)?)?;
    }
    let tank_profile = tank_profile
        .map(|path| -> Result<_, Box<dyn std::error::Error>> {
            Ok(wot_offline_server::tank::Definition::read(File::open(
                path,
            )?)?)
        })
        .transpose()?;
    if let Some(profile) = &tank_profile {
        if breakable && profile.limits.is_none() {
            return Err("--destructibles requires a tank profile with speed limits".into());
        }
        room = room.with_tank(profile.build().map_err(std::io::Error::other)?)?;
    }
    if let Some(path) = target {
        let target = wot_offline_server::target::Definition::read(File::open(path)?)?
            .build()
            .map_err(std::io::Error::other)?;
        let body = tank_profile
            .ok_or("--target requires --tank-profile")?
            .placed(target.pose())
            .and_then(|profile| profile.build())
            .map_err(std::io::Error::other)?;
        room = room.with_target(target, body)?;
    }
    let listener = TcpListener::bind(bind)?;
    eprintln!(
        "Rust development server listening on {}; triangles={count}; protocol=6; gameplay_ready=false",
        listener.local_addr()?
    );
    transport::serve_room(listener, room, Arc::new(AtomicBool::new(false)))?;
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
