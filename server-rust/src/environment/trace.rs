//! Continuous point traces over generated base-LOD faces. This is the standalone
//! collision model, not a claim of parity with native BigWorld collision traversal.
use super::{Environment, HeightChunk, HoleMask};
use crate::geometry::{Bounds, Vec3, roots, triangle_crossings_range};
use serde::Serialize;

const MAX_VISITS: usize = 65_536;

#[derive(Clone, Copy, Debug, Serialize)]
pub struct TerrainHit {
    pub fraction: f64,
    pub position: Vec3,
    pub normal: Vec3,
    pub chunk: [i32; 2],
    pub cell: [usize; 2],
    pub triangle: u8,
}

#[derive(Clone, Copy, Debug, Serialize)]
#[serde(tag = "status", rename_all = "snake_case")]
pub enum TerrainTrace {
    Hit { hit: TerrainHit },
    Clear,
    UnknownTerrain { fraction: f64, chunk: [i32; 2] },
}

#[derive(Clone, Copy)]
struct Path {
    origin: Vec3,
    velocity: Vec3,
    acceleration: Vec3,
}

impl Path {
    fn at(self, t: f64) -> Vec3 {
        self.origin + self.velocity * t + self.acceleration * (0.5 * t * t)
    }
    fn turns(self, limit: f64) -> [f64; 4] {
        let mut times = [0.0, limit, limit, limit];
        for (slot, axis) in [0, 2].into_iter().enumerate() {
            if self.acceleration.0[axis] != 0.0 {
                let t = -self.velocity.0[axis] / self.acceleration.0[axis];
                if t > 0.0 && t < limit {
                    times[slot + 2] = t;
                }
            }
        }
        times.sort_by(f64::total_cmp);
        times
    }
}

/// A grid DDA in time. Splitting at X/Z extrema makes each interval monotone;
/// solving boundary times avoids replacing a curved trajectory with a chord.
struct GridWalk {
    path: Path,
    origin: [f64; 2],
    spacing: [f64; 2],
    direction: [i32; 2],
    cell: [i32; 2],
    enter: f64,
    end: f64,
    finished: bool,
}

struct Span {
    cell: [i32; 2],
    enter: f64,
    exit: f64,
}

impl GridWalk {
    fn new(
        path: Path,
        origin: [f64; 2],
        spacing: [f64; 2],
        enter: f64,
        end: f64,
        counts: Option<[usize; 2]>,
    ) -> Self {
        let point = path.at(enter);
        let middle = (enter + end) * 0.5;
        let direction = [0, 2].map(|axis| {
            let v = path.velocity.0[axis] + path.acceleration.0[axis] * middle;
            if v > 0.0 {
                1
            } else if v < 0.0 {
                -1
            } else {
                0
            }
        });
        let cell = std::array::from_fn(|i| {
            let scaled = (point.0[i * 2] - origin[i]) / spacing[i];
            let mut cell = scaled.floor() as i32;
            if direction[i] < 0 && scaled == f64::from(cell) {
                cell -= 1;
            }
            // The enclosing tile already clips the inner interval. Correct only its
            // initial index at rounded entry boundaries, never the physical path.
            if let Some(counts) = counts {
                cell = cell.clamp(0, counts[i] as i32 - 1);
            }
            cell
        });
        Self {
            path,
            origin,
            spacing,
            direction,
            cell,
            enter,
            end,
            finished: false,
        }
    }

    fn boundary_time(&self, i: usize) -> f64 {
        if self.direction[i] == 0 {
            return f64::INFINITY;
        }
        let axis = i * 2;
        let boundary = self.origin[i]
            + f64::from(self.cell[i] + i32::from(self.direction[i] > 0)) * self.spacing[i];
        roots(
            0.5 * self.path.acceleration.0[axis],
            self.path.velocity.0[axis],
            self.path.origin.0[axis] - boundary,
        )
        .into_iter()
        .flatten()
        .filter(|t| {
            t.is_finite()
                && (self.path.velocity.0[axis] + self.path.acceleration.0[axis] * t)
                    * f64::from(self.direction[i])
                    >= 0.0
        })
        .map(|t| t.max(self.enter))
        .min_by(f64::total_cmp)
        .unwrap_or(f64::INFINITY)
    }
}

