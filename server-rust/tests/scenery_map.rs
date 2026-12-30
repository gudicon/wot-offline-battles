//! Complete tanks driven at authored objects of the exported map. Needs local
//! exports, so ordinary CI covers the same contact with synthetic faces only.
use std::{
    collections::BTreeMap,
    fs::File,
    path::PathBuf,
    time::{Duration, Instant},
};
use wot_offline_server::{
    collision::{CollisionHit, CollisionScene, Trace},
    environment::Environment,
    geometry::{Vec3, World},
    shot_geometry::Pose,
    tank::Definition,
};

const HALF_WIDTH: f64 = 0.8858;
const BACK: f64 = -1.5735;
const FRONT: f64 = 1.8946;

fn pose(position: Vec3, yaw: f64) -> Pose {
    Pose {
        position,
        yaw,
        pitch: 0.,
        roll: 0.,
        turret_yaw: 0.,
        gun_pitch: 0.,
    }
}

/// Horizontal centre and half diagonal of one exported instance.
fn footprint(raw: &[u8], object: &serde_json::Value) -> ([f64; 2], f64) {
    let word = |at: usize| <[u8; 4]>::try_from(&raw[at..at + 4]).unwrap();
    let records = 20 + u32::from_le_bytes(word(16)) as usize;
    let [first, count] =
        ["first_triangle", "triangle_count"].map(|key| object[key].as_u64().unwrap() as usize);
    let edges = [0, 2].map(|axis| {
        (first..first + count)
            .flat_map(|face| (0..3).map(move |vertex| records + face * 44 + vertex * 12))
            .map(|vertex| f64::from(f32::from_le_bytes(word(vertex + axis * 4))))
            .fold([f64::MAX, f64::MIN], |[low, high], v| {
                [low.min(v), high.max(v)]
            })
    });
    let [x, z] = edges.map(|[low, high]| (high - low) / 2.);
    (edges.map(|[low, high]| (low + high) / 2.), x.hypot(z))
}

/// Deepest steep face between the hull centre and a dense footprint outline.
fn penetration(scene: &CollisionScene, pose: &Pose) -> f64 {
    let up = pose.vector(Vec3([0., 1.1, 0.]));
    let outline = (0..=8).flat_map(|i| {
        let (x, z) = (
            HALF_WIDTH * (f64::from(i) / 4. - 1.),
            BACK + (FRONT - BACK) * f64::from(i) / 8.,
        );
        [[x, BACK], [x, FRONT], [-HALF_WIDTH, z], [HALF_WIDTH, z]]
    });
    outline
        .map(|[x, z]| {
            let start = pose.position + up;
            let end = start + pose.vector(Vec3([x, 0., z]));
            match scene.vehicle_raycast(start, end) {
                Ok(Trace::Hit {
                    hit: CollisionHit::AuthoredStatic { hit },
                }) if hit.normal.0[1] < 0.3 => {
                    let flat = hit.normal.0[0].hypot(hit.normal.0[2]).max(1e-9);
                    let past = end - hit.position;
                    -(past.0[0] * hit.normal.0[0] + past.0[2] * hit.normal.0[2]) / flat
                }
                _ => 0.,
            }
        })
        .fold(0., f64::max)
}

#[test]
#[ignore = "requires WOT_0922_EXPORT_ROOT with the v3 collision export"]
fn tanks_driven_at_map_objects_do_not_enter_them() {
    let root = PathBuf::from(std::env::var("WOT_0922_EXPORT_ROOT").unwrap());
    let open = |name: &str| File::open(root.join(name)).unwrap();
    let world = World::read(open("38_mannerheim_line.wotcoll")).unwrap();
    let environment = Environment::read(open("environment/38_mannerheim_line.json")).unwrap();
    let scene = CollisionScene::new(world, Some(environment)).unwrap();
    let profile = Definition::read(open("selected-ms1-lan-profile.json")).unwrap();
    let raw = std::fs::read(root.join("38_mannerheim_line.wotcoll")).unwrap();
    let manifest: serde_json::Value =
        serde_json::from_reader(open("38_mannerheim_line.wotcoll.json")).unwrap();
    let mut chosen: BTreeMap<String, usize> = BTreeMap::new();
    let (mut runs, mut stopped, mut deep) = (0, 0, Vec::new());
    let (mut steps, mut spent) = (0_u32, Duration::ZERO);
    for object in manifest["instances"].as_array().unwrap() {
        let name = object["resource"]
            .as_str()
            .unwrap()
            .rsplit('/')
            .next()
            .unwrap();
        if ![
            "Stones", "Pillbox", "Bunker", "base", "Teeth", "GerG", "Cupola", "Logs1",
        ]
        .iter()
        .any(|part| name.contains(part))
        {
            continue;
        }
        let count = chosen.entry(name.into()).or_default();
        *count += 1;
        if *count > 3 {
            continue;
        }
        let ([x, z], radius) = footprint(&raw, object);
        for quarter in 0..4 {
            let yaw = f64::from(quarter) * std::f64::consts::FRAC_PI_2 + 0.3;
            let distance = radius + 5.;
            let (px, pz) = (x - yaw.sin() * distance, z - yaw.cos() * distance);
            let Ok(sample) = scene.environment().unwrap().query(px, pz) else {
                continue;
            };
            let Some(ground) = sample
                .terrain
                .filter(|_| sample.water_depth.is_none_or(|depth| depth <= 0.))
            else {
                continue;
            };
            let start = pose(Vec3([px, ground.height + 0.1, pz]), yaw);
            if ground.normal.0[1] < 0.95 || penetration(&scene, &start) > 0. {
                continue;
            }
            let template = profile.clone().placed(start).unwrap().build().unwrap();
            let mut tank = template.start(1, 1);
            tank.input(1, 1, 1, 1, true).unwrap();
            runs += 1;
            let mut worst = (0., 0, start);
            for step in 0..500 {
                let clock = Instant::now();
                assert_eq!(tank.advance(&scene, 10_000), None, "{name} {quarter}");
                spent += clock.elapsed();
                steps += 1;
                let now = tank.pose();
                let depth = penetration(&scene, &now);
                if depth > worst.0 {
                    worst = (depth, step, now);
                }
            }
            let velocity = tank.velocity().0;
            let speed = velocity[0].hypot(velocity[2]);
            stopped += usize::from(speed < 0.5);
            println!(
                "{name} {quarter}: speed {speed:.2} deepest {:.3} at {}",
                worst.0, worst.1
            );
            if worst.0 > 0.3 {
                deep.push(format!("{name} {quarter}: {worst:?}"));
            }
        }
    }
    println!(
        "{runs} runs, {stopped} stopped, {:?} per step",
        spent / steps
    );
    assert!(runs > 20 && stopped > 5);
    assert!(deep.is_empty(), "{deep:#?}");
}
