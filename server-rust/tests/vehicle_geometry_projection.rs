use serde::Deserialize;
use serde_json::{Value, json};
use wot_offline_server::vehicle_modes::{
    self, DescriptorGeometry, GeometryProjection, ModeDescriptor,
};

#[derive(Deserialize)]
struct Case {
    geometry: DescriptorGeometry,
    has_siege_mode: bool,
    body_height: f64,
    clearance: f64,
    result: GeometryProjection,
}

#[derive(Deserialize)]
struct References {
    format: String,
    cases: Vec<Case>,
}

fn descriptor(has_siege_mode: bool) -> ModeDescriptor {
    ModeDescriptor {
        vehicle_name: "ussr:R11_MS-1".into(),
        weight_kg: 4759.,
        has_siege_mode,
        hull_aiming: Value::Null,
    }
}

fn check(references: References) {
    assert_eq!(references.format, "wot-vehicle-geometry-projection-v1");
    assert!(!references.cases.is_empty());
    for (i, case) in references.cases.into_iter().enumerate() {
        let cfg = json!({"chassis": {"bodyHeight": case.body_height, "clearance": case.clearance}});
        let actual = case
            .geometry
            .project(&cfg, &descriptor(case.has_siege_mode))
            .unwrap();
        assert_eq!(
            actual.hull_size.map(f32::to_bits),
            case.result.hull_size.map(f32::to_bits),
            "size case {i}"
        );
        assert_eq!(
            actual.hull_box_offset_z.to_bits(),
            case.result.hull_box_offset_z.to_bits(),
            "offset case {i}"
        );
        assert_eq!(
            actual.turret_top_position.map(f32::to_bits),
            case.result.turret_top_position.map(f32::to_bits),
            "top case {i}"
        );
        assert_eq!(
            actual.turret_top_width.to_bits(),
            case.result.turret_top_width.to_bits(),
            "width case {i}"
        );
    }
}

#[test]
fn included_geometry_matches_original_bytecode_with_native_vector_operations() {
    check(
        serde_json::from_slice(include_bytes!(
            "fixtures/geometry-projection-reference.json"
        ))
        .unwrap(),
    );
}

#[test]
fn selected_ms1_loader_bounds_reach_the_original_geometry_projection() {
    // Installed chassis/hull/turret resources, fresh and cached BSP paths.
    // Expected projection uses the original CPython bytecode and native vector
    // arithmetic with explicitly selected shared development-model dimensions.
    check(
        serde_json::from_slice(include_bytes!(
            "fixtures/ms1-loader-geometry-reference.json"
        ))
        .unwrap(),
    );
}

#[test]
#[ignore = "requires WOT_0922_GEOMETRY_PROJECTION_CORPUS from audit_vehicle_geometry_projection_0922.py"]
fn pinned_geometry_matches_original_bytecode_with_native_vector_operations() {
    let path = std::env::var_os("WOT_0922_GEOMETRY_PROJECTION_CORPUS")
        .expect("set WOT_0922_GEOMETRY_PROJECTION_CORPUS");
    check(serde_json::from_reader(std::fs::File::open(path).unwrap()).unwrap());
}

#[test]
fn expanded_modes_recompute_height_and_clearance_from_each_selected_mode() {
    let references: References = serde_json::from_slice(include_bytes!(
        "fixtures/geometry-projection-reference.json"
    ))
    .unwrap();
    let geometry = &references.cases[0].geometry;
    let original: Value =
        serde_json::from_slice(include_bytes!("fixtures/vehicle-modes-golden.json")).unwrap();
    let case = &original["modes"][0]["input"];
    let mut desc = descriptor(true);
    desc.hull_aiming = case["descriptor"]["hull_aiming"].clone();
    let mut cfg = case["configuration"].clone();
    cfg["modes"] = json!({"siegeMode": {"chassis": {"bodyHeight": 0.2, "clearance": 0.01}}});
    let before = cfg.clone();
    let result = vehicle_modes::configure_modes_from_bounds(&cfg, &desc, geometry, 1.).unwrap();
    assert_eq!(
        result["modes"]["siegeMode"]["hullSize"][1],
        json!(f64::from(0.2_f32))
    );
    assert_ne!(
        result["modes"]["normal"]["turretTopPos"],
        result["modes"]["siegeMode"]["turretTopPos"]
    );
    assert_eq!(cfg, before);
}