impl Iterator for GridWalk {
    type Item = Span;
    fn next(&mut self) -> Option<Span> {
        if self.finished {
            return None;
        }
        let next = [self.boundary_time(0), self.boundary_time(1)];
        let exit = next[0].min(next[1]).min(self.end);
        let span = Span {
            cell: self.cell,
            enter: self.enter,
            exit,
        };
        if exit >= self.end {
            self.finished = true;
        } else {
            for (axis, time) in next.into_iter().enumerate() {
                if time <= exit {
                    self.cell[axis] += self.direction[axis];
                }
            }
            self.enter = exit;
        }
        Some(span)
    }
}

impl Environment {
    pub fn raycast(&self, start: Vec3, end: Vec3) -> Result<TerrainTrace, &'static str> {
        if (end - start).length() == 0.0 {
            return Err("ray must have a finite nonzero length");
        }
        self.trace(start, end - start, Vec3::default(), 1.0, 1.0)
    }

    /// Whether all terrain under the X/Z rectangle of `area` lies below the plane
    /// through `point` with normal `up`. Holes are ignored and missing chunks are
    /// not below, so a true answer rules out any contact above that plane.
    pub(crate) fn lies_below(&self, area: Bounds, point: Vec3, up: Vec3) -> bool {
        let tiles = [0, 2].map(|axis| {
            area.range(axis)
                .map(|edge| (edge / self.chunk_size).floor() as i32)
        });
        (tiles[0][0]..=tiles[0][1]).all(|x| {
            (tiles[1][0]..=tiles[1][1]).all(|z| {
                let Some(chunk) = self.chunks.get(&[x, z]) else {
                    return false;
                };
                let counts = [chunk.width - 5, chunk.height - 5];
                let [columns, rows] = [(0, x), (1, z)].map(|(index, tile)| {
                    let spacing = self.chunk_size / counts[index] as f64;
                    let origin = f64::from(tile) * self.chunk_size;
                    let [low, high] = area
                        .range(index * 2)
                        .map(|edge| ((edge - origin) / spacing).floor().max(0.) as usize);
                    low..=high.min(counts[index] - 1)
                });
                columns.into_iter().all(|column| {
                    rows.clone().all(|row| {
                        chunk
                            .faces([column, row], self.chunk_size)
                            .into_iter()
                            .flatten()
                            .all(|vertex| (vertex - point).dot(up) < 0.)
                    })
                })
            })
        })
    }

    pub(crate) fn trace(
        &self,
        origin: Vec3,
        velocity: Vec3,
        acceleration: Vec3,
        seconds: f64,
        limit: f64,
    ) -> Result<TerrainTrace, &'static str> {
        self.trace_budget(
            Path {
                origin,
                velocity,
                acceleration,
            },
            seconds,
            limit,
            MAX_VISITS,
        )
    }

    fn trace_budget(
        &self,
        path: Path,
        seconds: f64,
        limit: f64,
        mut remaining: usize,
    ) -> Result<TerrainTrace, &'static str> {
        if !path.origin.finite()
            || !path.velocity.finite()
            || !path.acceleration.finite()
            || !seconds.is_finite()
            || seconds <= 0.0
            || !limit.is_finite()
            || !(0.0..=seconds).contains(&limit)
            || path.origin.0.iter().any(|v| v.abs() > 1_000_000.0)
        {
            return Err("invalid terrain trace");
        }
        // Check all three coordinate extrema for arithmetic overflow, including Y.
        if !path.at(limit).finite() {
            return Err("terrain trajectory overflow");
        }
        for axis in 0..3 {
            if path.acceleration.0[axis] != 0.0 {
                let t = -path.velocity.0[axis] / path.acceleration.0[axis];
                if t > 0.0 && t < limit && !path.at(t).finite() {
                    return Err("terrain trajectory overflow");
                }
            }
        }
        let spend = |remaining: &mut usize| -> Result<(), &'static str> {
            *remaining = remaining.checked_sub(1).ok_or("terrain_query_budget")?;
            Ok(())
        };
        for interval in path.turns(limit).windows(2) {
            if interval[0] == interval[1] {
                continue;
            }
            let tiles = GridWalk::new(
                path,
                [0.0; 2],
                [self.chunk_size; 2],
                interval[0],
                interval[1],
                None,
            );
            for tile in tiles {
                spend(&mut remaining)?;
                if tile.exit <= tile.enter {
                    continue;
                }
                let Some(chunk) = self.chunks.get(&tile.cell) else {
                    return Ok(TerrainTrace::UnknownTerrain {
                        fraction: tile.enter / seconds,
                        chunk: tile.cell,
                    });
                };
                let origin = [
                    f64::from(tile.cell[0]) * self.chunk_size,
                    f64::from(tile.cell[1]) * self.chunk_size,
                ];
                let counts = [chunk.width - 5, chunk.height - 5];
                let spacing = counts.map(|n| self.chunk_size / n as f64);
                let cells =
                    GridWalk::new(path, origin, spacing, tile.enter, tile.exit, Some(counts));
                for span in cells {
                    spend(&mut remaining)?;
                    if span.exit <= span.enter {
                        continue;
                    }
                    if (0..2).any(|i| span.cell[i] < 0 || span.cell[i] >= counts[i] as i32) {
                        return Err("terrain cell traversal escaped its tile");
                    }
                    let cell = span.cell.map(|v| v as usize);
                    if let Some(mask) = &chunk.holes {
                        // Hole and height grids can have different dimensions. Partition by
                        // both rather than deleting a whole coarse height triangle for one hole.
                        let counts = [mask.width, mask.height];
                        let holes = GridWalk::new(
                            path,
                            origin,
                            counts.map(|n| self.chunk_size / n as f64),
                            span.enter,
                            span.exit,
                            Some(counts),
                        );
                        for hole_span in holes {
                            spend(&mut remaining)?;
                            if hole_span.exit <= hole_span.enter {
                                continue;
                            }
                            if let Some(hit) = chunk.trace_cell(
                                path,
                                cell,
                                self.chunk_size,
                                seconds,
                                hole_span.enter,
                                hole_span.exit,
                            ) {
                                return Ok(TerrainTrace::Hit { hit });
                            }
                        }
                    } else if let Some(hit) = chunk.trace_cell(
                        path,
                        cell,
                        self.chunk_size,
                        seconds,
                        span.enter,
                        span.exit,
                    ) {
                        return Ok(TerrainTrace::Hit { hit });
                    }
                }
            }
        }
        Ok(TerrainTrace::Clear)
    }
}

