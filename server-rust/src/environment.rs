//! Resource-backed terrain and bounded BWWa water queries.
//! Point-height triangles and hole lookup follow isolated #1513 machine-code kernels.
//! Facet normals describe these triangles, not the client's smoothed normal API.
//! Native collision traversal, vehicle support and water-alpha parity remain separate.
use crate::assets::MapIdentity;
use crate::geometry::Vec3;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::io::{self, Read};

mod trace;
pub use trace::{TerrainHit, TerrainTrace};

const FORMAT: &str = "wot-environment-prototype-v1";
const MAX_BYTES: usize = 64 * 1024 * 1024;
const MAX_SAMPLES: usize = 8_000_000;

#[derive(Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct HoleMask {
    pub width: usize,
    pub height: usize,
    /// Row-major bytes, least-significant bit first: #1513 0x00ae0960.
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
    pub cell: [usize; 2],
    pub triangle: u8,
}

#[derive(Debug, Serialize)]
pub struct EnvironmentSample {
    pub status: &'static str,
    pub interpolation: &'static str,
    pub terrain: Option<HeightSample>,
    pub water_surface: Option<f64>,
    /// Depth above the sampled terrain face. None over a terrain hole or missing chunk.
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

    /// The highest water surface over a point, as seen from `ceiling`.
    pub fn water_surface(&self, x: f64, z: f64, ceiling: f64) -> Option<f64> {
        self.water_cells
            .iter()
            .filter(|cell| cell.position.0[1] <= ceiling && cell.contains(x, z))
            .map(|cell| cell.position.0[1])
            .max_by(f64::total_cmp)
    }

    pub fn query(&self, x: f64, z: f64) -> Result<EnvironmentSample, &'static str> {
        if !x.is_finite() || !z.is_finite() || x.abs() > 1_000_000.0 || z.abs() > 1_000_000.0 {
            return Err("invalid environment query position");
        }
        let coordinate = [
            (x / self.chunk_size).floor() as i32,
            (z / self.chunk_size).floor() as i32,
        ];
        let chunk = self.chunks.get(&coordinate);
        let local_x = (x - f64::from(coordinate[0]) * self.chunk_size) as f32;
        let local_z = (z - f64::from(coordinate[1]) * self.chunk_size) as f32;
        let hole = chunk.is_some_and(|chunk| {
            chunk
                .holes
                .as_ref()
                .is_some_and(|mask| mask.contains(local_x, local_z, self.chunk_size as f32))
        });
        let terrain = chunk
            .filter(|_| !hole)
            .map(|chunk| chunk.surface(local_x, local_z, self.chunk_size as f32));
        let water_surface = self.water_surface(x, z, f64::INFINITY);
        let status = if chunk.is_none() {
            "missing_terrain"
        } else if hole {
            "terrain_hole"
        } else {
            "terrain_surface"
        };
        let water_depth = terrain
            .as_ref()
            .map(|sample| water_surface.map_or(0.0, |surface| (surface - sample.height).max(0.0)));
        Ok(EnvironmentSample {
            status,
            interpolation: "checkerboard_triangles_1513_v1",
            terrain,
            water_surface,
            water_depth,
        })
    }
}

impl HoleMask {
    fn contains(&self, x: f32, z: f32, size: f32) -> bool {
        // Preserve the native SSE operation order and truncation/clamping at cell boundaries.
        // Point method 0x00ae09c0 -> packed-bit helper 0x00ae0960.
        let inverse = 1.0f32 / size;
        let ix =
            ((self.width as f32 * (inverse * x)) as i32).clamp(0, self.width as i32 - 1) as usize;
        let iz =
            ((self.height as f32 * (inverse * z)) as i32).clamp(0, self.height as i32 - 1) as usize;
        self.bytes[iz * self.width.div_ceil(8) + ix / 8] & (1 << (ix & 7)) != 0
    }
}

