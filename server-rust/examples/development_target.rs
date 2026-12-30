//! Place one controlled development target ahead of an explicit tank profile.
//! The spot is dry, nearly level and in clear view of the spawn. This is a
//! development scenario, not a retail spawn or a Bot.
use serde_json::{Value, json};
use std::{fs::File, io::BufReader};
use wot_offline_server::{
    collision::{CollisionScene, Trace},
    environment::Environment,
    geometry::{Vec3, World},
    tank,
    target::Definition,
};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args: Vec<_> = std::env::args().skip(1).collect();
    let [profile, armor, collision, environment, output] = args.as_slice() else {
        return Err("usage: development_target <tank profile> <vehicle armour> <collision> <environment> <new output JSON>".into());
    };
    let profile = tank::Definition::read(File::open(profile)?)?;
    let armor: Value = serde_json::from_reader(BufReader::new(File::open(armor)?))?;
    let scene = CollisionScene::new(
        World::read(BufReader::new(File::open(collision)?))?,
        Some(Environment::read(File::open(environment)?)?),
    )?;
    let spawn = profile
        .initial
        .construction
        .core_motion
        .center
        .map(f64::from);
    let eye = Vec3([spawn[0], spawn[1] + 1., spawn[2]]);
    let ground = |x: f64, z: f64| {
        let sample = scene.environment()?.query(x, z).ok()?;
        let dry = sample.water_depth.is_none_or(|depth| depth <= 0.);
        sample.terrain.filter(|_| dry)
    };
    let place = |x: f64, z: f64| {
        let center = ground(x, z).filter(|p| p.normal.0[1] > 0.995)?;
        // Stay clear of dips and scenery below the hull corners.
        for (dx, dz) in [(-1.5, -1.5), (1.5, -1.5), (-1.5, 1.5), (1.5, 1.5)] {
            let corner = ground(x + dx, z + dz)?;
            if (corner.height - center.height).abs() > 0.2 {
                return None;
            }
        }
        for (dx, dy) in [(0., 0.5), (0., 1.5), (-1., 1.), (1., 1.)] {
            let point = Vec3([x + dx, center.height + dy, z]);
            if !matches!(scene.raycast(eye, point), Ok(Trace::Clear)) {
                return None;
            }
        }
        Some((Vec3([x, center.height, z]), center.normal))
    };
    let (position, normal) = (0..=12)
        .flat_map(|step| (0..=8).map(move |side| (step, side)))
        .find_map(|(step, side)| {
            let lateral = f64::from((side + 1) / 2) * if side % 2 == 0 { 4. } else { -4. };
            place(spawn[0] + lateral, spawn[2] + 40. + f64::from(step) * 5.)
        })
        .ok_or("no clear dry level target spot ahead of the spawn")?;
    // Show the front and one side to the spawn, resting on the terrain plane.
    let yaw = 150f64.to_radians();
    let (sine, cosine) = yaw.sin_cos();
    let [nx, ny, nz] = normal.0;
    let pitch = ((nx * sine + nz * cosine) / ny).atan();
    let roll =
        -((nx * cosine - nz * sine) / (ny * ny + (nx * sine + nz * cosine).powi(2)).sqrt()).atan();
    let value = json!({"format":"wot-development-target-v1",
        "state_scope":"controlled_development_scenario",
        "map_identity":profile.map_identity,"selection":profile.selection,
        "pose":{"position":position,"yaw":yaw,"pitch":pitch,"roll":roll,
            "turret_yaw":0.,"gun_pitch":0.},"armor":armor});
    let bytes = serde_json::to_vec(&value)?;
    Definition::read(bytes.as_slice())?
        .build()
        .map_err(std::io::Error::other)?;
    let file = File::options().write(true).create_new(true).open(output)?;
    std::io::Write::write_all(&mut &file, &bytes)?;
    println!(
        "Prepared controlled target at {:?}, {:.1} m from the spawn: {output}",
        position.0,
        (position - Vec3(spawn)).length()
    );
    Ok(())
}
