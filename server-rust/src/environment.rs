//! Resource-backed terrain heightfield and bounded BWWa water-cell queries.
//! Bilinear sampling is explicit; native terrain topology, support and water-alpha parity
//! are not inferred. A chunk with unreviewed holes never reports reliable water depth.
use crate::assets::MapIdentity;
use crate::geometry::Vec3;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::io::{self, Read};

const FORMAT: &str = "wot-environment-prototype-v1";
const MAX_BYTES: usize = 64 * 1024 * 1024;
const MAX_SAMPLES: usize = 8_000_000;

#[derive(Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct HoleMask {
    pub width: usize,
    pub height: usize,
    /// Original row-packed bytes; bit order and native point lookup are unreviewed.
    pub bytes: Vec<u8>,
}

#[derive(Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct HeightChunk {
    pub coordinate: [i32; 2],
    pub width: usize,
    pub height: usize,
    pub heights_mm: Vec<i32>,
    pub holes: Option<HoleMask>,
}

#[derive(Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct WaterCell {
    pub record_id: usize,
    pub cell_id: usize,
    pub position: Vec3,
    pub orientation: f64,
    /// Record-local bounds. The enclosing world-space AABB is not the footprint.
    pub bounds: [Vec3; 2],
}

impl WaterCell {
    fn contains(&self, x: f64, z: f64) -> bool {
        let cosine = self.orientation.cos();
        let sine = self.orientation.sin();
        let dx = x - self.position.0[0];
        let dz = z - self.position.0[2];
        let local_x = dx * cosine + dz * sine;
        let local_z = -dx * sine + dz * cosine;
        self.bounds[0].0[0] <= local_x
            && local_x <= self.bounds[1].0[0]
            && self.bounds[0].0[2] <= local_z
            && local_z <= self.bounds[1].0[2]
    }
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct EnvironmentAsset {
    pub format: String,
    pub identity: MapIdentity,
    pub chunk_size: f64,
    /// Inclusive chunk coordinate bounds: min_x, max_x, min_z, max_z.
    pub bounds: [i32; 4],
    pub chunks: Vec<HeightChunk>,
    pub water_cells: Vec<WaterCell>,
}

#[derive(Debug, Serialize)]
pub struct HeightSample {
    pub height: f64,
    pub normal: Vec3,
    pub chunk: [i32; 2],
    pub holes_unreviewed: bool,
}

#[derive(Debug, Serialize)]
pub struct EnvironmentSample {
    pub status: &'static str,
    pub interpolation: &'static str,
    pub terrain: Option<HeightSample>,
    pub water_surface: Option<f64>,
    /// Depth above the sampled heightfield. None when terrain or hole semantics are unknown.
    pub water_depth: Option<f64>,
}

pub struct Environment {
    identity: MapIdentity,
    chunk_size: f64,
    chunks: BTreeMap<[i32; 2], HeightChunk>,
    water_cells: Vec<WaterCell>,
}

impl Environment {
    pub fn read(source: impl Read) -> io::Result<Self> {
        let mut bytes = Vec::new();
        source.take(MAX_BYTES as u64 + 1).read_to_end(&mut bytes)?;
        if bytes.len() > MAX_BYTES {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "environment resource exceeds size limit",
            ));
        }
        let asset: EnvironmentAsset = serde_json::from_slice(&bytes).map_err(invalid)?;
        Self::new(asset).map_err(invalid)
    }

    pub fn new(asset: EnvironmentAsset) -> Result<Self, String> {
        asset.identity.validate()?;
        if asset.format != FORMAT {
            return Err("unsupported environment resource format".into());
        }
        if asset.chunk_size != 100.0 {
            return Err("unsupported #1513 terrain chunk size".into());
        }
        let [min_x, max_x, min_z, max_z] = asset.bounds;
        if min_x > max_x
            || min_z > max_z
            || [min_x, max_x, min_z, max_z]
                .iter()
                .any(|v| v.unsigned_abs() > 10_000)
        {
            return Err("invalid terrain bounds".into());
        }
        if asset.chunks.is_empty() || asset.chunks.len() > 4096 || asset.water_cells.len() > 65_536
        {
            return Err("invalid environment record count".into());
        }
        let mut samples = 0usize;
        let mut chunks = BTreeMap::new();
        for chunk in asset.chunks {
            let [x, z] = chunk.coordinate;
            if !(min_x..=max_x).contains(&x) || !(min_z..=max_z).contains(&z) {
                return Err("terrain chunk outside compiled bounds".into());
            }
            // #1513 stores 2 border samples at each side plus the inclusive final vertex.
            if !(6..=1029).contains(&chunk.width)
                || !(6..=1029).contains(&chunk.height)
                || !(chunk.width - 5).is_power_of_two()
                || !(chunk.height - 5).is_power_of_two()
                || chunk.width * chunk.height != chunk.heights_mm.len()
            {
                return Err("invalid heightfield dimensions or sample count".into());
            }
            samples += chunk.heights_mm.len();
            if samples > MAX_SAMPLES {
                return Err("terrain sample limit exceeded".into());
            }
            if let Some(holes) = &chunk.holes {
                if holes.width == 0
                    || holes.height == 0
                    || holes.width > 4096
                    || holes.height > 4096
                    || holes.width.div_ceil(8) * holes.height != holes.bytes.len()
                {
                    return Err("invalid preserved hole mask".into());
                }
            }
            if chunks.insert(chunk.coordinate, chunk).is_some() {
                return Err("duplicate terrain chunk".into());
            }
        }
        for cell in &asset.water_cells {
            if !cell.position.finite()
                || !cell.orientation.is_finite()
                || cell.bounds.iter().any(|v| !v.finite())
                || (0..3).any(|axis| cell.bounds[0].0[axis] > cell.bounds[1].0[axis])
                || cell.bounds[0].0[0] == cell.bounds[1].0[0]
                || cell.bounds[0].0[2] == cell.bounds[1].0[2]
            {
                return Err("invalid bounded water cell".into());
            }
        }
        Ok(Self {
            identity: asset.identity,
            chunk_size: asset.chunk_size,
            chunks,
            water_cells: asset.water_cells,
        })
    }

    pub fn identity(&self) -> &MapIdentity {
        &self.identity
    }
    pub fn chunk_count(&self) -> usize {
        self.chunks.len()
    }
    pub fn water_cell_count(&self) -> usize {
        self.water_cells.len()
    }

    pub fn query(&self, x: f64, z: f64) -> Result<EnvironmentSample, &'static str> {
        if !x.is_finite() || !z.is_finite() || x.abs() > 1_000_000.0 || z.abs() > 1_000_000.0 {
            return Err("invalid environment query position");
        }
        let coordinate = [
            (x / self.chunk_size).floor() as i32,
            (z / self.chunk_size).floor() as i32,
        ];
        let terrain = self.chunks.get(&coordinate).map(|chunk| {
            let cells_x = (chunk.width - 5) as f64;
            let cells_z = (chunk.height - 5) as f64;
            let local_x = x - f64::from(coordinate[0]) * self.chunk_size;
            let local_z = z - f64::from(coordinate[1]) * self.chunk_size;
            let image_x = 2.0 + local_x * cells_x / self.chunk_size;
            let image_z = 2.0 + local_z * cells_z / self.chunk_size;
            let ix = image_x.floor() as usize;
            let iz = image_z.floor() as usize;
            let fx = image_x - ix as f64;
            let fz = image_z - iz as f64;
            let height =
                |x: usize, z: usize| f64::from(chunk.heights_mm[z * chunk.width + x]) / 1000.0;
            let h00 = height(ix, iz);
            let h10 = height(ix + 1, iz);
            let h01 = height(ix, iz + 1);
            let h11 = height(ix + 1, iz + 1);
            let value =
                (h00 * (1.0 - fx) + h10 * fx) * (1.0 - fz) + (h01 * (1.0 - fx) + h11 * fx) * fz;
            let dx = ((h10 - h00) * (1.0 - fz) + (h11 - h01) * fz) * cells_x / self.chunk_size;
            let dz = ((h01 - h00) * (1.0 - fx) + (h11 - h10) * fx) * cells_z / self.chunk_size;
            let normal = Vec3([-dx, 1.0, -dz]);
            HeightSample {
                height: value,
                normal: normal * (1.0 / normal.length()),
                chunk: coordinate,
                holes_unreviewed: chunk.holes.is_some(),
            }
        });
        let water_surface = self
            .water_cells
            .iter()
            .filter(|cell| cell.contains(x, z))
            .map(|cell| cell.position.0[1])
            .max_by(f64::total_cmp);
        let status = match &terrain {
            None => "missing_terrain",
            Some(sample) if sample.holes_unreviewed => "unreviewed_holes",
            Some(_) => "heightfield_sample",
        };
        let water_depth = terrain
            .as_ref()
            .filter(|sample| !sample.holes_unreviewed)
            .map(|sample| water_surface.map_or(0.0, |surface| (surface - sample.height).max(0.0)));
        Ok(EnvironmentSample {
            status,
            interpolation: "bilinear_heightfield_v1",
            terrain,
            water_surface,
            water_depth,
        })
    }
}

