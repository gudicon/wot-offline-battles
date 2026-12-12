use std::env;
use std::fs::File;
use std::net::TcpListener;
use std::process::ExitCode;
use std::sync::{Arc, atomic::AtomicBool};
use wot_offline_server::{geometry::World, transport};

fn run() -> Result<(), Box<dyn std::error::Error>> {
    let mut args = env::args().skip(1);
    let mut bind = "127.0.0.1:28783".to_owned();
    let mut collision = None;
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--bind" => bind = args.next().ok_or("--bind requires an address")?,
            "--collision" => collision = Some(args.next().ok_or("--collision requires a path")?),
            "--help" | "-h" => {
                println!(
                    "wot-offline-server --collision <WOTCOLL1 file> [--bind 127.0.0.1:28783]\n\
                    Development protocol 6: rooms and static/ballistic queries.\n\
                    This build cannot run a complete WoT battle or accept the stock protocol-5 mod."
                );
                return Ok(());
            }
            _ => return Err(format!("unknown argument: {arg}").into()),
        }
    }
    let collision =
        collision.ok_or("--collision is required; an absent map is not an empty world")?;
    let world = World::read(File::open(collision)?)?;
    let count = world.triangle_count();
    let listener = TcpListener::bind(bind)?;
    eprintln!(
        "Rust development server listening on {}; triangles={count}; protocol=6; gameplay_ready=false",
        listener.local_addr()?
    );
    transport::serve(listener, world, Arc::new(AtomicBool::new(false)))?;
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
