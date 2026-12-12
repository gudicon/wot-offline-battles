//! One immutable map owner for static and terrain point collisions.
//! Raw BSP material values remain unverified; this is a development collision model.
use crate::environment::{Environment, TerrainHit, TerrainTrace};
use crate::geometry::{Hit, Vec3, World};
use serde::Serialize;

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
    world: World,
    environment: Option<Environment>,
}

impl CollisionScene {
    pub fn new(world: World, environment: Option<Environment>) -> Result<Self, &'static str> {
        if let Some(environment) = &environment {
            if world.identity() != Some(environment.identity()) {
                return Err("collision/environment map identities disagree");
            }
        }
        Ok(Self { world, environment })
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
        let authored = self
            .world
            .ballistic(origin, velocity, acceleration, seconds)?;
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
        let mut bytes = b"WOTCOLL2".to_vec();
        bytes.extend_from_slice(&1u64.to_le_bytes());
        let identity = MapIdentity {
            client_build: crate::CLIENT_BUILD.into(),
            map: "06_ensk".into(),
        };
        let metadata = serde_json::to_vec(&identity).unwrap();
        bytes.extend_from_slice(&(metadata.len() as u32).to_le_bytes());
        bytes.extend_from_slice(&metadata);
        for value in [
            -1000., static_y, -1000., 1000., static_y, -1000., 0., static_y, 1000.,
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
