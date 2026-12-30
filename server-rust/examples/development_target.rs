//! Place one controlled development target ahead of an explicit tank profile.
//! The spot is dry, nearly level and in clear view of the spawn. This is a
//! development scenario, not a retail spawn or tactical Bot routing.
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
    // A looped patrol of short level legs around the spot; each sample must be
    // dry, nearly level and free of scenery at hull height.
    let clear_leg = |from: Vec3, to: Vec3| {
        let delta = to - from;
        let steps = (delta.length() / 1.5).ceil() as usize;
        let eye = Vec3([0., 1., 0.]);
        let side = Vec3([delta.0[2], 0., -delta.0[0]]) * (1.6 / delta.length());
        (0..=steps).all(|step| {
            let point = from + delta * (step as f64 / steps as f64);
            ground(point.0[0], point.0[2]).is_some_and(|p| p.normal.0[1] > 0.97)
        }) && [side, Vec3::default(), side * -1.]
            .into_iter()
            .all(|offset| {
                matches!(
                    scene.raycast(from + eye + offset, to + eye + offset),
                    Ok(Trace::Clear)
                )
            })
    };
    let mut route = vec![position];
    for (dx, dz) in [(-14., 0.), (-14., 14.), (0., 14.), (14., 14.), (14., 0.)] {
        let (x, z) = (position.0[0] + dx, position.0[2] + dz);
        if let Some(sample) = ground(x, z) {
            let point = Vec3([x, sample.height, z]);
            let last = route[route.len() - 1];
            if clear_leg(last, point) && clear_leg(point, position) {
                route.push(point);
            }
        }
    }
    if route.len() < 3 {
        return Err("no clear dry patrol around the target spot".into());
    }
    route.rotate_left(1);
    let route: Vec<_> = route.iter().map(|p| [p.0[0], p.0[2]]).collect();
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
            "turret_yaw":0.,"gun_pitch":0.},"armor":armor,
        "orders":{"route":route,"halt_seconds":4.}});
    let bytes = serde_json::to_vec(&value)?;
    Definition::read(bytes.as_slice())?
        .build()
        .map_err(std::io::Error::other)?;
    let file = File::options().write(true).create_new(true).open(output)?;
    std::io::Write::write_all(&mut &file, &bytes)?;
    println!(
        "Prepared controlled target at {:?}, {:.1} m from the spawn, patrol {route:?}: {output}",
        position.0,
        (position - Vec3(spawn)).length()
    );
    Ok(())
}
