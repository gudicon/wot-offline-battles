use serde::Deserialize;
use wot_offline_server::chassis::{ContactRay, QueryHit};

#[derive(Deserialize)]
struct Corpus {
    format: String,
    cases: Vec<Case>,
}
#[derive(Deserialize)]
struct Case {
    center: [f32; 3],
    mount: [f32; 3],
    up: [f32; 3],
    radius: f32,
    extension: f32,
    normal: [f32; 3],
    distance: f32,
    start_bits: [u32; 3],
    direction_bits: [u32; 3],
    nominal_end_bits: [u32; 3],
    nominal_distance_bits: u32,
    query_distance_bits: u32,
    active: bool,
    contact_bits: Option<[u32; 9]>,
}

fn check(bytes: &[u8]) {
    let corpus: Corpus = serde_json::from_slice(bytes).unwrap();
    assert_eq!(corpus.format, "wot-track-contact-reference-v1");
    for (index, c) in corpus.cases.into_iter().enumerate() {
        let ray = ContactRay::new(c.center, c.mount, c.up, c.radius, c.extension).unwrap();
        assert_eq!(
            ray.start.map(f32::to_bits),
            c.start_bits,
            "case {index} start"
        );
        assert_eq!(
            ray.direction.map(f32::to_bits),
            c.direction_bits,
            "case {index} direction"
        );
        assert_eq!(
            ray.nominal_end.map(f32::to_bits),
            c.nominal_end_bits,
            "case {index} end"
        );
        assert_eq!(
            ray.nominal_distance.to_bits(),
            c.nominal_distance_bits,
            "case {index} nominal"
        );
        assert_eq!(
            ray.query_distance.to_bits(),
            c.query_distance_bits,
            "case {index} query"
        );
        let contact = ray
            .resolve_final(QueryHit {
                distance: c.distance,
                normal: c.normal,
                other_body: None,
            })
            .unwrap();
        assert_eq!(contact.is_some(), c.active, "case {index} active");
        if let Some(contact) = contact {
            let bits: Vec<_> = contact
                .point_a
                .into_iter()
                .chain(contact.point_b)
                .chain(contact.normal)
                .map(f32::to_bits)
                .collect();
            assert_eq!(bits, c.contact_bits.unwrap(), "case {index} projection");
        }
    }
}

#[test]
fn included_native_track_contact_geometry() {
    check(include_bytes!("fixtures/track-contact-native.json"));
}

#[test]
#[ignore = "requires WOT_0922_TRACK_CONTACT_CORPUS from audit_native_track_contact_0922.py"]
fn native_track_contact_geometry_bits() {
    check(&std::fs::read(std::env::var("WOT_0922_TRACK_CONTACT_CORPUS").unwrap()).unwrap());
}