fn invalid(message: impl std::fmt::Display) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, message.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn chunk(coordinate: [i32; 2]) -> HeightChunk {
        let mut heights_mm = Vec::new();
        for iz in 0..7 {
            for ix in 0..7 {
                let x = coordinate[0] * 100 + (ix - 2) * 50;
                let z = coordinate[1] * 100 + (iz - 2) * 50;
                heights_mm.push((100 + x + 2 * z) * 1000);
            }
        }
        HeightChunk {
            coordinate,
            width: 7,
            height: 7,
            heights_mm,
            holes: None,
        }
    }

    fn asset() -> EnvironmentAsset {
        EnvironmentAsset {
            format: FORMAT.into(),
            identity: MapIdentity {
                client_build: crate::CLIENT_BUILD.into(),
                map: "06_ensk".into(),
            },
            chunk_size: 100.0,
            bounds: [-1, 1, -1, 1],
            chunks: vec![chunk([-1, -1]), chunk([-1, 0]), chunk([0, 0])],
            water_cells: vec![],
        }
    }

    fn water(y: f64) -> WaterCell {
        WaterCell {
            record_id: 0,
            cell_id: 0,
            position: Vec3([0.0, y, 0.0]),
            orientation: std::f64::consts::FRAC_PI_4,
            bounds: [Vec3([-40.0, 0.0, -2.0]), Vec3([40.0, 0.01, 2.0])],
        }
    }

    #[test]
    fn negative_coordinates_borders_and_derivatives_use_the_correct_chunk() {
        let environment = Environment::new(asset()).unwrap();
        let sample = environment.query(-25.0, -75.0).unwrap();
        let ground = sample.terrain.unwrap();
        assert_eq!(ground.chunk, [-1, -1]);
        assert_eq!(ground.height, -75.0);
        assert_eq!(
            ground.normal,
            Vec3([-1.0, 1.0, -2.0]) * (1.0 / 6.0f64.sqrt())
        );
        let left = environment.query(-0.000001, 25.0).unwrap().terrain.unwrap();
        let right = environment.query(0.0, 25.0).unwrap().terrain.unwrap();
        assert!((left.height - right.height + 0.000001).abs() < 1e-10);
        assert_eq!(right.chunk, [0, 0]);
        let missing = environment.query(100.0, 0.0).unwrap();
        assert_eq!(missing.status, "missing_terrain");
        assert!(missing.terrain.is_none());
        assert_eq!(missing.water_depth, None);
    }

    #[test]
    fn rotated_water_uses_local_footprint_not_world_aabb() {
        let mut data = asset();
        data.water_cells = vec![water(170.0), water(165.0)];
        let environment = Environment::new(data).unwrap();
        let wet = environment.query(20.0, 20.0).unwrap();
        assert_eq!(wet.water_surface, Some(170.0));
        assert_eq!(wet.water_depth, Some(10.0));
        let outside = environment.query(20.0, -20.0).unwrap();
        assert_eq!(outside.water_surface, None);
        assert_eq!(outside.water_depth, None); // The terrain chunk is also absent.
        let above_water = environment.query(25.0, 25.0).unwrap();
        assert_eq!(above_water.water_depth, Some(0.0));
    }

    #[test]
    fn unreviewed_holes_and_absent_ground_never_become_dry_land() {
        let mut data = asset();
        data.chunks[2].holes = Some(HoleMask {
            width: 8,
            height: 8,
            bytes: vec![0; 8],
        });
        data.water_cells = vec![water(170.0)];
        let environment = Environment::new(data).unwrap();
        let unknown = environment.query(20.0, 20.0).unwrap();
        assert_eq!(unknown.status, "unreviewed_holes");
        assert_eq!(unknown.terrain.unwrap().height, 160.0); // Diagnostic height, not a support verdict.
        assert_eq!(unknown.water_depth, None);
        let absent = environment.query(110.0, 110.0).unwrap();
        assert_eq!(absent.status, "missing_terrain");
        assert_eq!(absent.water_depth, None);
    }

    #[test]
    fn invalid_assets_fail_instead_of_synthesizing_terrain_or_water() {
        let mut bad = asset();
        bad.chunks.push(chunk([0, 0]));
        assert!(Environment::new(bad).is_err());
        let mut bad = asset();
        bad.chunks[0].heights_mm.pop();
        assert!(Environment::new(bad).is_err());
        let mut bad = asset();
        bad.identity.client_build = "other".into();
        assert!(Environment::new(bad).is_err());
        let mut bad = asset();
        bad.bounds[0] = i32::MIN;
        assert!(Environment::new(bad).is_err());
        let mut bad = asset();
        bad.water_cells = vec![water(f64::NAN)];
        assert!(Environment::new(bad).is_err());
        let mut bad = asset();
        bad.chunks[0].holes = Some(HoleMask {
            width: 64,
            height: 64,
            bytes: vec![],
        });
        assert!(Environment::new(bad).is_err());
        assert!(Environment::read(&b"{}"[..]).is_err());
        let environment = Environment::new(asset()).unwrap();
        assert!(environment.query(f64::INFINITY, 0.0).is_err());
        assert!(environment.query(f64::NAN, 0.0).is_err());
        assert!(environment.query(1_000_001.0, 0.0).is_err());
    }
}
