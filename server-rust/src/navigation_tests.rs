//! Parity with the working Python path search and path following.
use super::*;
use serde_json::Value;

pub(crate) fn corpus() -> Value {
    serde_json::from_str(include_str!("../tests/fixtures/tactics-reference.json")).unwrap()
}

pub(crate) fn number(value: &Value) -> f64 {
    value.as_f64().unwrap_or_else(|| panic!("{value}"))
}

fn point(value: &Value) -> Vec3 {
    Vec3(std::array::from_fn(|axis| number(&value[axis])))
}

pub(crate) fn flat(x: &Value, z: &Value) -> Vec3 {
    Vec3([number(x), 0., number(z)])
}

fn graph(corpus: &Value) -> Graph {
    Graph::read(corpus["graph"].to_string().as_bytes()).unwrap()
}

fn cell(value: &Value) -> Cell {
    let axis = |index: usize| value[index].as_i64().unwrap() as i32;
    (axis(0), axis(1))
}

#[test]
fn searches_and_segment_answers_match_the_adapter() {
    let corpus = corpus();
    let graph = graph(&corpus);
    let shore: Vec<_> = (0..graph.asset.hazards.len())
        .filter(|&index| graph.asset.hazards[index] & SHORE != 0)
        .collect();
    assert_eq!(serde_json::to_value(shore).unwrap(), corpus["shore"]);
    let (mut long, mut detours) = (0, 0);
    for case in corpus["paths"].as_array().unwrap() {
        let [start, goal, near] = ["start", "goal", "near"].map(|name| point(&case[name]));
        let vetoed: Edges = case["vetoed"]
            .as_array()
            .unwrap()
            .iter()
            .map(|pair| (cell(&pair[0]), cell(&pair[1])))
            .collect();
        let path = graph.plan(start, goal, case["centred"] == true, &vetoed);
        let expected = case["path"].as_array().unwrap();
        assert_eq!(path.len(), expected.len(), "{case}");
        for (actual, expected) in path.iter().zip(expected) {
            assert!((*actual - point(expected)).length() < 1e-5, "{case}");
        }
        long += usize::from(path.len() > 4);
        let detour = graph.detour(
            start,
            goal,
            number(&case["side"]),
            &vetoed,
            number(&case["minimum"]),
        );
        assert_eq!(detour.is_none(), case["detour"].is_null(), "{case}");
        if let Some(detour) = detour {
            detours += 1;
            assert!((detour - point(&case["detour"])).length() < 1e-5, "{case}");
        }
        assert_eq!(graph.segment_clear(start, near), case["clear"], "{case}");
        assert_eq!(graph.dry(start, near), case["dry"], "{case}");
        assert_eq!(
            graph.motion_hazard(start, near, MOTION_HAZARDS),
            case["hazard"]
        );
        assert_eq!(
            graph.hull_fits(start, number(&case["yaw"]), [3.5, 1.7]),
            case["fits"]
        );
    }
    assert!(long > 10 && detours > 30, "{long} {detours}");
}

#[test]
fn a_followed_path_selects_the_adapters_points_through_fords_holds_and_contacts() {
    let corpus = corpus();
    let graph = graph(&corpus);
    let (mut fords, mut contacts) = (0, 0);
    for (index, walk) in corpus["walks"].as_array().unwrap().iter().enumerate() {
        let anchor = flat(&walk["anchor"][0], &walk["anchor"][1]);
        let mut follower = Follower::new(-1.);
        for (step, row) in walk["steps"].as_array().unwrap().iter().enumerate() {
            let now = (step + 1) as f64 * 0.25;
            let current = flat(&row[0], &row[1]);
            if !row[6].is_null() {
                contacts += 1;
                follower.report_blocked(&graph, current, flat(&row[6][0], &row[6][1]), now);
            }
            let request = Request {
                current,
                goal: flat(&row[2], &row[3]),
                key: match row[4].as_i64().unwrap() {
                    -1 => Key::Local("advance_contact"),
                    1 => Key::Join(1),
                    gate => Key::Route(gate as usize),
                },
                anchor: (row[4] == 1).then_some(anchor),
                speed: number(&row[7]),
                moving: row[5] == true,
            };
            let target = follower.target(&graph, &request, now);
            let expected = flat(&row[8], &row[9]);
            assert!(
                distance(target, expected) < 1e-5,
                "walk {index} step {step}: {target:?} {expected:?}"
            );
            let delta = target - current;
            let ford = follower.admits_ford(&graph, current, delta.0[0].atan2(delta.0[2]));
            assert_eq!(ford, row[10], "walk {index} step {step}");
            fords += usize::from(ford);
        }
    }
    assert!(fords > 10 && contacts > 30, "{fords} {contacts}");
}

#[test]
fn a_graph_of_another_build_or_without_vehicle_clearance_is_refused() {
    let asset = corpus()["graph"].clone();
    for (field, value) in [
        ("game_version", Value::from("0.9.22.0.1-cn-9999")),
        ("width", 35.into()),
        ("links", Vec::<Value>::new().into()),
        (
            "bake",
            serde_json::json!({"max_grade":0.38,
            "vehicle_half_width":1.7,"edge_clearance_radii":[3.]}),
        ),
    ] {
        let mut changed = asset.clone();
        changed[field] = value;
        assert!(
            Graph::read(changed.to_string().as_bytes()).is_err(),
            "{field}"
        );
    }
}

#[test]
fn every_packaged_graph_is_read_with_grounded_lanes() {
    let mut maps = 0;
    for entry in std::fs::read_dir("../navgraphs").unwrap() {
        let path = entry.unwrap().path();
        if path.file_stem().unwrap() == "manifest" {
            continue;
        }
        let graph = Graph::read(std::fs::File::open(&path).unwrap()).unwrap();
        assert_eq!(path.file_stem().unwrap(), graph.map());
        for team in [1, 2] {
            for lane in &graph.asset.routes[&team.to_string()] {
                assert!(graph.lane(team, &lane.id).unwrap().len() > 1);
            }
        }
        maps += 1;
    }
    assert!(maps > 30, "{maps}");
}
