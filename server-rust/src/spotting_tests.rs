//! Working spotting/foliage references, the original tree fall, then one
//! felled crown which hides a target behind it.
use super::*;
use crate::{
    destructibles::Destructibles,
    tank::{Definition as Profile, handling_tests::instance_scene},
};
use serde_json::{Value, json};

#[derive(Deserialize)]
struct Crown {
    center: Vec3,
    half_axes: [Vec3; 3],
}

#[derive(Deserialize)]
struct Pair {
    observer: Vec3,
    target: Vec3,
    fired: bool,
    bonus: f64,
}

#[derive(Deserialize)]
struct Cover {
    bushes: Vec<Bush>,
    crowns: Vec<Crown>,
    cases: Vec<Pair>,
}

#[derive(Deserialize)]
struct Range {
    view_range: f64,
    camouflage: [f64; 2],
    shot_factor: f64,
    speed: f64,
    foliage: f64,
    fired: bool,
    distance: f64,
}

#[derive(Deserialize)]
struct Moment {
    frames: usize,
    corners: [Vec3; 2],
}

#[derive(Deserialize)]
struct Tumble {
    position: Vec3,
    axes: [Vec3; 3],
    fall: FallParameters,
    bounds: [Vec3; 2],
    yaw: f64,
    limit: f64,
    speed: f64,
    poses: Vec<Moment>,
}

#[derive(Deserialize)]
struct Reference {
    #[allow(dead_code)]
    source: String,
    cover: Vec<Cover>,
    ranges: Vec<Range>,
    falls: Vec<Tumble>,
}

fn reference() -> Reference {
    serde_json::from_slice(include_bytes!("../tests/fixtures/spotting-reference.json")).unwrap()
}

fn field(bushes: Vec<Bush>) -> Foliage {
    Foliage::build(Asset {
        format: "offline-lan-0922-foliage".into(),
        version: 4,
        game_version: "0.9.22.0.1-cn-1513".into(),
        map: profile().map_identity.map,
        instances: bushes,
        fallen_trees: Vec::new(),
    })
    .unwrap()
}

fn profile() -> Profile {
    Profile::read(include_bytes!("../tests/fixtures/controlled-ms1-profile.json").as_slice())
        .unwrap()
}

#[test]
fn cover_and_detection_match_the_working_adapter() {
    let reference = reference();
    for scene in reference.cover {
        let mut map = field(scene.bushes);
        map.fallen = scene
            .crowns
            .into_iter()
            .map(|crown| {
                let crown = OrientedBox {
                    center: crown.center,
                    half_axes: crown.half_axes,
                };
                ([Vec3::default(); 2], crown)
            })
            .collect();
        for case in scene.cases {
            let bonus = map.bonus(case.observer, case.target, case.fired);
            assert!((bonus - case.bonus).abs() < 1e-12, "{bonus} {}", case.bonus);
        }
    }
    for case in reference.ranges {
        let vehicle = Sight {
            view_range: case.view_range,
            camouflage: case.camouflage,
            shot_factor: case.shot_factor,
        };
        let seen = Seen {
            position: Vec3::default(),
            speed: case.speed,
            fired: case.fired,
        };
        let distance = vehicle.detection_distance(&vehicle, &seen, case.foliage);
        assert!((distance - case.distance).abs() < 1e-9);
    }
}

#[test]
fn trees_fall_as_the_original_animator_moves_them() {
    for case in reference().falls {
        let trunk = Trunk {
            position: case.position,
            axes: case.axes,
            fall: case.fall,
        };
        let mut map = field(Vec::new());
        let fall = Fall::new(trunk, case.yaw, case.limit, case.speed);
        map.fallen.push((case.bounds, fall.volume(case.bounds)));
        map.falling.push((0, fall));
        let mut frames = 0;
        for moment in &case.poses {
            while frames < moment.frames {
                map.advance(1. / 30.);
                frames += 1;
            }
            let crown = map.fallen().next().unwrap();
            for (sign, corner) in [-1., 1.].into_iter().zip(moment.corners) {
                let actual = crown
                    .half_axes
                    .iter()
                    .fold(crown.center, |sum, half| sum + *half * sign);
                assert!((actual - corner).length() < 1e-6, "{actual:?} {corner:?}");
            }
        }
        assert!(map.falling.is_empty());
    }
}

const TANK: Sight = Sight {
    view_range: 300.,
    camouflage: [0.2, 0.3],
    shot_factor: 0.5,
};

fn at(x: f64, z: f64) -> Vec3 {
    Vec3([x, 0., z])
}

fn sees(scene: &CollisionScene, target: Vec3, fired: bool) -> bool {
    let seen = Seen {
        position: target,
        speed: 0.,
        fired,
    };
    detects(scene, (&TANK, at(0., -90.)), (&TANK, seen))
}

