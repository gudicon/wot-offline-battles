//! Model-space spring-footprint probes. Geometric collision candidates only:
//! no grounded verdict, spring forces, contact memory or native solver parity.
use crate::{
    collision::{CollisionHit, CollisionScene, Trace},
    geometry::Vec3,
    physics::Parameters,
    vehicle::Selection,
    vehicle_geometry::ResolvedGeometry,
};
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Deserialize, Serialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Pose {
    pub position: Vec3,
    pub yaw: f64,
    pub pitch: f64,
    pub roll: f64,
}

impl Pose {
    fn axes(self) -> [Vec3; 3] {
        let (sy, cy) = self.yaw.sin_cos();
        let (sp, cp) = self.pitch.sin_cos();
        let (sr, cr) = self.roll.sin_cos();
        let rotate = |x, y, z| {
            let (y, z) = (cp * y - sp * z, sp * y + cp * z);
            Vec3([cy * x + sy * z, y, -sy * x + cy * z])
        };
        [rotate(cr, sr, 0.), rotate(-sr, cr, 0.), rotate(0., 0., 1.)]
    }
    fn transform(self, local: Vec3, axes: [Vec3; 3]) -> Vec3 {
        self.position + axes[0] * local.0[0] + axes[1] * local.0[1] + axes[2] * local.0[2]
    }
}

#[derive(Debug, Serialize)]
#[serde(tag = "status", rename_all = "snake_case")]
pub enum ProbeTrace {
    Hit {
        hit: CollisionHit,
        length_fraction: f64,
    },
    Clear,
    UnknownTerrain {
        fraction: f64,
        chunk: [i32; 2],
    },
    QueryFailed {
        code: &'static str,
    },
}

#[derive(Debug, Serialize)]
pub struct Probe {
    pub pair: u8,
    pub side: &'static str,
    pub local_start: Vec3,
    pub start: Vec3,
    pub end: Vec3,
    pub trace: ProbeTrace,
}

#[derive(Debug, Serialize)]
pub struct Report {
    pub scope: &'static str,
    pub selection: Selection,
    pub pose: Pose,
    pub spring_length: f64,
    pub probes: Vec<Probe>,
}

