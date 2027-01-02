//! One map owner for static and terrain point collisions. `destructibles`
//! changes which authored faces are present.
use crate::destructibles::Destructibles;
use crate::environment::{Environment, TerrainHit, TerrainTrace};
use crate::geometry::{Hit, Vec3, World};
use crate::spotting::Foliage;
use serde::Serialize;

/// Reviewed triangle-mask policy of BSPRaycastNoDestrCb_::operator() at
/// 0x00f5e600. This does not stand in for the callback-bearing destructible
/// branch: that branch also asks its supplied object/destruction predicate.
pub fn accepts_bsp_without_destructibles(raw_flags: u32) -> bool {
    let flags = raw_flags as u16;
    let material = flags >> 8;
    flags & 0x50 == 0 && !(0x47..=0x64).contains(&material)
}

/// Faces a vehicle can touch: the flag half of the reviewed predicate above.
/// Fog, stumps and flora debris carry these bits. An intact destructible is
/// solid; `World` drops its faces once it is broken.
pub fn stops_vehicle(raw_flags: u32) -> bool {
    raw_flags & 0x50 == 0
}

/// Faces a shell or a sight line can touch. The working adapter passes skip
/// mask 128 to every such client query, which excludes vehicle-only walls.
pub fn stops_shell(raw_flags: u32) -> bool {
    raw_flags & 0x80 == 0
}

#[derive(Clone, Copy, Debug, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum CollisionHit {
    AuthoredStatic {
        #[serde(flatten)]
        hit: Hit,
    },
    Terrain {
        #[serde(flatten)]
        hit: TerrainHit,
    },
}

impl CollisionHit {
    pub fn fraction(self) -> f64 {
        match self {
            Self::AuthoredStatic { hit } => hit.fraction,
            Self::Terrain { hit } => hit.fraction,
        }
    }
    pub fn normal(self) -> Vec3 {
        match self {
            Self::AuthoredStatic { hit } => hit.normal,
            Self::Terrain { hit } => hit.normal,
        }
    }
    pub fn position(self) -> Vec3 {
        match self {
            Self::AuthoredStatic { hit } => hit.position,
            Self::Terrain { hit } => hit.position,
        }
    }
}

#[derive(Clone, Copy, Debug, Serialize)]
#[serde(tag = "status", rename_all = "snake_case")]
pub enum Trace {
    Hit { hit: CollisionHit },
    Clear,
    UnknownTerrain { fraction: f64, chunk: [i32; 2] },
}

pub struct CollisionScene {
    pub(crate) world: World,
    environment: Option<Environment>,
    pub(crate) destructibles: Option<Destructibles>,
    pub(crate) foliage: Option<Foliage>,
}