/// One tree at the origin and a wall far to the side.
fn grove() -> CollisionScene {
    let wall = |x: f32| ([x, -1., -20., x, -1., 20., x, 9., 20.], 7, 0x6f00);
    let tree: Value = json!({"chunk_id":9,"item_index":1,"position":[0.,0.,0.],
        "axes":[[1.,0.,0.],[0.,1.,0.],[0.,0.,1.]],"fall":[1500.,8.,0.3,4000.,600.,60.,0.2]});
    let trees = json!({"format":"wot-destructibles-v2","map_identity":profile().map_identity,
        "items":[],"trees":[tree],"unit_vehicle_mass_kg":35000.,
        "shell_through_health":19,"shell_piercing_loss":25.});
    let mut foliage = field(Vec::new());
    foliage
        .crowns
        .insert((9, 1), ([Vec3([-3., 2., -3.]), Vec3([3., 10., 3.])], None));
    instance_scene(&profile(), &[wall(60.)])
        .with_destructibles(
            Destructibles::read(serde_json::to_vec(&trees).unwrap().as_slice()).unwrap(),
        )
        .unwrap()
        .with_foliage(foliage)
        .unwrap()
}

fn fell(scene: &mut CollisionScene) {
    let axis = |x, y, z| Vec3([x, y, z]);
    scene.crush(&crate::destructibles::Hull {
        shape: OrientedBox {
            center: at(-1., 0.),
            half_axes: [axis(0., 0., -1.), axis(0., 1., 0.), axis(2., 0., 0.)],
        },
        travel: at(0.1, 0.),
        mass_kg: 5000.,
        speed: 6.,
        drive: None,
    });
    for _ in 0..300 {
        scene.advance_foliage(1. / 30.);
    }
}

#[test]
fn only_a_felled_tree_hides_what_is_behind_it() {
    let mut scene = grove();
    // Eye 2 m, check point 1.5 m: the ray passes under the standing crown and
    // through the trunk. The crown then falls toward +X, beside that line.
    let behind = at(0., 110.);
    let beyond = at(12., 100.);
    assert!(sees(&scene, behind, false) && sees(&scene, beyond, false));
    fell(&mut scene);
    let crown = scene.foliage().unwrap().fallen().next().unwrap();
    assert!((crown.center.0[0] - 6.).abs() < 0.6, "{crown:?}");
    assert!(crown.center.0[1].abs() < 1.5, "{crown:?}");
    let through =
        |scene: &CollisionScene, fired| scene.foliage().unwrap().bonus(at(0., -90.), beyond, fired);
    assert_eq!(through(&scene, false), FOLIAGE_PER_VOLUME);
    // 190 m: 300 - 250 * 0.3 = 225 m in the open, 187.5 m behind the crown.
    assert!(!sees(&scene, beyond, false));
    // A shot halves the vehicle's own camouflage, not the cover of far leaves.
    assert!(sees(&scene, beyond, true));
    assert_eq!(through(&scene, true), FOLIAGE_PER_VOLUME);
    assert!(sees(&scene, behind, false));
    // A new round stands the tree up again.
    scene.restore();
    assert_eq!(scene.foliage().unwrap().fallen().count(), 0);
    assert!(sees(&scene, beyond, false));
}

#[test]
fn walls_block_sight_beyond_fifty_metres_and_memory_outlives_it() {
    let scene = grove();
    let look = |from: Vec3, to: Vec3| {
        let seen = Seen {
            position: to,
            speed: 5.,
            fired: false,
        };
        detects(&scene, (&TANK, from), (&TANK, seen))
    };
    assert!(!look(at(20., 0.), at(80., 0.)));
    assert!(look(at(35., 0.), at(80., 0.)));
    let mut contact = Contact::default();
    contact.observe(0., |fired| !fired);
    contact.observe(0.4, |_| panic!("sampled too early"));
    assert!(contact.known(9.9) && !contact.known(10.));
    contact.fired(0.5);
    contact.observe(1., |fired| fired);
    assert!(contact.known(10.9));
    contact.observe(1.5, |fired| fired);
    assert!(!contact.known(11.));
}

#[test]
fn a_falling_tree_rests_on_the_scenery() {
    // The profile's test map is flat; a wall holds the trunk above the ground.
    let scene = grove();
    let flat = fall_limit(&scene, at(0., 0.), 10., FRAC_PI_2);
    assert!((flat - (FRAC_PI_2 - 0.0628319)).abs() < 0.05, "{flat}");
    let held = fall_limit(&scene, at(55., 0.), 10., FRAC_PI_2);
    assert!(held < 1. && held > 0.4, "{held}");
}