pub fn probe(
    scene: &CollisionScene,
    geometry: &ResolvedGeometry,
    parameters: &Parameters,
    pose: Pose,
) -> Result<Report, &'static str> {
    if scene.environment().is_none() {
        return Err("environment_not_loaded");
    }
    if !pose.position.finite()
        || [pose.yaw, pose.pitch, pose.roll]
            .iter()
            .any(|v| !v.is_finite())
    {
        return Err("invalid chassis probe pose");
    }
    let layout = parameters.geometry(geometry.mass_kg, geometry.input)?;
    let width = geometry.chassis.bounds[1].0[0] - geometry.chassis.bounds[0].0[0];
    let axes = pose.axes();
    let mut probes = Vec::with_capacity(10);
    // #1513 initVehiclePhysicsClient: both spring-pair counts are five;
    // lines 802-805 use track_length/4, -track_length/2 and +/-0.45*width.
    // Express the footprint at clearance in the model frame, not the native
    // COM-relative Vector3 frame; native float32 mount rounding is not claimed.
    for pair in 0..5u8 {
        let z = -layout.track_length * 0.5 + f64::from(pair) * (layout.track_length / 4.0);
        for (side, x) in [("left", -width * 0.45), ("right", width * 0.45)] {
            let local_start = Vec3([x, layout.clearance, z]);
            let start = pose.transform(local_start, axes);
            let end = pose.transform(local_start - Vec3([0., layout.spring_length, 0.]), axes);
            if start
                .0
                .iter()
                .chain(&end.0)
                .any(|v| !v.is_finite() || v.abs() > 1_000_000.0)
            {
                return Err("chassis probe out of bounds");
            }
            probes.push(Probe {
                pair,
                side,
                local_start,
                start,
                end,
                trace: ProbeTrace::Clear,
            });
        }
    }
    for probe in &mut probes {
        probe.trace = match scene.vehicle_raycast(probe.start, probe.end) {
            Ok(Trace::Hit { hit }) => ProbeTrace::Hit {
                length_fraction: hit.fraction(),
                hit,
            },
            Ok(Trace::Clear) => ProbeTrace::Clear,
            Ok(Trace::UnknownTerrain { fraction, chunk }) => {
                ProbeTrace::UnknownTerrain { fraction, chunk }
            }
            Err(code) => ProbeTrace::QueryFailed { code },
        };
    }
    Ok(Report {
        scope: "five_pair_collision_candidates",
        selection: geometry.selection.clone(),
        pose,
        spring_length: layout.spring_length,
        probes,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    fn geometry() -> ResolvedGeometry {
        let catalogue = crate::vehicle::Catalogue::read(
            include_bytes!("../tests/fixtures/bare-vehicles.json").as_slice(),
        )
        .unwrap();
        let geometries = crate::vehicle_geometry::GeometryCatalogue::read(
            include_bytes!("../tests/fixtures/vehicle-geometry.json").as_slice(),
        )
        .unwrap();
        let selection=serde_json::from_value(serde_json::json!({"vehicle":"ussr:R11_MS-1","chassis":"T-18Bis","engine":"GAZ-M1","fuel_tank":"Small","radio":"_71-TK-1","turrets":[{"turret":"T-18_mod","gun":"_37mm_Gochkins"}]})).unwrap();
        geometries.resolve(&catalogue, &selection).unwrap()
    }
    fn parameters() -> Parameters {
        Parameters::read(include_bytes!("../tests/fixtures/physics.json").as_slice()).unwrap()
    }
    fn pose(x: f64, y: f64) -> Pose {
        Pose {
            position: Vec3([x, y, 25.]),
            yaw: 0.,
            pitch: 0.,
            roll: 0.,
        }
    }

    #[test]
    fn model_pose_axes_preserve_ypr_order_and_segment_lengths() {
        // Golden transform from the repository's reviewed tank_collision.pose_axes.
        let golden = Pose {
            position: Vec3::default(),
            yaw: 0.7,
            pitch: 0.4,
            roll: -0.8,
        };
        assert!(
            (golden.transform(Vec3([1.2, -0.3, 2.1]), golden.axes())
                - Vec3([1.4525187173678107, -1.803165788085626, 0.760777573521797]))
            .length()
                < 2e-14
        );
        let p = Pose {
            position: Vec3([0.; 3]),
            yaw: std::f64::consts::FRAC_PI_2,
            pitch: 0.,
            roll: 0.,
        };
        assert!((p.transform(Vec3([1., 0., 0.]), p.axes()) - Vec3([0., 0., -1.])).length() < 1e-14);
        for (yaw, pitch, roll) in [
            (0.7, 0.4, -0.8),
            (-1.2, -0.6, 0.9),
            (0., std::f64::consts::FRAC_PI_2, 0.),
        ] {
            let p = Pose {
                position: Vec3([10., 20., 30.]),
                yaw,
                pitch,
                roll,
            };
            let a = p.axes();
            for i in 0..3 {
                assert!((a[i].length() - 1.).abs() < 1e-14);
                for j in 0..i {
                    assert!(a[i].dot(a[j]).abs() < 1e-14);
                }
            }
            let delta = p.transform(Vec3([1., 2., 3.]), a) - p.transform(Vec3([1., 1., 3.]), a);
            assert!((delta.length() - 1.).abs() < 1e-14);
        }
    }

    #[test]
    fn probes_find_terrain_or_nearer_static_faces_and_do_not_invent_far_ground() {
        let geometry = geometry();
        let p = parameters();
        let scene = crate::collision::tests::flat_scene(-1000.);
        let report = probe(&scene, &geometry, &p, pose(25., -0.4)).unwrap();
        assert_eq!(report.probes.len(), 10);
        for (i, point) in report.probes.iter().enumerate() {
            assert_eq!(point.pair, (i / 2) as u8);
            assert_eq!(point.side, if i % 2 == 0 { "left" } else { "right" });
            assert!(((point.start - point.end).length() - report.spring_length).abs() < 1e-14);
            assert!(matches!(
                point.trace,
                ProbeTrace::Hit {
                    hit: CollisionHit::Terrain { .. },
                    ..
                }
            ));
        }
        let wall = crate::collision::tests::flat_scene(0.1);
        assert!(
            probe(&wall, &geometry, &p, pose(25., -0.4))
                .unwrap()
                .probes
                .iter()
                .all(|v| matches!(
                    v.trace,
                    ProbeTrace::Hit {
                        hit: CollisionHit::AuthoredStatic { .. },
                        ..
                    }
                ))
        );
        assert!(
            probe(&scene, &geometry, &p, pose(25., 10.))
                .unwrap()
                .probes
                .iter()
                .all(|v| matches!(v.trace, ProbeTrace::Clear))
        );
    }

    #[test]
    fn a_missing_tile_affects_only_its_own_probes() {
        let scene = crate::collision::tests::flat_scene(-1000.);
        let report = probe(&scene, &geometry(), &parameters(), pose(100., -0.4)).unwrap();
        for point in report.probes {
            if point.side == "left" {
                assert!(matches!(point.trace, ProbeTrace::Hit { .. }));
            } else {
                assert!(matches!(
                    point.trace,
                    ProbeTrace::UnknownTerrain { fraction: 0., .. }
                ));
            }
        }
    }

    #[test]
    fn invalid_pose_and_static_only_coverage_are_explicit_errors() {
        let geometry = geometry();
        let p = parameters();
        let scene = crate::collision::tests::flat_scene(-1000.);
        let mut invalid = pose(25., 0.);
        invalid.pitch = f64::NAN;
        assert_eq!(
            probe(&scene, &geometry, &p, invalid).unwrap_err(),
            "invalid chassis probe pose"
        );
        assert_eq!(
            probe(&scene, &geometry, &p, pose(2_000_000., 0.)).unwrap_err(),
            "chassis probe out of bounds"
        );
        let static_scene =
            CollisionScene::new(crate::geometry::World::new(vec![]).unwrap(), None).unwrap();
        assert_eq!(
            probe(&static_scene, &geometry, &p, pose(25., 0.)).unwrap_err(),
            "environment_not_loaded"
        );
    }
}