impl HeightChunk {
    fn trace_cell(
        &self,
        path: Path,
        cell: [usize; 2],
        size: f64,
        seconds: f64,
        begin: f64,
        end: f64,
    ) -> Option<TerrainHit> {
        let mut best: Option<TerrainHit> = None;
        for (triangle, vertices) in self.faces(cell, size).into_iter().enumerate() {
            triangle_crossings_range(
                vertices,
                path.origin,
                path.velocity,
                path.acceleration,
                begin,
                end,
                |contact| {
                    if best
                        .as_ref()
                        .is_some_and(|old| contact.time / seconds >= old.fraction)
                    {
                        return;
                    }
                    let point = contact.position;
                    if self.holes.as_ref().is_some_and(|mask| {
                        !mask.solid_contact(
                            point.0[0] - f64::from(self.coordinate[0]) * size,
                            point.0[2] - f64::from(self.coordinate[1]) * size,
                            size,
                        )
                    }) {
                        return;
                    }
                    best = Some(TerrainHit {
                        fraction: contact.time / seconds,
                        position: point,
                        normal: contact.normal,
                        chunk: self.coordinate,
                        cell,
                        triangle: triangle as u8,
                    });
                },
            );
        }
        best
    }

    fn faces(&self, cell: [usize; 2], size: f64) -> [[Vec3; 3]; 2] {
        let point = |dx: usize, dz: usize| {
            let x = cell[0] + dx;
            let z = cell[1] + dz;
            Vec3([
                f64::from(self.coordinate[0]) * size + x as f64 * size / (self.width - 5) as f64,
                f64::from(self.heights_mm[(z + 2) * self.width + x + 2] as f32 * 0.001f32),
                f64::from(self.coordinate[1]) * size + z as f64 * size / (self.height - 5) as f64,
            ])
        };
        let p00 = point(0, 0);
        let p10 = point(1, 0);
        let p01 = point(0, 1);
        let p11 = point(1, 1);
        if (cell[0] ^ cell[1]) & 1 == 0 {
            [[p00, p11, p10], [p00, p01, p11]]
        } else {
            [[p00, p01, p10], [p11, p10, p01]]
        }
    }
}