/// Native answers for the trees of one exported map, recorded in the client as
/// `[chunk, item, yaw, limit]`. Both files stay local.
#[test]
#[ignore = "requires a local export and a native capture"]
fn fall_limits_match_the_native_client() {
    let root = std::env::var("WOT_0922_EXPORT_ROOT").unwrap();
    let map = std::env::var("WOT_0922_EXPORT_MAP").unwrap();
    let open = |name: String| std::fs::File::open(format!("{root}/{name}")).unwrap();
    let scene = CollisionScene::new(
        crate::geometry::World::read(open(format!("{map}.wotcoll"))).unwrap(),
        Some(
            crate::environment::Environment::read(open(format!("environment/{map}.json"))).unwrap(),
        ),
    )
    .unwrap();
    let foliage =
        Foliage::read(std::fs::File::open(format!("../foliage/{map}.json")).unwrap()).unwrap();
    let export: Value = serde_json::from_reader(open(format!("{map}.destructibles.json"))).unwrap();
    let mut feet = BTreeMap::new();
    for tree in export["trees"].as_array().unwrap() {
        let id = |name: &str| tree[name].as_u64().unwrap() as u32;
        let foot: Vec3 = serde_json::from_value(tree["position"].clone()).unwrap();
        feet.insert((id("chunk_id"), id("item_index")), foot);
    }
    let captured: Vec<(u32, u32, f64, f64)> =
        serde_json::from_reader(open("fall-limits.json".into())).unwrap();
    let mut errors: Vec<_> = captured
        .iter()
        .filter_map(|&(chunk, item, yaw, limit)| {
            let foot = *feet.get(&(chunk, item))?;
            let [low, high] = foliage.crowns.get(&(chunk, item))?.0;
            let ours = fall_limit(&scene, foot, high.0[1] - low.0[1], yaw);
            Some(((ours - limit).abs(), chunk, item, yaw, limit, ours))
        })
        .collect();
    errors.sort_by(|a, b| a.0.total_cmp(&b.0));
    let at = |share: f64| errors[((errors.len() - 1) as f64 * share) as usize];
    println!(
        "{} trees: {:?} {:?} {:?}",
        errors.len(),
        at(0.5),
        at(0.9),
        at(1.)
    );
    let close = errors.iter().filter(|error| error.0 < 0.001).count();
    println!("{close} within 0.001");
    assert!(close as f64 > 0.95 * errors.len() as f64);
}

#[test]
fn still_devices_wait_and_skills_leave_with_their_carriers() {
    let carriers = |rows: &[(Extra, f64)]| rows.iter().copied().collect();
    let vehicle = Definition {
        view_range: 400.,
        camouflage: [0.2, 0.3],
        paint: 0.,
        shot_factor: 0.5,
        stereoscope: Some(StillDevice {
            value: 480.,
            delay_seconds: 3.,
        }),
        net: Some(StillDevice {
            value: 0.1,
            delay_seconds: 3.,
        }),
        view_skills: vec![
            carriers(&[(Extra::Commander, 1.02)]),
            carriers(&[(Extra::Radioman1, 1.03), (Extra::Radioman2, 1.01)]),
        ],
        camouflage_skill: carriers(&[(Extra::Commander, 0.1), (Extra::Driver, 0.2)]),
    };
    vehicle.validate().unwrap();
    let near = |sight: Sight, view: f64, camouflage: [f64; 2]| {
        assert!((sight.view_range - view).abs() < 1e-9, "{sight:?}");
        for (actual, expected) in sight.camouflage.into_iter().zip(camouflage) {
            assert!((actual - expected).abs() < 1e-12, "{sight:?}");
        }
    };
    let mut still = Stillness::default();
    still.observe(10., 0.4);
    still.observe(12., 0.);
    assert_eq!(vehicle.still_devices(still.seconds(12.9)), [Some(false); 2]);
    near(vehicle.sight(2.9, 1., |_| false), 400., [0.2, 0.3]);
    let painted = Definition {
        paint: 0.04,
        ..vehicle.clone()
    };
    near(painted.sight(0., 1., |_| false), 400., [0.24, 0.34]);
    let crew = |name| matches!(name, Extra::Commander | Extra::Driver);
    near(painted.sight(0., 1., crew), 400. / 1.02, [0.18, 0.25]);
    assert_eq!(vehicle.still_devices(still.seconds(13.)), [Some(true); 2]);
    near(vehicle.sight(3., 0.5, |_| false), 240., [0.2, 0.4]);
    still.observe(14., 0.6);
    assert_eq!(still.seconds(14.), 0.);
    let out = |name| matches!(name, Extra::Commander | Extra::Radioman1);
    near(
        vehicle.sight(3., 1., out),
        480. / 1.02 * 1.01 / 1.03,
        [0.18, 0.37],
    );
    let device = Definition {
        view_skills: vec![carriers(&[(Extra::Gun, 1.1)])],
        ..vehicle.clone()
    };
    let weaker = Definition {
        view_skills: vec![carriers(&[(Extra::Commander, 0.9)])],
        ..vehicle
    };
    assert!(device.validate().is_err() && weaker.validate().is_err());
}