impl HeightChunk {
    fn surface(&self, x: f32, z: f32, size: f32) -> HeightSample {
        // TerrainHeightMap2 point-height slot 20, #1513 0x00ad4d80.
        // The two-pixel border participates in parity (its even offset cancels).
        let spacing_x = size / (self.width - 5) as f32;
        let spacing_z = size / (self.height - 5) as f32;
        let image_x = x / spacing_x + 2.0;
        let image_z = z / spacing_z + 2.0;
        let ix = image_x.floor() as usize;
        let iz = image_z.floor() as usize;
        let fx = image_x - ix as f32;
        let fz = image_z - iz as f32;
        // PNG reader 0x00ae8c04/0x00ae8c52: signed int32 -> float32 -> float32 * 0.001.
        let h = |x: usize, z: usize| self.heights_mm[z * self.width + x] as f32 * 0.001f32;
        let h00 = h(ix, iz);
        let h10 = h(ix + 1, iz);
        let h01 = h(ix, iz + 1);
        let h11 = h(ix + 1, iz + 1);
        // Keep each add/multiply separate: the original uses scalar SSE, without FMA.
        let (height, dx, dz, triangle) = if (ix ^ iz) & 1 != 0 {
            if 1.0 - fx > fz {
                (
                    (h10 - h00) * fx + h00 + (h01 - h00) * fz,
                    h10 - h00,
                    h01 - h00,
                    0,
                )
            } else {
                (
                    (h01 - h11) * (1.0 - fx) + h11 + (h10 - h11) * (1.0 - fz),
                    h11 - h01,
                    h11 - h10,
                    1,
                )
            }
        } else if fx > fz {
            (
                (h00 - h10) * (1.0 - fx) + h10 + (h11 - h10) * fz,
                h10 - h00,
                h11 - h10,
                0,
            )
        } else {
            (
                (h11 - h01) * fx + h01 + (h00 - h01) * (1.0 - fz),
                h11 - h01,
                h01 - h00,
                1,
            )
        };
        let normal = Vec3([
            -f64::from(dx) / f64::from(spacing_x),
            1.0,
            -f64::from(dz) / f64::from(spacing_z),
        ]);
        HeightSample {
            height: f64::from(height),
            normal: normal * (1.0 / normal.length()),
            chunk: self.coordinate,
            cell: [ix - 2, iz - 2],
            triangle,
        }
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
        assert_eq!(ground.height, -75.00000762939453); // Isolated native kernel, including PNG float conversion.
        assert!((ground.normal - Vec3([-1.0, 1.0, -2.0]) * (1.0 / 6.0f64.sqrt())).length() < 1e-6);
        let left = environment.query(-0.25, 25.0).unwrap().terrain.unwrap();
        let right = environment.query(0.0, 25.0).unwrap().terrain.unwrap();
        assert_eq!(left.height - right.height, -0.25);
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
        assert_eq!(wet.water_depth, Some(9.999984741210938));
        let outside = environment.query(20.0, -20.0).unwrap();
        assert_eq!(outside.water_surface, None);
        assert_eq!(outside.water_depth, None); // The terrain chunk is also absent.
        let above_water = environment.query(25.0, 25.0).unwrap();
        assert_eq!(above_water.water_depth, Some(0.0));
    }

    #[test]
    fn hole_and_clear_points_in_one_chunk_are_distinct() {
        let mut data = asset();
        data.chunks[2].holes = Some(HoleMask {
            width: 8,
            height: 8,
            bytes: vec![0, 0, 0, 0, 16, 0, 0, 0],
        });
        data.water_cells = vec![water(170.0)];
        let environment = Environment::new(data).unwrap();
        let unknown = environment.query(20.0, 20.0).unwrap();
        assert_eq!(unknown.status, "terrain_surface");
        assert_eq!(unknown.water_depth, Some(9.999984741210938));
        let hole = environment.query(50.0, 50.0).unwrap();
        assert_eq!(hole.status, "terrain_hole");
        assert!(hole.terrain.is_none());
        assert_eq!(hole.water_depth, None);
        let absent = environment.query(110.0, 110.0).unwrap();
        assert_eq!(absent.status, "missing_terrain");
        assert_eq!(absent.water_depth, None);
    }

    #[test]
    fn checkerboard_faces_match_isolated_1513_height_kernel_golden_values() {
        let mut data = asset();
        data.chunks = vec![chunk([0, 0])];
        data.chunks[0].heights_mm.fill(0);
        data.chunks[0].heights_mm[3 * 7 + 3] = 10000;
        let environment = Environment::new(data).unwrap();
        // Native 0x00ad4d80 with spacing=50, border=2 and this seven-by-seven image.
        // A bilinear surface would return 0.625 at the first point, rather than 2.5.
        for (x, z, expected) in [
            (12.5, 12.5, 2.5),
            (37.5, 12.5, 2.5),
            (12.5, 37.5, 2.5),
            (37.5, 37.5, 7.5),
            (62.5, 12.5, 2.5),
            (87.5, 37.5, 2.5),
        ] {
            assert_eq!(
                environment.query(x, z).unwrap().terrain.unwrap().height,
                expected
            );
        }
    }

    #[test]
    fn hole_bits_follow_native_row_stride_lsb_order_and_edge_clamping() {
        let mask = HoleMask {
            width: 16,
            height: 2,
            bytes: vec![1, 128, 128, 1],
        };
        for (x, z, hole) in [
            (0., 0., true),
            (6.25, 0., false),
            (93.75, 0., true),
            (43.75, 50., true),
            (50., 50., true),
            (0., 50., false),
            (100., 0., true),
        ] {
            assert_eq!(mask.contains(x, z, 100.), hole);
        }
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