impl HoleMask {
    /// Collision faces are closed sets: the boundary of a clear mask cell can
    /// support a contact. This is geometric footprint clipping, deliberately
    /// separate from the native float32 point-hole lookup used by query().
    fn solid_contact(&self, x: f64, z: f64, size: f64) -> bool {
        let indices = |position: f64, count: usize| {
            let scaled = position * count as f64 / size;
            let nearest = scaled.round();
            let tolerance = f64::EPSILON * 64.0 * scaled.abs().max(1.0);
            let index = scaled.floor() as i32;
            if (scaled - nearest).abs() <= tolerance {
                [nearest as i32 - 1, nearest as i32]
            } else {
                [index, index]
            }
        };
        for ix in indices(x, self.width) {
            for iz in indices(z, self.height) {
                if ix >= 0
                    && ix < self.width as i32
                    && iz >= 0
                    && iz < self.height as i32
                    && self.bytes[iz as usize * self.width.div_ceil(8) + ix as usize / 8]
                        & (1 << (ix as usize & 7))
                        == 0
                {
                    return true;
                }
            }
        }
        false
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::assets::MapIdentity;
    use crate::environment::EnvironmentAsset;

    fn chunk(coordinate: [i32; 2]) -> HeightChunk {
        HeightChunk {
            coordinate,
            width: 9,
            height: 9,
            heights_mm: vec![0; 81],
            holes: None,
        }
    }

    fn environment(chunks: Vec<HeightChunk>) -> Environment {
        Environment::new(EnvironmentAsset {
            format: "wot-environment-prototype-v1".into(),
            identity: MapIdentity {
                client_build: crate::CLIENT_BUILD.into(),
                map: "06_ensk".into(),
            },
            chunk_size: 100.,
            bounds: [-1, 1, -1, 1],
            chunks,
            water_cells: vec![],
        })
        .unwrap()
    }

    fn hit(trace: TerrainTrace) -> TerrainHit {
        let TerrainTrace::Hit { hit } = trace else {
            panic!("expected a terrain hit: {trace:?}")
        };
        hit
    }

    #[test]
    fn vertical_contacts_have_facing_normals_and_closed_endpoints() {
        let env = environment(vec![chunk([-1, -1]), chunk([0, 0])]);
        let down = hit(env
            .raycast(Vec3([-25., 10., -25.]), Vec3([-25., -10., -25.]))
            .unwrap());
        assert_eq!(down.fraction, 0.5);
        assert_eq!(down.chunk, [-1, -1]);
        assert_eq!(down.normal, Vec3([0., 1., 0.]));
        let up = hit(env
            .raycast(Vec3([25., -10., 25.]), Vec3([25., 10., 25.]))
            .unwrap());
        assert_eq!(up.normal, Vec3([0., -1., 0.]));
        assert_eq!(
            hit(env
                .raycast(Vec3([25., 10., 25.]), Vec3([25., 0., 25.]))
                .unwrap())
            .fraction,
            1.0
        );
        assert_eq!(
            hit(env
                .raycast(Vec3([25., 0., 25.]), Vec3([25., 10., 25.]))
                .unwrap())
            .fraction,
            0.0
        );
    }

    #[test]
    fn oblique_traces_cross_cells_tiles_and_negative_boundary_starts() {
        let env = environment(vec![chunk([-1, 0]), chunk([0, 0])]);
        for (a, b) in [
            (Vec3([1., 10., 10.]), Vec3([99., -10., 10.])),
            (Vec3([99., 10., 10.]), Vec3([1., -10., 10.])),
            (Vec3([-90., 10., 20.]), Vec3([90., -10., 20.])),
            (Vec3([100., 10., 10.]), Vec3([10., -10., 10.])),
        ] {
            let contact = hit(env.raycast(a, b).unwrap());
            assert!((contact.fraction - 0.5).abs() < 1e-12);
            assert!((contact.position - (a + b) * 0.5).length() < 1e-10);
        }
    }

    #[test]
    fn holes_remove_only_their_footprint_and_closed_clear_edges_support_contacts() {
        let mut data = chunk([0, 0]);
        data.holes = Some(HoleMask {
            width: 8,
            height: 8,
            bytes: vec![1, 0, 0, 0, 0, 0, 0, 0],
        });
        let env = environment(vec![data]);
        assert!(matches!(
            env.raycast(Vec3([5., 10., 5.]), Vec3([5., -10., 5.]))
                .unwrap(),
            TerrainTrace::Clear
        ));
        assert_eq!(
            hit(env
                .raycast(Vec3([20., 10., 5.]), Vec3([20., -10., 5.]))
                .unwrap())
            .fraction,
            0.5
        );
        let edge = hit(env
            .raycast(Vec3([5., 0., 5.]), Vec3([30., 0., 5.]))
            .unwrap());
        assert!((edge.position.0[0] - 12.5).abs() < 1e-12);
        assert_eq!(
            hit(env
                .raycast(Vec3([5., 0., 5.]), Vec3([12.5, 0., 5.]))
                .unwrap())
            .fraction,
            1.0
        );
        let mut data = chunk([0, 0]);
        data.holes = Some(HoleMask {
            width: 8,
            height: 8,
            bytes: vec![2, 0, 0, 0, 0, 0, 0, 0],
        });
        let env = environment(vec![data]);
        let edge = hit(env
            .raycast(Vec3([20., 0., 5.]), Vec3([5., 0., 5.]))
            .unwrap());
        assert!((edge.position.0[0] - 12.5).abs() < 1e-12);
    }

    #[test]
    fn curved_trace_checks_both_plane_roots_after_a_hole_and_splits_at_turns() {
        let mut data = chunk([0, 0]);
        data.holes = Some(HoleMask {
            width: 8,
            height: 8,
            bytes: vec![1, 0, 0, 0, 0, 0, 0, 0],
        });
        let env = environment(vec![data]);
        let land = hit(env
            .trace(
                Vec3([5., 0., 5.]),
                Vec3([10., 10., 0.]),
                Vec3([0., -10., 0.]),
                3.,
                3.,
            )
            .unwrap());
        assert!((land.fraction - 2. / 3.).abs() < 1e-12);
        assert!((land.position - Vec3([25., 0., 5.])).length() < 1e-10);
        let env = environment(vec![chunk([0, 0])]);
        let turn = hit(env
            .trace(
                Vec3([10., 10., 10.]),
                Vec3([40., -10., 30.]),
                Vec3([-40., 0., -20.]),
                2.,
                2.,
            )
            .unwrap());
        assert_eq!(turn.fraction, 0.5);
        assert!((turn.position - Vec3([30., 0., 30.])).length() < 1e-10);
        let mut raised = chunk([0, 0]);
        raised.heights_mm.fill(4000);
        let env = environment(vec![raised]);
        let curved = hit(env
            .trace(
                Vec3([10., 0., 10.]),
                Vec3([10., 10., 0.]),
                Vec3([0., -10., 0.]),
                2.,
                2.,
            )
            .unwrap());
        assert!((curved.fraction - (1. - 0.2f64.sqrt()) / 2.).abs() < 1e-10);
    }

    #[test]
    fn missing_coverage_returns_its_frontier_even_when_a_curve_returns_to_the_map() {
        let env = environment(vec![chunk([0, 0])]);
        let TerrainTrace::UnknownTerrain { fraction, chunk } = env
            .raycast(Vec3([10., 10., 10.]), Vec3([150., 10., 10.]))
            .unwrap()
        else {
            panic!("missing frontier")
        };
        assert_eq!(chunk, [1, 0]);
        assert!((fraction - 90. / 140.).abs() < 1e-12);
        assert!(matches!(
            env.raycast(Vec3([-5., 10., 10.]), Vec3([50., -10., 10.]))
                .unwrap(),
            TerrainTrace::UnknownTerrain { fraction: 0.0, .. }
        ));
        let TerrainTrace::UnknownTerrain { fraction, .. } = env
            .trace(
                Vec3([10., 10., 10.]),
                Vec3([200., 0., 0.]),
                Vec3([-200., 0., 0.]),
                2.,
                2.,
            )
            .unwrap()
        else {
            panic!("curve left the map")
        };
        assert!((fraction - (1. - 0.1f64.sqrt()) / 2.).abs() < 1e-12);
    }

    #[test]
    fn budget_exhaustion_is_an_error_and_never_a_clear_verdict() {
        let env = environment(vec![chunk([0, 0])]);
        let path = Path {
            origin: Vec3([10., 10., 10.]),
            velocity: Vec3([0., -20., 0.]),
            acceleration: Vec3::default(),
        };
        assert_eq!(
            env.trace_budget(path, 1., 1., 1).unwrap_err(),
            "terrain_query_budget"
        );
        assert!(matches!(
            env.trace_budget(path, 1., 1., 2).unwrap(),
            TerrainTrace::Hit { .. }
        ));
    }

    #[test]
    fn grid_traversal_matches_exhaustive_faces_for_a_deterministic_curve_corpus() {
        for holes in [false, true] {
            let mut data = chunk([0, 0]);
            for (i, height) in data.heights_mm.iter_mut().enumerate() {
                *height = ((i * 479) % 5000) as i32;
            }
            if holes {
                data.holes = Some(HoleMask {
                    width: 8,
                    height: 8,
                    bytes: vec![0x55, 0xaa, 0x55, 0xaa, 0x55, 0xaa, 0x55, 0xaa],
                });
            }
            let env = environment(vec![data]);
            let chunk = &env.chunks[&[0, 0]];
            let mut seed = 711u64;
            for _ in 0..512 {
                let mut random = || {
                    seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1);
                    (seed >> 32) as f64 / u32::MAX as f64
                };
                let path = Path {
                    origin: Vec3([
                        30. + 40. * random(),
                        -10. + 30. * random(),
                        30. + 40. * random(),
                    ]),
                    velocity: Vec3([
                        -20. + 40. * random(),
                        -10. + 20. * random(),
                        -20. + 40. * random(),
                    ]),
                    acceleration: Vec3([
                        -5. + 10. * random(),
                        -20. * random(),
                        -5. + 10. * random(),
                    ]),
                };
                let mut expected: Option<TerrainHit> = None;
                for x in 0..4 {
                    for z in 0..4 {
                        if let Some(contact) = chunk.trace_cell(path, [x, z], 100., 1., 0., 1.) {
                            if expected.is_none_or(|old| contact.fraction < old.fraction) {
                                expected = Some(contact);
                            }
                        }
                    }
                }
                let actual = env
                    .trace(path.origin, path.velocity, path.acceleration, 1., 1.)
                    .unwrap();
                match (actual, expected) {
                    (TerrainTrace::Clear, None) => {}
                    (TerrainTrace::Hit { hit }, Some(expected)) => assert!(
                        (hit.fraction - expected.fraction).abs() < 1e-10,
                        "{actual:?} vs {expected:?}"
                    ),
                    pair => panic!("traversal disagrees with exhaustive faces: {pair:?}"),
                }
            }
        }
    }
}
