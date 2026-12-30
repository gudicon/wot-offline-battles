//! Replays laws captured from the working Python combat_rules.
use serde::Deserialize;
use wot_offline_server::{
    armor::{Face, Hit, Material, Power, Shell, blast, faces_hit, resolve},
    geometry::Vec3,
};

#[derive(Deserialize)]
struct Plate {
    distance: f64,
    angle_cos: f64,
    component: usize,
    kind: u32,
    material: Option<Material>,
}
#[derive(Deserialize)]
struct Expected {
    verdict: String,
    distance: f64,
    accumulated_loss: f64,
    effective_armor: f64,
    piercing: f64,
}
#[derive(Deserialize)]
struct ContactCase {
    shell: Shell,
    base: f64,
    loss: f64,
    hits: Vec<Plate>,
    contact: Option<Expected>,
}
#[derive(Deserialize)]
struct RangeCase {
    piercing: [f64; 2],
    distance: f64,
    result: f64,
}
#[derive(Deserialize)]
struct Burst {
    damage: u32,
    distance: f64,
    point: Vec3,
}
#[derive(Deserialize)]
struct BlastCase {
    shell: Shell,
    burst: Vec3,
    start: Vec3,
    end: Vec3,
    rolled: f64,
    hits: Vec<Plate>,
    contact: Option<Burst>,
}
#[derive(Deserialize)]
struct Corpus {
    contacts: Vec<ContactCase>,
    ranges: Vec<RangeCase>,
    blasts: Vec<BlastCase>,
}

fn corpus() -> Corpus {
    serde_json::from_slice(include_bytes!("fixtures/armor-reference.json")).unwrap()
}

fn hits(plates: &[Plate]) -> Vec<Hit> {
    plates
        .iter()
        .map(|p| Hit {
            distance: p.distance,
            angle_cos: p.angle_cos,
            normal: Vec3([0., 0., -1.]),
            component: p.component,
            kind: p.kind,
            material: p.material,
        })
        .collect()
}

fn close(actual: f64, expected: f64) {
    assert!(
        (actual - expected).abs() <= 1e-9 * expected.abs().max(1.),
        "{actual} != {expected}"
    );
}

#[test]
fn plates_ricochets_screens_and_jets_match_working_python_source() {
    let corpus = corpus();
    assert_eq!(corpus.contacts.len(), 320);
    for (index, case) in corpus.contacts.iter().enumerate() {
        assert!(case.shell.valid());
        let power = Power {
            base: case.base,
            loss: case.loss,
        };
        let contact = resolve(&case.shell, power, &hits(&case.hits));
        assert_eq!(contact.is_some(), case.contact.is_some(), "case {index}");
        let (Some(actual), Some(expected)) = (contact, &case.contact) else {
            continue;
        };
        assert_eq!(
            serde_json::to_value(actual.verdict).unwrap(),
            expected.verdict,
            "case {index}"
        );
        close(actual.hit.distance, expected.distance);
        close(actual.accumulated_loss, expected.accumulated_loss);
        close(actual.effective_armor, expected.effective_armor);
        close(actual.piercing, expected.piercing);
    }
    for case in &corpus.ranges {
        let mut shell = corpus.contacts[0].shell;
        shell.piercing = case.piercing;
        close(shell.piercing_at(case.distance, 720.), case.result);
    }
}

#[test]
fn explosive_blast_matches_working_python_source() {
    let corpus = corpus();
    assert_eq!(corpus.blasts.len(), 160);
    for (index, case) in corpus.blasts.iter().enumerate() {
        let actual = blast(
            &case.shell,
            case.burst,
            case.start,
            case.end,
            &hits(&case.hits),
            case.rolled,
        );
        assert_eq!(actual.is_some(), case.contact.is_some(), "case {index}");
        if let (Some(actual), Some(expected)) = (actual, &case.contact) {
            assert_eq!(actual.damage, expected.damage, "case {index}");
            close(actual.distance, expected.distance);
            for axis in 0..3 {
                close(actual.point.0[axis], expected.point.0[axis]);
            }
        }
    }
}

#[test]
fn segment_test_is_two_sided_ordered_and_merges_only_doubled_faces() {
    let face = |z: f64, kind, flip: bool| {
        let (a, b, c) = (Vec3([-1., -1., z]), Vec3([1., -1., z]), Vec3([0., 1., z]));
        Face {
            vertices: if flip { [a, c, b] } else { [a, b, c] },
            kind,
        }
    };
    let faces = [
        face(3., 2, true),
        face(1., 1, false),
        face(1.0001, 1, false), // One doubled face.
        face(1.0001, 4, false), // Another material at the same place.
        face(9., 1, false),     // Behind the segment end.
        face(-1., 1, false),    // Behind the origin.
    ];
    let found = faces_hit(&faces, Vec3::default(), Vec3([0., 0., 1.]), 5.);
    let summary: Vec<_> = found.iter().map(|hit| (hit.0, hit.3)).collect();
    assert_eq!(summary, [(1., 1), (1.0001, 4), (3., 2)]);
    for (_, cosine, normal, _) in found {
        assert_eq!(cosine, 1.);
        assert_eq!(normal, Vec3([0., 0., -1.]));
    }
}
