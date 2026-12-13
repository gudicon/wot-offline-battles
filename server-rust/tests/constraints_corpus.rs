//! All prepared buckets against the original callback-free #1513 executor.
use serde::Deserialize;
use wot_offline_server::solver::gimlet::Gimlet;
use wot_offline_server::solver::helpers::Anchor;
use wot_offline_server::solver::rail::{Rail, RailMaterial, select_material};
use wot_offline_server::{
    body::lifecycle::ForceBuffers,
    solver::{
        BodyAccumulator, Limits, Row,
        callbacks::{ImpulseSource, ReportGroup, Track, TrackChassis},
        friction::{FrictionLink, PairFrictionRow, SurfaceFrictionRow},
        passes::TrackPhaseState,
        passes::{ConstraintRow, PassSettings},
        split::{SplitRow, SplitSurfaceRow},
        surface::SurfaceRow,
    },
};

#[derive(Deserialize)]
struct NativeRow {
    kind: String,
    body_a: usize,
    body_b: usize,
    coefficients: Vec<f32>,
    response: Vec<f32>,
    rhs: f32,
    feedback: f32,
    impulse: f32,
    limits: [f32; 2],
    split_rhs: f32,
    split_feedback: f32,
    split_impulse: f32,
    normal_constraint: usize,
    friction_coefficients: [f32; 2],
}
impl NativeRow {
    fn rust(&self) -> ConstraintRow {
        let link = FrictionLink {
            normal_constraint: self.normal_constraint,
            negative_coefficient: self.friction_coefficients[0],
            positive_coefficient: self.friction_coefficients[1],
        };
        if self.kind.ends_with("surface") {
            let main = SurfaceRow {
                body: self.body_a,
                velocity_coefficients: self.coefficients.as_slice().try_into().unwrap(),
                impulse_response: self.response.as_slice().try_into().unwrap(),
                rhs: self.rhs,
                feedback: self.feedback,
                impulse: self.impulse,
                lower: self.limits[0],
                upper: self.limits[1],
            };
            match self.kind.as_str() {
                "surface" => ConstraintRow::Surface(main),
                "split_surface" => ConstraintRow::SplitSurface(SplitSurfaceRow {
                    main,
                    rhs: self.split_rhs,
                    feedback: self.split_feedback,
                    impulse: self.split_impulse,
                }),
                "friction_surface" => {
                    ConstraintRow::FrictionSurface(SurfaceFrictionRow { row: main, link })
                }
                _ => panic!("unsupported surface kind"),
            }
        } else {
            let main = Row {
                body_a: self.body_a,
                body_b: self.body_b,
                velocity_coefficients: self.coefficients.as_slice().try_into().unwrap(),
                impulse_response: self.response.as_slice().try_into().unwrap(),
                rhs: self.rhs,
                feedback: self.feedback,
                impulse: self.impulse,
                limits: if self.kind == "unbounded" {
                    Limits::Unbounded
                } else {
                    Limits::Bounded {
                        lower: self.limits[0],
                        upper: self.limits[1],
                    }
                },
            };
            match self.kind.as_str() {
                "pair" | "unbounded" => ConstraintRow::Pair(main),
                "split_pair" => ConstraintRow::SplitPair(SplitRow {
                    main,
                    rhs: self.split_rhs,
                    impulse: self.split_impulse,
                }),
                "friction_pair" => ConstraintRow::FrictionPair(PairFrictionRow { row: main, link }),
                _ => panic!("unsupported pair kind"),
            }
        }
    }
}
#[derive(Deserialize)]
struct Input {
    requested_dt: f32,
    first: u32,
    total: u32,
    rows: Vec<NativeRow>,
    main: Vec<[f32; 6]>,
    split: Vec<[f32; 6]>,
    buffers: Vec<[f32; 18]>,
    track_callback: Option<CallbackInput>,
}
#[derive(Deserialize)]
struct TrackInput {
    #[serde(default)]
    initial_friction: [f32; 2],
    report_group: usize,
    active: bool,
    impulse_constraint: Option<usize>,
    impulse_constant: f32,
    factor_index: usize,
    longitudinal_scale: f32,
    lateral_scale: f32,
    longitudinal_constraint: usize,
    lateral_constraint: usize,
}
#[derive(Deserialize)]
struct CallbackInput {
    groups: Vec<Vec<usize>>,
    owner_mode_0: f32,
    owner_mode_4: f32,
    load_divisor: u32,
    impulse_cap_scale: f32,
    impulse_gain: f32,
    load_gain: f32,
    bound_scale: f32,
    any_brake: bool,
    paired_mode: bool,
    brake_factors: [f32; 2],
    tracks: Vec<TrackInput>,
    #[serde(default)]
    anchors: Vec<AnchorInput>,
    #[serde(default)]
    gimlets: Vec<GimletInput>,
    rail: Option<RailInput>,
}
#[derive(Deserialize)]
struct RailInput {
    constraint: usize,
    blend_start: f32,
    blend_end: f32,
    vehicle_scalar_31c: f32,
    vehicle_word_04: u32,
    vehicle_flag_20: bool,
    vehicle_flag_610: bool,
    projection_vector: [f32; 3],
    projection_axis: [f32; 3],
    owner_mode_44: f32,
    helper_factor_10: f32,
    control_bits: Vec<bool>,
    track_values: Vec<f32>,
    mapped_index: i32,
    material_id: u32,
    category: u32,
    materials: Vec<[[f32; 5]; 3]>,
}
impl RailInput {
    fn rust(&self) -> Rail {
        let records: Vec<_> = self
            .materials
            .iter()
            .map(|record| {
                record.map(|[start, first, end, last, fixed]| RailMaterial {
                    start,
                    first,
                    end,
                    last,
                    fixed,
                })
            })
            .collect();
        let material = if self.control_bits.iter().all(|&b| b) {
            Some(
                select_material(
                    &records,
                    if self.material_id > 255 {
                        -1
                    } else {
                        self.mapped_index
                    },
                    self.category,
                )
                .unwrap(),
            )
        } else {
            None
        };
        Rail {
            constraint: self.constraint,
            blend_start: self.blend_start,
            blend_end: self.blend_end,
            vehicle_scalar_31c: self.vehicle_scalar_31c,
            vehicle_word_04: self.vehicle_word_04,
            vehicle_flag_20: self.vehicle_flag_20,
            vehicle_flag_610: self.vehicle_flag_610,
            projection_vector: self.projection_vector,
            projection_axis: self.projection_axis,
            owner_mode_44: self.owner_mode_44,
            helper_factor_10: self.helper_factor_10,
            material,
            control_bits: self.control_bits.clone(),
            track_values: self.track_values.clone(),
        }
    }
}
#[derive(Deserialize)]
struct GimletInput {
    constraint: Option<usize>,
    coefficients: [f32; 13],
    vehicle_flags: [bool; 5],
    vehicle_word_04: u32,
    vehicle_scalar_08: f32,
    projection_vector: [f32; 3],
    projection_axis: [f32; 3],
    owner_mode_3c: f32,
    chassis_flag_111: bool,
    chassis_scalar_118: f32,
    chassis_mode_1cc: f32,
    chassis_mode_1bc: f32,
    track_factors: Vec<f32>,
    control_bits: Vec<bool>,
}
impl GimletInput {
    fn rust(&self) -> Gimlet {
        Gimlet {
            constraint: self.constraint,
            coefficients: self.coefficients,
            vehicle_flags: self.vehicle_flags,
            vehicle_word_04: self.vehicle_word_04,
            vehicle_scalar_08: self.vehicle_scalar_08,
            projection_vector: self.projection_vector,
            projection_axis: self.projection_axis,
            owner_mode_3c: self.owner_mode_3c,
            chassis_flag_111: self.chassis_flag_111,
            chassis_scalar_118: self.chassis_scalar_118,
            chassis_mode_1cc: self.chassis_mode_1cc,
            chassis_mode_1bc: self.chassis_mode_1bc,
            track_factors: self.track_factors.clone(),
            control_bits: self.control_bits.clone(),
        }
    }
}
#[derive(Deserialize)]
struct AnchorInput {
    active: bool,
    constraint: Option<usize>,
    factor: f32,
    gain: f32,
    offset: f32,
    cap: f32,
}
impl CallbackInput {
    fn rust(&self) -> TrackPhaseState {
        TrackPhaseState {
            groups: self
                .groups
                .iter()
                .cloned()
                .map(|constraints| ReportGroup { constraints })
                .collect(),
            chassis: vec![TrackChassis {
                owner_mode_0: self.owner_mode_0,
                owner_mode_4: self.owner_mode_4,
                load_divisor: self.load_divisor,
                impulse_cap_scale: self.impulse_cap_scale,
                impulse_gain: self.impulse_gain,
                load_gain: self.load_gain,
                bound_scale: self.bound_scale,
                any_brake: self.any_brake,
                paired_mode: self.paired_mode,
                brake_factors: self.brake_factors,
                tracks: self
                    .tracks
                    .iter()
                    .enumerate()
                    .map(|(index, t)| Track {
                        friction: [
                            t.initial_friction[0],
                            self.rail
                                .as_ref()
                                .map_or(t.initial_friction[1], |r| r.track_values[index]),
                        ],
                        report_group: t.report_group,
                        active: t.active,
                        impulse: t.impulse_constraint.map_or(
                            ImpulseSource::Constant(t.impulse_constant),
                            ImpulseSource::Constraint,
                        ),
                        factor_index: t.factor_index,
                        longitudinal_scale: t.longitudinal_scale,
                        lateral_scale: t.lateral_scale,
                        longitudinal_constraint: t.longitudinal_constraint,
                        lateral_constraint: t.lateral_constraint,
                    })
                    .collect(),
            }],
            report_sums: vec![0.; self.groups.len()],
            gimlets: vec![self.gimlets.first().map(GimletInput::rust)],
            rails: vec![self.rail.as_ref().map(RailInput::rust)],
            anchors: vec![
                self.anchors
                    .iter()
                    .map(|a| Anchor {
                        active: a.active,
                        constraint: a.constraint,
                        factor: a.factor,
                        gain: a.gain,
                        offset: a.offset,
                        cap: a.cap,
                    })
                    .collect(),
            ],
            track_loads: vec![vec![0.; self.tracks.len()]],
        }
    }
}
#[derive(Deserialize)]
struct TrackState {
    friction_bits: Option<Vec<[u32; 2]>>,
    load_bits: Vec<u32>,
    report_bits: Vec<u32>,
}
#[derive(Deserialize)]
struct Boundary {
    main_bits: Vec<[u32; 6]>,
    impulse_bits: Vec<u32>,
}
#[derive(Deserialize)]
struct Case {
    input: Input,
    boundary: Option<Boundary>,
    impulse_bits: Vec<u32>,
    split_impulse_bits: Vec<u32>,
    main_bits: Vec<[u32; 6]>,
    split_bits: Vec<[u32; 6]>,
    buffer_bits: Vec<[u32; 18]>,
    track_state: Option<TrackState>,
}
#[derive(Deserialize)]
struct References {
    format: String,
    cases: Vec<Case>,
}
fn accumulator(values: [f32; 6]) -> BodyAccumulator {
    BodyAccumulator {
        linear: values[..3].try_into().unwrap(),
        angular: values[3..].try_into().unwrap(),
    }
}
fn bits(values: BodyAccumulator) -> [u32; 6] {
    let values: Vec<_> = values
        .linear
        .into_iter()
        .chain(values.angular)
        .map(f32::to_bits)
        .collect();
    values.try_into().unwrap()
}
fn check(references: References) {
    assert!(
        [
            "wot-constraints-reference-v1",
            "wot-track-passes-reference-v1"
        ]
        .contains(&references.format.as_str())
    );
    assert!(!references.cases.is_empty());
    for (index, case) in references.cases.into_iter().enumerate() {
        let input = case.input;
        let mut rows: Vec<_> = input.rows.iter().map(NativeRow::rust).collect();
        let mut main: Vec<_> = input.main.into_iter().map(accumulator).collect();
        let mut split: Vec<_> = input.split.into_iter().map(accumulator).collect();
        let mut buffers: Vec<_> = input
            .buffers
            .into_iter()
            .map(|b| ForceBuffers {
                force: b[..3].try_into().unwrap(),
                torque: b[3..6].try_into().unwrap(),
                main: accumulator(b[6..12].try_into().unwrap()),
                split: accumulator(b[12..].try_into().unwrap()),
            })
            .collect();
        let mut phase = input.track_callback.as_ref().map(CallbackInput::rust);
        let settings =
            PassSettings::from_owner(input.requested_dt, input.first, input.total).unwrap();
        let report = if let Some(state) = &mut phase {
            settings
                .solve_with_track_callbacks(
                    &mut rows,
                    &mut main,
                    &mut split,
                    &mut buffers,
                    state,
                    10000,
                )
                .unwrap()
        } else {
            settings
                .solve_constraints_without_callbacks(
                    &mut rows,
                    &mut main,
                    &mut split,
                    &mut buffers,
                    10000,
                )
                .unwrap()
        };
        match (phase, case.track_state) {
            (Some(actual), Some(expected)) => {
                if let Some(friction) = expected.friction_bits {
                    assert_eq!(
                        actual
                            .chassis
                            .iter()
                            .flat_map(|c| c.tracks.iter().map(|t| t.friction.map(f32::to_bits)))
                            .collect::<Vec<_>>(),
                        friction,
                        "stored friction {index}"
                    );
                }
                assert_eq!(
                    actual
                        .track_loads
                        .into_iter()
                        .flatten()
                        .map(f32::to_bits)
                        .collect::<Vec<_>>(),
                    expected.load_bits,
                    "track loads {index}"
                );
                assert_eq!(
                    actual
                        .report_sums
                        .into_iter()
                        .map(f32::to_bits)
                        .collect::<Vec<_>>(),
                    expected.report_bits,
                    "track reports {index}"
                );
            }
            (None, None) => {}
            _ => panic!("callback state presence {index}"),
        }
        match (report.first_boundary, case.boundary) {
            (Some(actual), Some(expected)) => {
                assert_eq!(
                    actual.main.into_iter().map(bits).collect::<Vec<_>>(),
                    expected.main_bits,
                    "boundary main {index}"
                );
                assert_eq!(
                    actual
                        .impulses
                        .into_iter()
                        .map(f32::to_bits)
                        .collect::<Vec<_>>(),
                    expected.impulse_bits,
                    "boundary cache {index}"
                );
            }
            (None, None) => {}
            _ => panic!("boundary presence {index}"),
        }
        assert_eq!(
            rows.iter()
                .map(|r| r.impulse().to_bits())
                .collect::<Vec<_>>(),
            case.impulse_bits,
            "cache {index}"
        );
        for (j, row) in rows.iter().enumerate() {
            let impulse = match row {
                ConstraintRow::SplitSurface(r) => r.impulse,
                ConstraintRow::SplitPair(r) => r.impulse,
                _ => 0.,
            };
            assert_eq!(
                impulse.to_bits(),
                case.split_impulse_bits[j],
                "split cache {index}/{j}"
            );
        }
        assert_eq!(
            main.into_iter().map(bits).collect::<Vec<_>>(),
            case.main_bits,
            "main {index}"
        );
        assert_eq!(
            split.into_iter().map(bits).collect::<Vec<_>>(),
            case.split_bits,
            "split {index}"
        );
        for (j, (actual, expected)) in buffers.into_iter().zip(case.buffer_bits).enumerate() {
            let actual: Vec<_> = actual
                .force
                .into_iter()
                .chain(actual.torque)
                .chain(actual.main.linear)
                .chain(actual.main.angular)
                .chain(actual.split.linear)
                .chain(actual.split.angular)
                .map(f32::to_bits)
                .collect();
            assert_eq!(actual.as_slice(), expected, "buffers {index}/{j}");
        }
    }
}
#[test]
#[ignore = "requires WOT_0922_CONSTRAINTS_CORPUS from audit_native_constraints_0922.py"]
fn native_all_bucket_passes() {
    let path =
        std::env::var_os("WOT_0922_CONSTRAINTS_CORPUS").expect("set WOT_0922_CONSTRAINTS_CORPUS");
    check(serde_json::from_reader(std::fs::File::open(path).unwrap()).unwrap());
}
#[test]
fn included_native_all_bucket_passes() {
    check(serde_json::from_slice(include_bytes!("fixtures/constraints-golden.json")).unwrap());
}
#[test]
#[ignore = "requires WOT_0922_TRACK_PASSES_CORPUS from audit_native_track_passes_0922.py"]
fn native_vehicle_track_passes() {
    let path =
        std::env::var_os("WOT_0922_TRACK_PASSES_CORPUS").expect("set WOT_0922_TRACK_PASSES_CORPUS");
    check(serde_json::from_reader(std::fs::File::open(path).unwrap()).unwrap());
}
#[test]
fn included_native_vehicle_track_passes() {
    check(serde_json::from_slice(include_bytes!("fixtures/track-passes-golden.json")).unwrap());
}
#[test]
fn included_native_vehicle_anchor_passes() {
    check(serde_json::from_slice(include_bytes!("fixtures/anchor-passes-golden.json")).unwrap());
}
#[test]
fn included_native_vehicle_gimlet_passes() {
    check(serde_json::from_slice(include_bytes!("fixtures/gimlet-passes-golden.json")).unwrap());
}
#[test]
fn included_native_vehicle_rail_passes() {
    check(serde_json::from_slice(include_bytes!("fixtures/rail-passes-golden.json")).unwrap());
}