impl CollisionScene {
    pub fn new(world: World, environment: Option<Environment>) -> Result<Self, &'static str> {
        if let Some(environment) = &environment {
            if world.identity() != Some(environment.identity()) {
                return Err("collision/environment map identities disagree");
            }
        }
        Ok(Self {
            world,
            environment,
            destructibles: None,
            foliage: None,
        })
    }

    pub fn world(&self) -> &World {
        &self.world
    }
    pub fn environment(&self) -> Option<&Environment> {
        self.environment.as_ref()
    }
    pub fn scope(&self) -> &'static str {
        if self.environment.is_some() {
            "authored_static_and_terrain"
        } else {
            "authored_static_only"
        }
    }

    pub fn raycast(&self, start: Vec3, end: Vec3) -> Result<Trace, &'static str> {
        let delta = end - start;
        if delta.length() == 0.0 {
            return Err("ray must have a finite nonzero length");
        }
        self.ballistic(start, delta, Vec3::default(), 1.0)
    }

    pub fn ballistic(
        &self,
        origin: Vec3,
        velocity: Vec3,
        acceleration: Vec3,
        seconds: f64,
    ) -> Result<Trace, &'static str> {
        self.ballistic_filtered(origin, velocity, acceleration, seconds, |_| true)
    }

    fn segment(
        &self,
        start: Vec3,
        end: Vec3,
        accepts: impl Fn(&crate::geometry::Triangle) -> bool,
    ) -> Result<Trace, &'static str> {
        let delta = end - start;
        if !delta.length().is_finite() || delta.length() == 0. {
            return Err("ray must have a finite nonzero length");
        }
        self.ballistic_filtered(start, delta, Vec3::default(), 1., accepts)
    }

    pub fn vehicle_raycast(&self, start: Vec3, end: Vec3) -> Result<Trace, &'static str> {
        self.segment(start, end, |face| stops_vehicle(face.material_flags))
    }

    pub fn shell_raycast(&self, start: Vec3, end: Vec3) -> Result<Trace, &'static str> {
        self.segment(start, end, |face| stops_shell(face.material_flags))
    }

    pub fn shell_ballistic(
        &self,
        origin: Vec3,
        velocity: Vec3,
        acceleration: Vec3,
        seconds: f64,
    ) -> Result<Trace, &'static str> {
        self.ballistic_filtered(origin, velocity, acceleration, seconds, |face| {
            stops_shell(face.material_flags)
        })
    }

    /// Scene query for the native no-destructible BSP callback. Terrain keeps
    /// its own collision contract; BSP flags must never be applied to terrain.
    pub fn raycast_without_destructibles(
        &self,
        start: Vec3,
        end: Vec3,
    ) -> Result<Trace, &'static str> {
        self.segment(start, end, |face| {
            accepts_bsp_without_destructibles(face.material_flags)
        })
    }

    fn ballistic_filtered(
        &self,
        origin: Vec3,
        velocity: Vec3,
        acceleration: Vec3,
        seconds: f64,
        accepts: impl Fn(&crate::geometry::Triangle) -> bool,
    ) -> Result<Trace, &'static str> {
        let authored =
            self.world
                .ballistic_filtered(origin, velocity, acceleration, seconds, accepts)?;
        let known = authored.map(|(_, hit)| Trace::Hit {
            hit: CollisionHit::AuthoredStatic { hit },
        });
        let Some(environment) = &self.environment else {
            return Ok(known.unwrap_or(Trace::Clear));
        };
        let limit = authored.map_or(seconds, |(time, _)| time);
        if limit == 0.0 {
            return Ok(known.unwrap());
        }
        match environment.trace(origin, velocity, acceleration, seconds, limit)? {
            TerrainTrace::Hit { hit } => {
                // Deterministic tie ownership: retain the authored static face.
                if authored.is_some_and(|(_, static_hit)| static_hit.fraction <= hit.fraction) {
                    Ok(known.unwrap())
                } else {
                    Ok(Trace::Hit {
                        hit: CollisionHit::Terrain { hit },
                    })
                }
            }
            TerrainTrace::Clear => Ok(known.unwrap_or(Trace::Clear)),
            TerrainTrace::UnknownTerrain { fraction, chunk } => {
                if authored.is_some_and(|(_, hit)| hit.fraction <= fraction) {
                    Ok(known.unwrap())
                } else {
                    Ok(Trace::UnknownTerrain { fraction, chunk })
                }
            }
        }
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::assets::MapIdentity;
    use crate::environment::{EnvironmentAsset, HeightChunk};

    pub(crate) fn flat_scene(static_y: f32) -> CollisionScene {
        flat_scene_extent(static_y, 1000.)
    }

    pub(crate) fn mixed_support_scene() -> CollisionScene {
        flat_scene_extent(0.5, 30.)
    }

    fn flat_scene_extent(static_y: f32, extent: f32) -> CollisionScene {
        let mut bytes = b"WOTCOLL4".to_vec();
        bytes.extend_from_slice(&1u64.to_le_bytes());
        let identity = MapIdentity {
            client_build: crate::CLIENT_BUILD.into(),
            map: "06_ensk".into(),
        };
        let metadata = serde_json::to_vec(&identity).unwrap();
        bytes.extend_from_slice(&(metadata.len() as u32).to_le_bytes());
        bytes.extend_from_slice(&metadata);
        for value in [
            -extent, static_y, -extent, extent, static_y, -extent, 0., static_y, extent,
        ] {
            bytes.extend_from_slice(&value.to_le_bytes());
        }
        bytes.extend_from_slice(&12u32.to_le_bytes());
        bytes.extend_from_slice(&7u32.to_le_bytes());
        let world = World::read(bytes.as_slice()).unwrap();
        let environment = Environment::new(EnvironmentAsset {
            format: "wot-environment-prototype-v1".into(),
            identity,
            chunk_size: 100.,
            bounds: [0, 0, 0, 0],
            chunks: vec![HeightChunk {
                coordinate: [0, 0],
                width: 9,
                height: 9,
                heights_mm: vec![0; 81],
                holes: None,
            }],
            water_cells: vec![],
        })
        .unwrap();
        CollisionScene::new(world, Some(environment)).unwrap()
    }

    #[test]
    fn excluded_bsp_faces_do_not_hide_a_later_supporting_surface() {
        use crate::geometry::Triangle;
        let face = |height, material_flags| Triangle {
            vertices: [
                Vec3([-10., height, -10.]),
                Vec3([10., height, -10.]),
                Vec3([0., height, 10.]),
            ],
            instance_id: 0,
            material_flags,
        };
        let scene = CollisionScene::new(
            World::new(vec![
                face(3., 0x10),
                face(2., 0x4700),
                face(1., 0x40),
                face(0., 0x6500),
            ])
            .unwrap(),
            None,
        )
        .unwrap();
        let start = Vec3([0., 4., 0.]);
        let end = Vec3([0., -1., 0.]);
        let Trace::Hit {
            hit: CollisionHit::AuthoredStatic { hit: ordinary },
        } = scene.raycast(start, end).unwrap()
        else {
            panic!("missing ordinary face")
        };
        assert_eq!(ordinary.position.0[1], 3.);
        let Trace::Hit {
            hit: CollisionHit::AuthoredStatic { hit: physical },
        } = scene.raycast_without_destructibles(start, end).unwrap()
        else {
            panic!("missing admitted support")
        };
        assert_eq!(physical.position.0[1], 0.);
        assert_eq!(physical.material_flags, 0x6500);
        assert_eq!(physical.triangle_id, 3);
    }

    #[test]
    fn static_and_terrain_hits_are_compared_in_one_time_domain() {
        let start = Vec3([25., 10., 25.]);
        let end = Vec3([25., -10., 25.]);
        let Trace::Hit {
            hit: CollisionHit::AuthoredStatic { hit },
        } = flat_scene(5.).raycast(start, end).unwrap()
        else {
            panic!("static first")
        };
        assert_eq!(hit.fraction, 0.25);
        assert_eq!(hit.instance_id, 12);
        let Trace::Hit {
            hit: CollisionHit::Terrain { hit },
        } = flat_scene(-5.).raycast(start, end).unwrap()
        else {
            panic!("terrain first")
        };
        assert_eq!(hit.fraction, 0.5);
        assert!(matches!(
            flat_scene(0.).raycast(start, end).unwrap(),
            Trace::Hit {
                hit: CollisionHit::AuthoredStatic { .. }
            }
        ));
    }

    #[test]
    fn a_missing_prefix_blocks_later_hit_claims_but_not_an_earlier_known_hit() {
        let scene = flat_scene(5.);
        assert!(matches!(
            scene
                .raycast(Vec3([-25., 10., 25.]), Vec3([25., -10., 25.]))
                .unwrap(),
            Trace::UnknownTerrain { fraction: 0.0, .. }
        ));
        assert!(matches!(
            scene
                .raycast(Vec3([25., 10., 25.]), Vec3([150., -10., 25.]))
                .unwrap(),
            Trace::Hit {
                hit: CollisionHit::AuthoredStatic { .. }
            }
        ));
        assert!(matches!(
            flat_scene(-5.)
                .raycast(Vec3([25., 10., 25.]), Vec3([150., 5., 25.]))
                .unwrap(),
            Trace::UnknownTerrain { .. }
        ));
    }
}
