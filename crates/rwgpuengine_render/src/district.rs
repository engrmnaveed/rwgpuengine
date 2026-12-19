//! Streaming district chunks by distance band (ADR 0039).
//!
//! [`DistrictStream`] keeps a cache of baked [`ChunkMesh`]es keyed by
//! [`ChunkId`]. Each frame it finds the blocks and bent roads within the
//! template's three bands (`bands = [near, full, far]`, default
//! `[90, 260, 900]` m), builds any chunk not yet cached, and drops every chunk
//! whose block moved out of reach or changed band. Both renderers read the
//! resulting [`RenderList::chunks`](crate::RenderList::chunks).

#[cfg(feature = "city")]
mod city;

use std::sync::Arc;

use rwgpuengine_core::math::sin_cos_deg64;
#[cfg(feature = "district")]
use rwgpuengine_data::district::band_for;
use rwgpuengine_data::district::{
    BAY, Band, BuildingSolid, KERB, Mat, PostKind, RoadSegment, SolidKind, arch_segments, block_rng, building_solids,
    corner_turrets, kerbside_points, lots_of_block, posts_of_block,
};
use rwgpuengine_data::template::OPEN_WORLD_BANDS;
use rwgpuengine_data::{DistrictDef, ZoneKind};
use rwgpuengine_sim::World;

use crate::chunk::{ChunkFace, ChunkId, ChunkLamp, ChunkMesh, ChunkRef};
use crate::list::Light;
use crate::reference::shade;

/// Counters reported by [`DistrictStream`] for tests and streaming benchmarks.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct StreamStats {
    pub active_chunks: usize,
    pub active_bytes: usize,
    pub built_last: usize,
    pub dropped_last: usize,
    pub built_total: u64,
    pub dropped_total: u64,
    pub peak_chunks: usize,
    pub peak_bytes: usize,
}

/// Per-session cache of streamed district chunks (sorted by [`ChunkId`]).
#[derive(Clone, Debug)]
pub struct DistrictStream {
    pub bands: [f64; 3],
    cache: Vec<(ChunkId, Arc<ChunkMesh>)>,
    pub stats: StreamStats,
}

impl Default for DistrictStream {
    fn default() -> DistrictStream {
        DistrictStream::new(OPEN_WORLD_BANDS)
    }
}

impl DistrictStream {
    pub fn new(bands: [f64; 3]) -> DistrictStream {
        DistrictStream { bands, cache: Vec::new(), stats: StreamStats::default() }
    }

    /// Update the cache for `eye` (world metres) and return the active chunks
    /// in deterministic [`ChunkId`] order.
    #[inline(never)]
    #[cfg(feature = "district")]
    pub fn stream(&mut self, world: &World, eye: [f64; 3], light: &Light) -> Vec<ChunkRef> {
        let Some(dw) = &world.district else {
            self.cache.clear();
            self.stats.active_chunks = 0;
            self.stats.active_bytes = 0;
            self.stats.built_last = 0;
            self.stats.dropped_last = 0;
            return Vec::new();
        };
        let def = &dw.def;
        let bent = &dw.bent_roads;
        let has_traffic = world.traffic.is_some();
        let hash = if has_traffic { dw.hash ^ 0x5452_4146 } else { dw.hash };
        let [nx, ny] = def.blocks;
        let [px, py] = def.pitch();
        let far = self.bands[2];

        let bx0 = (((eye[0] - far) / px).floor() as i64).clamp(0, i64::from(nx)) as u32;
        let bx1 = (((eye[0] + far) / px).floor() as i64 + 1).clamp(0, i64::from(nx)) as u32;
        let by0 = (((eye[1] - far) / py).floor() as i64).clamp(0, i64::from(ny)) as u32;
        let by1 = (((eye[1] + far) / py).floor() as i64 + 1).clamp(0, i64::from(ny)) as u32;

        // Visit `kind = 0` in `(bx, by)` order and then `kind = 1` in `seg_i` order, which is
        // already strictly ascending in `ChunkId` so we merge against `self.cache` in linear time.
        let mut next: Vec<(ChunkId, Arc<ChunkMesh>)> = Vec::with_capacity(self.cache.len());
        let mut old_i = 0usize;
        let mut kept = 0usize;
        let mut built_now = 0usize;

        let mut reuse_or_build = |id: ChunkId, build: &mut dyn FnMut() -> ChunkMesh| {
            while old_i < self.cache.len() && self.cache[old_i].0 < id {
                old_i += 1;
            }
            let mesh = if old_i < self.cache.len() && self.cache[old_i].0 == id {
                kept += 1;
                let m = self.cache[old_i].1.clone();
                old_i += 1;
                m
            } else {
                built_now += 1;
                Arc::new(build())
            };
            next.push((id, mesh));
        };

        for bx in bx0..bx1 {
            for by in by0..by1 {
                let lo = [f64::from(bx) * px, f64::from(by) * py];
                let hi = [lo[0] + px, lo[1] + py];
                let Some(band) = band_for(eye, lo, hi, self.bands) else { continue };
                let id = ChunkId { district: hash, kind: 0, bx, by, band: band as u8 };
                reuse_or_build(id, &mut || build_block_chunk(def, bent, id, bx, by, band, has_traffic, light));
            }
        }

        // Stream bent `[[road]]` segments by the same distance bands.
        for (seg_i, seg) in bent.iter().enumerate() {
            let pad = seg.half_corridor();
            let lo = [seg.from[0].min(seg.to[0]) - pad, seg.from[1].min(seg.to[1]) - pad];
            let hi = [seg.from[0].max(seg.to[0]) + pad, seg.from[1].max(seg.to[1]) + pad];
            let Some(band) = band_for(eye, lo, hi, self.bands) else { continue };
            // Bent roads use two visual tiers: detailed (Near/Full) and bare (Bare).
            let rband = if band == Band::Bare { Band::Bare } else { Band::Full };
            let id = ChunkId { district: hash, kind: 1, bx: seg_i as u32, by: 0, band: rband as u8 };
            reuse_or_build(id, &mut || build_bent_road_chunk(seg, id, rband, light));
        }

        debug_assert!(next.windows(2).all(|w| w[0].0 < w[1].0));
        self.commit(next, kept, built_now)
    }

    fn commit(&mut self, next: Vec<(ChunkId, Arc<ChunkMesh>)>, kept: usize, built_now: usize) -> Vec<ChunkRef> {
        let dropped_now = self.cache.len() - kept;
        self.cache = next;

        let active_bytes: usize = self.cache.iter().map(|(_, c)| c.memory_bytes()).sum();
        self.stats.active_chunks = self.cache.len();
        self.stats.active_bytes = active_bytes;
        self.stats.built_last = built_now;
        self.stats.dropped_last = dropped_now;
        self.stats.built_total += built_now as u64;
        self.stats.dropped_total += dropped_now as u64;
        self.stats.peak_chunks = self.stats.peak_chunks.max(self.stats.active_chunks);
        self.stats.peak_bytes = self.stats.peak_bytes.max(active_bytes);

        self.cache.iter().map(|(_, c)| ChunkRef(c.clone())).collect()
    }
}

/// Helper that accumulates flat convex polygons into a [`ChunkMesh`].
struct Builder<'a> {
    points: Vec<[f32; 3]>,
    faces: Vec<ChunkFace>,
    lamps: Vec<ChunkLamp>,
    lo: [f32; 3],
    hi: [f32; 3],
    light: &'a Light,
    group: u16,
}

impl<'a> Builder<'a> {
    fn new(light: &'a Light) -> Builder<'a> {
        Builder {
            points: Vec::with_capacity(512),
            faces: Vec::with_capacity(256),
            lamps: Vec::new(),
            lo: [f32::INFINITY; 3],
            hi: [f32::NEG_INFINITY; 3],
            light,
            group: 0,
        }
    }

    #[inline(never)]
    fn point(&mut self, p: [f64; 3]) -> u32 {
        let q = [p[0] as f32, p[1] as f32, p[2] as f32];
        for k in 0..3 {
            self.lo[k] = self.lo[k].min(q[k]);
            self.hi[k] = self.hi[k].max(q[k]);
        }
        let idx = self.points.len() as u32;
        self.points.push(q);
        idx
    }

    #[inline(never)]
    fn poly(&mut self, pts: &[[f64; 3]], mat: Mat, rank: u8) {
        if pts.len() < 3 {
            return;
        }
        let e1 = [pts[1][0] - pts[0][0], pts[1][1] - pts[0][1], pts[1][2] - pts[0][2]];
        let e2 = [pts[2][0] - pts[0][0], pts[2][1] - pts[0][1], pts[2][2] - pts[0][2]];
        let cx = e1[1] * e2[2] - e1[2] * e2[1];
        let cy = e1[2] * e2[0] - e1[0] * e2[2];
        let cz = e1[0] * e2[1] - e1[1] * e2[0];
        let len = (cx * cx + cy * cy + cz * cz).sqrt();
        if len <= 1e-9 {
            return;
        }
        let normal = [(cx / len) as f32, (cy / len) as f32, (cz / len) as f32];
        let level =
            (normal[0].abs() < 1e-4 && normal[1].abs() < 1e-4 && normal[2].abs() > 0.999).then_some(pts[0][2] as f32);
        let eff_rank = if level.is_some() { rank.max(1) } else { 0 };
        let shaded = shade(mat.color, self.light.shade(normal));

        if pts.len() <= 4 {
            let mut corners = [u32::MAX; 4];
            for (k, &p) in pts.iter().enumerate() {
                corners[k] = self.point(p);
            }
            self.faces.push(ChunkFace {
                corners,
                normal,
                level,
                rank: eff_rank,
                color: mat.color,
                shaded,
                texture: mat.texture,
                glass: mat.glass,
                glow: mat.glow,
                group: self.group,
            });
        } else {
            // Convex polygon > 4 corners: fan of triangles (same cut as `model::bake`).
            let p0 = self.point(pts[0]);
            let mut prev = self.point(pts[1]);
            for &p in &pts[2..] {
                let cur = self.point(p);
                self.faces.push(ChunkFace {
                    corners: [p0, prev, cur, u32::MAX],
                    normal,
                    level,
                    rank: eff_rank,
                    color: mat.color,
                    shaded,
                    texture: mat.texture,
                    glass: mat.glass,
                    glow: mat.glow,
                    group: self.group,
                });
                prev = cur;
            }
        }
    }

    #[inline(never)]
    fn box_world(&mut self, at: [f64; 3], size: [f64; 3], mat: Mat, rank: u8) {
        if size[0] <= 1e-4 || size[1] <= 1e-4 || size[2] <= 1e-4 {
            return;
        }
        let c: [[f64; 3]; 8] = std::array::from_fn(|i| {
            [
                at[0] + if i & 1 != 0 { size[0] } else { 0.0 },
                at[1] + if i & 2 != 0 { size[1] } else { 0.0 },
                at[2] + if i & 4 != 0 { size[2] } else { 0.0 },
            ]
        });
        for quad in [[1, 3, 7, 5], [0, 4, 6, 2], [2, 6, 7, 3], [0, 1, 5, 4], [4, 5, 7, 6], [0, 2, 3, 1]] {
            self.poly(&[c[quad[0]], c[quad[1]], c[quad[2]], c[quad[3]]], mat, rank);
        }
    }

    /// Flat top-only rectangle at height `z` (for road stripes / markings).
    #[inline(never)]
    fn flat_quad(&mut self, pts: [[f64; 3]; 4], mat: Mat, rank: u8) {
        self.poly(&pts, mat, rank);
    }

    #[inline(never)]
    #[allow(clippy::too_many_arguments)]
    fn rect_z(&mut self, x0: f64, y0: f64, x1: f64, y1: f64, z: f64, mat: Mat, rank: u8) {
        self.poly(&[[x0, y0, z], [x1, y0, z], [x1, y1, z], [x0, y1, z]], mat, rank);
    }

    #[inline(never)]
    fn box_xf(
        &mut self,
        at: [f64; 3],
        size: [f64; 3],
        tilt_x: f64,
        mat: Mat,
        to_world: &dyn Fn([f64; 3]) -> [f64; 3],
        rank: u8,
    ) {
        self.box_xf_inset(at, size, tilt_x, 0.0, mat, to_world, rank);
    }

    #[inline(never)]
    #[allow(clippy::too_many_arguments)]
    fn box_xf_inset(
        &mut self,
        at: [f64; 3],
        size: [f64; 3],
        tilt_x: f64,
        front_inset: f64,
        mat: Mat,
        to_world: &dyn Fn([f64; 3]) -> [f64; 3],
        rank: u8,
    ) {
        let [ax, ay, az] = at;
        let [sx, sy, sz] = size;
        let (sn, cs) = if tilt_x != 0.0 { sin_cos_deg64(tilt_x) } else { (0.0, 1.0) };
        let my = ay + sy * 0.5;
        let mz = az + sz * 0.5;
        let mut c = [[0.0f64; 3]; 8];
        for (i, slot) in c.iter_mut().enumerate() {
            let x = ax + if i & 1 != 0 { sx } else { 0.0 };
            let y0 = ay + if i & 2 != 0 { sy } else { 0.0 } - my;
            let z0 = az + if i & 4 != 0 { sz } else { 0.0 } - mz;
            *slot = to_world([x, my + y0 * cs - z0 * sn, mz + y0 * sn + z0 * cs]);
        }
        const QUADS: [[usize; 4]; 6] =
            [[1, 3, 7, 5], [0, 4, 6, 2], [2, 6, 7, 3], [0, 1, 5, 4], [4, 5, 7, 6], [0, 2, 3, 1]];
        for (qi, q) in QUADS.iter().enumerate() {
            if qi == 3 && front_inset > 0.0 && sx > 2.0 * front_inset + 1e-4 {
                let x0 = ax + front_inset;
                let x1 = ax + sx - front_inset;
                self.poly(
                    &[
                        to_world([x0, ay, az]),
                        to_world([x1, ay, az]),
                        to_world([x1, ay, az + sz]),
                        to_world([x0, ay, az + sz]),
                    ],
                    mat,
                    rank,
                );
                continue;
            }
            self.poly(&[c[q[0]], c[q[1]], c[q[2]], c[q[3]]], mat, rank);
        }
    }

    #[inline(never)]
    fn cyl_xf(
        &mut self,
        sides: u8,
        at: [f64; 3],
        size: [f64; 3],
        mat: Mat,
        to_world: &dyn Fn([f64; 3]) -> [f64; 3],
        rank: u8,
    ) {
        let n = sides.max(3) as usize;
        let [ax, ay, az] = at;
        let [sx, sy, sz] = size;
        let (rx, ry) = (sx * 0.5, sy * 0.5);
        let (cx, cy) = (ax + rx, ay + ry);
        let mut bot = Vec::with_capacity(n);
        let mut top = Vec::with_capacity(n);
        for i in 0..n {
            let (sn, cs) = sin_cos_deg64(360.0 * i as f64 / n as f64);
            bot.push(to_world([cx + rx * cs, cy + ry * sn, az]));
            top.push(to_world([cx + rx * cs, cy + ry * sn, az + sz]));
        }
        self.push_extruded(&bot, &mut top, true, mat, rank);
    }

    #[inline(never)]
    fn cone_xf(
        &mut self,
        sides: u8,
        at: [f64; 3],
        size: [f64; 3],
        mat: Mat,
        to_world: &dyn Fn([f64; 3]) -> [f64; 3],
        rank: u8,
    ) {
        let n = sides.max(3) as usize;
        let [ax, ay, az] = at;
        let [sx, sy, sz] = size;
        let (rx, ry) = (sx * 0.5, sy * 0.5);
        let (cx, cy) = (ax + rx, ay + ry);
        let apex = to_world([cx, cy, az + sz]);
        let mut bot = Vec::with_capacity(n);
        for i in 0..n {
            let (sn, cs) = sin_cos_deg64(360.0 * i as f64 / n as f64);
            bot.push(to_world([cx + rx * cs, cy + ry * sn, az]));
        }
        for i in 0..n {
            let j = (i + 1) % n;
            self.poly(&[bot[i], bot[j], apex], mat, rank);
        }
        bot.reverse();
        self.poly(&bot, mat, rank);
    }

    /// Emit a [`BuildingSolid`] transformed by `to_world`.
    #[inline(never)]
    fn push_extruded(&mut self, front: &[[f64; 3]], back: &mut [[f64; 3]], flip_sides: bool, mat: Mat, rank: u8) {
        let n = front.len();
        for i in 0..n {
            let j = (i + 1) % n;
            let quad = if flip_sides {
                [front[i], front[j], back[j], back[i]]
            } else {
                [front[i], back[i], back[j], front[j]]
            };
            self.poly(&quad, mat, rank);
        }
        if flip_sides {
            self.poly(back, mat, rank);
            let mut rev = front.to_vec();
            rev.reverse();
            self.poly(&rev, mat, rank);
        } else {
            self.poly(front, mat, rank);
            back.reverse();
            self.poly(back, mat, rank);
        }
    }

    #[inline(never)]
    fn solid(&mut self, s: &BuildingSolid, to_world: &dyn Fn([f64; 3]) -> [f64; 3], rank: u8) {
        let [ax, ay, az] = s.at;
        let [sx, sy, sz] = s.size;
        match &s.kind {
            SolidKind::Box { tilt_x } => self.box_xf(s.at, s.size, *tilt_x, s.mat, to_world, rank),
            SolidKind::CoreBox => self.box_xf_inset(s.at, s.size, 0.0, 0.20, s.mat, to_world, rank),
            SolidKind::Roof { ridge_y } => {
                let p = |x, y, z| to_world([ax + x * sx, ay + y * sy, az + z * sz]);
                let (b0, b1, b2, b3) = (p(0.0, 0.0, 0.0), p(1.0, 0.0, 0.0), p(1.0, 1.0, 0.0), p(0.0, 1.0, 0.0));
                if !ridge_y {
                    let (r0, r1) = (p(0.0, 0.5, 1.0), p(1.0, 0.5, 1.0));
                    self.poly(&[b0, b1, r1, r0], s.mat, rank);
                    self.poly(&[b2, b3, r0, r1], s.mat, rank);
                    self.poly(&[b3, b0, r0], s.mat, rank);
                    self.poly(&[b1, b2, r1], s.mat, rank);
                } else {
                    let (r0, r1) = (p(0.5, 0.0, 1.0), p(0.5, 1.0, 1.0));
                    self.poly(&[b1, b2, r1, r0], s.mat, rank);
                    self.poly(&[b3, b0, r0, r1], s.mat, rank);
                    self.poly(&[b0, b1, r0], s.mat, rank);
                    self.poly(&[b2, b3, r1], s.mat, rank);
                }
                self.poly(&[b0, b3, b2, b1], s.mat, rank);
            }
            SolidKind::Cylinder { sides } => self.cyl_xf(*sides, s.at, s.size, s.mat, to_world, rank),
            SolidKind::Cone { sides } => self.cone_xf(*sides, s.at, s.size, s.mat, to_world, rank),
            SolidKind::Prism { outline } => {
                if outline.len() < 3 {
                    return;
                }
                let front: Vec<[f64; 3]> =
                    outline.iter().map(|c| to_world([ax + c[0] * sx, ay, az + c[1] * sz])).collect();
                let mut back: Vec<[f64; 3]> =
                    outline.iter().map(|c| to_world([ax + c[0] * sx, ay + sy, az + c[1] * sz])).collect();
                self.push_extruded(&front, &mut back, false, s.mat, rank);
            }
            SolidKind::Arch => {
                for seg in arch_segments() {
                    let sub = BuildingSolid {
                        kind: SolidKind::Prism { outline: seg.to_vec() },
                        at: s.at,
                        size: s.size,
                        mat: s.mat,
                    };
                    self.solid(&sub, to_world, rank);
                }
            }
            SolidKind::Mansard { ring } => {
                if ring.len() < 3 {
                    return;
                }
                let left: Vec<[f64; 3]> = ring.iter().map(|c| to_world([ax, c[0], c[1]])).collect();
                let mut right: Vec<[f64; 3]> = ring.iter().map(|c| to_world([ax + sx, c[0], c[1]])).collect();
                self.push_extruded(&left, &mut right, false, s.mat, rank);
            }
        }
    }

    fn finish(self, id: ChunkId, casts_shadow: bool) -> ChunkMesh {
        let bounds = if self.points.is_empty() { [[0.0; 3]; 2] } else { [self.lo, self.hi] };
        ChunkMesh { id, bounds, points: self.points, faces: self.faces, lamps: self.lamps, casts_shadow }
    }
}

fn yaw_transform(origin: [f64; 3], yaw: f64, scale: f64) -> impl Fn([f64; 3]) -> [f64; 3] {
    let (s, c) = sin_cos_deg64(yaw);
    move |p: [f64; 3]| {
        let x = p[0] * scale;
        let y = p[1] * scale;
        let z = p[2] * scale;
        [origin[0] + x * c - y * s, origin[1] + x * s + y * c, origin[2] + z]
    }
}

/// Build one block's chunk mesh (its asphalt skirt, road markings, pavement,
/// buildings, turrets, lamps, trees and street furniture) at `band`.
#[allow(clippy::too_many_arguments)]
#[inline(never)]
pub fn build_block_chunk(
    def: &DistrictDef,
    bent_roads: &[RoadSegment],
    id: ChunkId,
    bx: u32,
    by: u32,
    band: Band,
    has_traffic: bool,
    light: &Light,
) -> ChunkMesh {
    let mut b = Builder::new(light);
    let [px, py] = def.pitch();
    let [bw, bh] = def.block;
    let lo = def.block_lo(bx, by);
    let zone = def.zone(bx, by);
    let near = band == Band::Near;
    let full = band != Band::Bare;

    // Group 0: asphalt street tile covering `[bx * px .. (bx+1) * px] x [by * py .. (by+1) * py]`.
    let asphalt = Mat::of("#4a4c50", "asphalt", false, 0.0);
    let line = Mat::of("#e6e2d4", "plain", false, 0.0);
    let pavers = Mat::of("#bdb8ae", "pavers", false, 0.0);
    let (tx0, ty0) = (f64::from(bx) * px, f64::from(by) * py);
    b.group = 0;
    // Extend outer edge asphalt slightly on border blocks so street border is complete.
    // Rank 2 beats `[ground]` (rank 1) so a larger `[ground]` never paints over a street;
    // road markings sit above it at rank 3.
    let pad_l = if bx == 0 { def.street * 0.5 } else { 0.0 };
    let pad_r = if bx + 1 == def.blocks[0] { def.street * 0.5 } else { 0.0 };
    let pad_b = if by == 0 { def.street * 0.5 } else { 0.0 };
    let pad_t = if by + 1 == def.blocks[1] { def.street * 0.5 } else { 0.0 };
    b.rect_z(tx0 - pad_l, ty0 - pad_b, tx0 + px + pad_r, ty0 + py + pad_t, 0.0, asphalt, 2);

    if full {
        // Dashed centre lines along the north (`ty0`) and west (`tx0`) streets of this block.
        let mut s = 4.0;
        while s + 3.0 < bw {
            let x = lo[0] + s;
            b.rect_z(x, ty0 - 0.07, x + 3.0, ty0 + 0.07, 0.0, line, 3);
            s += 9.0;
        }
        let mut s = 4.0;
        while s + 3.0 < bh {
            let y = lo[1] + s;
            b.rect_z(tx0 - 0.07, y, tx0 + 0.07, y + 3.0, 0.0, line, 3);
            s += 9.0;
        }
        // Crosswalk stripes at the ends of this block's west and north streets.
        let road_w = (def.street - 2.0 * def.pavement).max(2.0);
        for end in [lo[0] + 0.6, lo[0] + bw - 3.0] {
            let mut k = -road_w * 0.5 + 0.4;
            while k + 0.5 < road_w * 0.5 {
                b.rect_z(end, ty0 + k, end + 2.4, ty0 + k + 0.5, 0.0, line, 3);
                k += 1.0;
            }
        }
        for end in [lo[1] + 0.6, lo[1] + bh - 3.0] {
            let mut k = -road_w * 0.5 + 0.4;
            while k + 0.5 < road_w * 0.5 {
                b.rect_z(tx0 + k, end, tx0 + k + 0.5, end + 2.4, 0.0, line, 3);
                k += 1.0;
            }
        }
    }

    // Group 1: pavement slab (subdivided only if a bent road cuts through this block).
    b.group = 1;
    let pav = def.pavement;
    let (px0, py0, pw, ph) = (lo[0] - pav, lo[1] - pav, bw + 2.0 * pav, bh + 2.0 * pav);
    let cut_by_bent = bent_roads.iter().any(|seg| seg.hits_rect([px0, py0], [px0 + pw, py0 + ph], 0.2));
    if !cut_by_bent {
        b.box_world([px0, py0, 0.0], [pw, ph, KERB], pavers, 1);
    } else {
        let step = 3.2;
        let nx_t = ((pw / step).ceil() as u32).max(1);
        let ny_t = ((ph / step).ceil() as u32).max(1);
        let dx = pw / f64::from(nx_t);
        let dy = ph / f64::from(ny_t);
        for iy in 0..ny_t {
            for ix in 0..nx_t {
                let x = px0 + f64::from(ix) * dx;
                let y = py0 + f64::from(iy) * dy;
                let mid = [x + dx * 0.5, y + dy * 0.5];
                let in_road = bent_roads.iter().any(|seg| {
                    let r = seg.width * 0.5 + 0.2;
                    seg.dist_sq(mid) < r * r
                });
                if !in_road {
                    b.box_world([x, y, 0.0], [dx, dy, KERB], pavers, 1);
                }
            }
        }
    }

    // Park grass + paths, or interior block gardens (whenever the interior rect is clear of bent roads).
    if zone == ZoneKind::Park {
        let p_lo = [lo[0] + 1.0, lo[1] + 1.0];
        let p_hi = [lo[0] + bw - 1.0, lo[1] + bh - 1.0];
        if !bent_roads.iter().any(|seg| seg.hits_rect(p_lo, p_hi, 0.5)) {
            let grass = Mat::of("#5f9440", "grass", false, 0.0);
            b.box_world([p_lo[0], p_lo[1], KERB], [bw - 2.0, bh - 2.0, 0.05], grass, 1);
            if full {
                let path = Mat::of("#b8a684", "dirt", false, 0.0);
                b.box_world([lo[0] + 1.0, lo[1] + bh * 0.5 - 1.5, KERB + 0.05], [bw - 2.0, 3.0, 0.02], path, 2);
                b.box_world([lo[0] + bw * 0.5 - 1.5, lo[1] + 1.0, KERB + 0.05], [3.0, bh * 0.5 - 2.5, 0.02], path, 2);
                b.box_world(
                    [lo[0] + bw * 0.5 - 1.5, lo[1] + bh * 0.5 + 1.5, KERB + 0.05],
                    [3.0, bh * 0.5 - 2.5, 0.02],
                    path,
                    2,
                );
            }
        }
    } else if bw > 6.5 * BAY + 2.0 && bh > 6.5 * BAY + 2.0 {
        let inset = if zone == ZoneKind::Rowhouses { 3.0 * BAY } else { 3.2 * BAY };
        let g_lo = [lo[0] + inset, lo[1] + inset];
        let g_hi = [lo[0] + bw - inset, lo[1] + bh - inset];
        if !bent_roads.iter().any(|seg| seg.hits_rect(g_lo, g_hi, 0.5)) {
            let grass = if zone == ZoneKind::Rowhouses {
                Mat::of("#6c9a4a", "grass", false, 0.0)
            } else {
                Mat::of("#75965c", "grass", false, 0.0)
            };
            b.box_world([g_lo[0], g_lo[1], KERB], [g_hi[0] - g_lo[0], g_hi[1] - g_lo[1], 0.04], grass, 1);
        }
    }

    // Buildings: each lot gets its own owner group (starting at 2).
    let lots = lots_of_block(def, bx, by, bent_roads);
    for lot in &lots {
        if lot.empty {
            continue;
        }
        b.group = (2 + lot.index as usize).min(u16::MAX as usize) as u16;
        let solids = building_solids(lot, band);
        for s in &solids {
            b.solid(s, &|p| lot.world_point(p), 1);
        }
    }

    // Corner turrets (Near band, Shops & Offices).
    if near {
        for (lot_idx, s) in corner_turrets(def, bx, by, &lots) {
            b.group = (2 + lot_idx as usize).min(u16::MAX as usize) as u16;
            b.solid(&s, &|p| p, 1);
        }
    }

    // Kerbside lamps and trees.
    let posts = posts_of_block(def, bx, by, bent_roads);
    let lamp_metal = Mat::of("#26292c", "metal", false, 0.0);
    let lamp_bulb = Mat::of("#ffdf9e", "plain", false, 14.0);
    let bark = Mat::of("#5e432c", "bark", false, 0.0);
    let leaves_a = Mat::of("#487a38", "leaves", false, 0.0);
    let leaves_b = Mat::of("#5b9044", "leaves", false, 0.0);
    let post_group_base = (2 + lots.len()).min(u16::MAX as usize - 2);

    for (n, post) in posts.iter().enumerate() {
        b.group = (post_group_base + (n % 256)).min(u16::MAX as usize) as u16;
        match post.kind {
            PostKind::Lamp => {
                let xf = yaw_transform([post.at[0], post.at[1], KERB], post.yaw, 1.0);
                // Lamp light emitted for Near and Full bands.
                if full {
                    let bulb_pos = xf([0.95, 0.0, 5.25]);
                    b.lamps.push(ChunkLamp {
                        pos: [bulb_pos[0] as f32, bulb_pos[1] as f32, bulb_pos[2] as f32],
                        color: lamp_bulb.color,
                        glow: lamp_bulb.glow,
                    });
                    b.cyl_xf(6, [-0.07, -0.07, 0.0], [0.14, 0.14, 5.5], lamp_metal, &xf, 1);
                    b.box_xf([-0.05, -0.05, 5.35], [1.15, 0.10, 0.10], 0.0, lamp_metal, &xf, 1);
                    b.box_xf([0.75, -0.14, 5.18], [0.42, 0.28, 0.17], 0.0, lamp_bulb, &xf, 1);
                }
            }
            PostKind::Tree => {
                if !full && n % 2 == 1 {
                    continue;
                }
                let xf = yaw_transform([post.at[0], post.at[1], KERB], post.yaw, post.scale);
                b.cyl_xf(if near { 8 } else { 6 }, [-0.22, -0.22, 0.0], [0.44, 0.44, 2.8], bark, &xf, 1);
                if near {
                    // Multi-lobe canopy.
                    b.cyl_xf(8, [-1.85, -1.85, 2.5], [3.7, 3.7, 2.5], leaves_a, &xf, 1);
                    b.cone_xf(8, [-1.65, -1.65, 5.0], [3.3, 3.3, 1.5], leaves_b, &xf, 1);
                    b.cyl_xf(6, [-0.6, 0.3, 3.1], [2.2, 2.2, 1.8], leaves_b, &xf, 1);
                } else {
                    b.cyl_xf(6, [-1.75, -1.75, 2.6], [3.5, 3.5, 2.8], leaves_a, &xf, 1);
                }
            }
        }
    }

    // Near-band street furniture: bins, benches by shops, corner traffic lights.
    if near && !cut_by_bent {
        b.group = u16::MAX - 1;
        let iron = Mat::of("#26292c", "metal", false, 0.0);
        let bin = Mat::of("#2e4436", "metal", false, 0.0);
        let wood = Mat::of("#8a6440", "planks", false, 0.0);
        let mut rng = block_rng(def, bx, by, 4);
        for (n, (at, yaw)) in kerbside_points(def, bx, by, 25.6, 6.4, 0.7).into_iter().enumerate() {
            if n % 2 == 1 {
                continue;
            }
            let (s, c) = sin_cos_deg64(yaw + 90.0);
            let p = [at[0] + c * 1.2, at[1] + s * 1.2];
            b.cyl_xf(8, [p[0] - 0.28, p[1] - 0.28, KERB], [0.56, 0.56, 0.90], bin, &|q| q, 1);
        }
        if zone == ZoneKind::Shops {
            for (at, yaw) in kerbside_points(def, bx, by, 25.6, 12.8, 1.6) {
                if rng.below(3) == 0 {
                    continue;
                }
                let xf = yaw_transform([at[0], at[1], KERB], yaw, 1.0);
                b.box_xf([-0.25, -0.85, 0.42], [0.45, 1.7, 0.06], 0.0, wood, &xf, 1);
                b.box_xf([-0.30, -0.85, 0.50], [0.06, 1.7, 0.42], 0.0, wood, &xf, 1);
                for ly in [-0.8, 0.72] {
                    b.box_xf([-0.30, ly, 0.0], [0.50, 0.08, 0.42], 0.0, iron, &xf, 1);
                }
            }
        }
        // Corner traffic signals (red on two corners, green on the other two).
        let (x0, y0, x1, y1) = (px0, py0, px0 + pw, py0 + ph);
        let lit = rng.below(2);
        for (k, (at, yaw)) in
            [([x0, y0], 0.0), ([x1, y0], 90.0), ([x1, y1], 180.0), ([x0, y1], 270.0)].iter().enumerate()
        {
            let xf = yaw_transform([at[0], at[1], KERB], *yaw, 1.0);
            let red_on = (k as u32 + lit).is_multiple_of(2);
            let red =
                Mat::of(if red_on { "#ff2a1a" } else { "#3a1210" }, "plain", false, if red_on { 5.0 } else { 0.0 });
            let green =
                Mat::of(if red_on { "#0c3a1c" } else { "#20ff6a" }, "plain", false, if red_on { 0.0 } else { 5.0 });
            b.cyl_xf(6, [0.48, 0.48, 0.0], [0.13, 0.13, 3.3], iron, &xf, 1);
            b.box_xf([0.42, 0.42, 3.3], [0.30, 0.30, 0.90], 0.0, iron, &xf, 1);
            if !has_traffic {
                b.box_xf([0.38, 0.49, 3.92], [0.04, 0.16, 0.16], 0.0, red, &xf, 1);
                b.box_xf([0.38, 0.49, 3.42], [0.04, 0.16, 0.16], 0.0, green, &xf, 1);
            }
        }
    }

    b.finish(id, true)
}

/// Build a chunk for one bent `[[road]]` segment (asphalt ribbon + dashed
/// centre line + flanking kerb strips).
#[inline(never)]
pub fn build_bent_road_chunk(seg: &RoadSegment, id: ChunkId, band: Band, light: &Light) -> ChunkMesh {
    let mut b = Builder::new(light);
    let dx = seg.to[0] - seg.from[0];
    let dy = seg.to[1] - seg.from[1];
    let len = (dx * dx + dy * dy).sqrt();
    if len <= 1e-6 {
        return b.finish(id, false);
    }
    let dir = [dx / len, dy / len];
    // Left-hand normal so `dir x left = +z` (upward facing quad).
    let left = [-dir[1], dir[0]];
    let hw = seg.width * 0.5;
    let asphalt = Mat::of("#44474c", "asphalt", false, 0.0);
    let line = Mat::of("#e6e2d4", "plain", false, 0.0);
    let kerb = Mat::of("#c4c1b9", "concrete", false, 0.0);

    // Slightly extend each end by `hw * 0.35` so angled joins between segments meet cleanly;
    // alternate rank 2/3 between consecutive segments so overlapping joins never tie in depth.
    let ext = hw * 0.35;
    let a = [seg.from[0] - dir[0] * ext, seg.from[1] - dir[1] * ext];
    let c = [seg.to[0] + dir[0] * ext, seg.to[1] + dir[1] * ext];
    let road_rank = 2 + (id.bx % 2) as u8;
    b.group = 0;
    let z = 0.015;
    let p0 = [a[0] - left[0] * hw, a[1] - left[1] * hw, z];
    let p1 = [c[0] - left[0] * hw, c[1] - left[1] * hw, z];
    let p2 = [c[0] + left[0] * hw, c[1] + left[1] * hw, z];
    let p3 = [a[0] + left[0] * hw, a[1] + left[1] * hw, z];
    b.flat_quad([p0, p1, p2, p3], asphalt, road_rank);

    if band != Band::Bare {
        // Dashed centre line at z = 0.025 (rank 4).
        let mut s = 2.0;
        while s + 3.0 < len {
            let s0 = [seg.from[0] + dir[0] * s, seg.from[1] + dir[1] * s];
            let s1 = [seg.from[0] + dir[0] * (s + 3.0), seg.from[1] + dir[1] * (s + 3.0)];
            let lw = 0.08;
            let lz = 0.025;
            b.flat_quad(
                [
                    [s0[0] - left[0] * lw, s0[1] - left[1] * lw, lz],
                    [s1[0] - left[0] * lw, s1[1] - left[1] * lw, lz],
                    [s1[0] + left[0] * lw, s1[1] + left[1] * lw, lz],
                    [s0[0] + left[0] * lw, s0[1] + left[1] * lw, lz],
                ],
                line,
                4,
            );
            s += 9.0;
        }
        // Subtle kerb edge strips flanking the bent road (both oriented with +z normal).
        let (r0, r1, kz) = (hw + 0.02, hw + 0.30, 0.08);
        for (lo_r, hi_r) in [(-r1, -r0), (r0, r1)] {
            b.flat_quad(
                [
                    [seg.from[0] + left[0] * lo_r, seg.from[1] + left[1] * lo_r, kz],
                    [seg.to[0] + left[0] * lo_r, seg.to[1] + left[1] * lo_r, kz],
                    [seg.to[0] + left[0] * hi_r, seg.to[1] + left[1] * hi_r, kz],
                    [seg.from[0] + left[0] * hi_r, seg.from[1] + left[1] * hi_r, kz],
                ],
                kerb,
                road_rank,
            );
        }
    }

    b.finish(id, false)
}

#[cfg(all(test, feature = "district"))]
mod tests {
    use rwgpuengine_data::district::bent_road_segments;
    use rwgpuengine_data::{SceneLoader, Vfs};

    use super::*;

    fn city_world(blocks: [u32; 2], repeat: [u32; 2]) -> World {
        let scene = format!(
            r#"
[scene]
name = "metro"

[district]
name = "Metro"
seed = 7
blocks = [{}, {}]
repeat = [{}, {}]
block = [76.8, 57.6]
street = 14.0
pavement = 3.0

[[zone]]
kind = "rowhouses"
from = [0, 0]
to = [5, 4]

[[zone]]
kind = "shops"
from = [1, 1]
to = [4, 2]

[[zone]]
kind = "offices"
from = [2, 2]
to = [3, 3]

[[zone]]
kind = "park"
from = [4, 3]
to = [4, 3]

[[point]]
name = "west"
at = [20, 260]

[[point]]
name = "bend"
at = [240, 300]

[[point]]
name = "east"
at = [520, 250]

[[road]]
name = "Quay Road"
points = ["west", "bend", "east"]
width = 8.0
pavement = 3.0
"#,
            blocks[0], blocks[1], repeat[0], repeat[1]
        );
        let mut vfs = Vfs::new();
        vfs.insert("rwgpu.toml", "[project]\nname = \"metro\"\ntemplate = \"open-world\"\n");
        vfs.insert("scenes/main.toml", &scene);
        let mut loader = SceneLoader::new(&vfs);
        let def = loader.load_scene("scenes/main.toml").expect("metro scene loads");
        World::new(&def, 7)
    }

    #[test]
    fn streaming_builds_switches_bands_and_keeps_memory_flat_over_two_laps() {
        // 24x20 blocks (~2.18 km x 1.43 km, 16 districts of Lantern Quarter's size).
        let world = city_world([24, 20], [6, 5]);
        let size = world.district.as_ref().unwrap().def.size();
        let light = Light::DEFAULT;
        let mut stream = DistrictStream::new(OPEN_WORLD_BANDS);
        // Drive across the city along a loop: two identical laps of 40 stops.
        let lap_points = |step: usize| -> [f64; 3] {
            let n = 40;
            let k = step % n;
            let t = k as f64 / (n / 2) as f64;
            if k < n / 2 {
                [80.0 + t * (size[0] - 160.0), 120.0 + t * (size[1] - 240.0), 12.0]
            } else {
                let u = (k - n / 2) as f64 / (n / 2) as f64;
                [size[0] - 80.0 - u * (size[0] - 160.0), size[1] - 120.0 - u * (size[1] - 240.0), 12.0]
            }
        };

        let mut lap1_peak_bytes = 0usize;
        let mut lap1_peak_chunks = 0usize;
        let mut saw_near = false;
        let mut saw_full = false;
        let mut saw_bare = false;
        let mut total_dropped = 0usize;

        for step in 0..40 {
            let eye = lap_points(step);
            let chunks = stream.stream(&world, eye, &light);
            let stats = stream.stats;
            lap1_peak_bytes = lap1_peak_bytes.max(stats.active_bytes);
            lap1_peak_chunks = lap1_peak_chunks.max(stats.active_chunks);
            total_dropped += stats.dropped_last;
            for c in &chunks {
                match c.0.id.band {
                    0 => saw_near = true,
                    1 => saw_full = true,
                    2 => saw_bare = true,
                    _ => {}
                }
            }
        }
        assert!(saw_near && saw_full && saw_bare, "drive must visit all three distance bands");
        assert!(total_dropped > 0, "blocks behind the drive must be dropped");
        // Peak chunk memory must be far below the 400 MB budget.
        assert!(lap1_peak_bytes < 64 * 1024 * 1024, "CPU chunk peak {} bytes is unexpectedly large", lap1_peak_bytes);

        let mut lap2_peak_bytes = 0usize;
        let mut lap2_peak_chunks = 0usize;
        for step in 0..40 {
            let eye = lap_points(step);
            let _chunks = stream.stream(&world, eye, &light);
            let stats = stream.stats;
            lap2_peak_bytes = lap2_peak_bytes.max(stats.active_bytes);
            lap2_peak_chunks = lap2_peak_chunks.max(stats.active_chunks);
        }
        // Memory stays flat after the first lap (exact same peak on the same loop).
        assert_eq!(lap2_peak_bytes, lap1_peak_bytes, "memory grew on lap 2");
        assert_eq!(lap2_peak_chunks, lap1_peak_chunks, "active chunk count grew on lap 2");
    }

    #[test]
    fn band_detail_shrinks_from_near_to_bare() {
        let world = city_world([6, 5], [6, 5]);
        let dw = world.district.as_ref().unwrap();
        let bent = bent_road_segments(&dw.def);
        let light = Light::DEFAULT;
        let mk = |band: Band| ChunkId { district: dw.hash, kind: 0, bx: 2, by: 2, band: band as u8 };
        let near = build_block_chunk(&dw.def, &bent, mk(Band::Near), 2, 2, Band::Near, false, &light);
        let full = build_block_chunk(&dw.def, &bent, mk(Band::Full), 2, 2, Band::Full, false, &light);
        let bare = build_block_chunk(&dw.def, &bent, mk(Band::Bare), 2, 2, Band::Bare, false, &light);
        assert!(near.faces.len() > full.faces.len(), "near ({}) > full ({})", near.faces.len(), full.faces.len());
        assert!(full.faces.len() > bare.faces.len(), "full ({}) > bare ({})", full.faces.len(), bare.faces.len());
        assert!(!near.lamps.is_empty(), "near block should carry street lamps");
        assert!(bare.lamps.is_empty(), "bare block should carry no lamps");
    }

    #[test]
    fn ground_larger_than_district_does_not_paint_over_streets() {
        let scene = r##"
[scene]
name = "layered"

[look]
hour = 14
minutes_per_second = 0

[camera]
view = "perspective"
center = [24, 41]
turn = 315
zoom = 0.5

[district]
name = "Layered"
seed = 1
blocks = [1, 1]
block = [20.0, 20.0]
street = 14.0
pavement = 3.0

[ground]
size = [60, 60]
color = "#10d020"
"##;
        let mut vfs = Vfs::new();
        vfs.insert("rwgpu.toml", "[project]\nname = \"layered\"\ntemplate = \"open-world\"\n");
        vfs.insert("scenes/main.toml", scene);
        let (project, _) = rwgpuengine_data::load_project(&vfs);
        let project = project.unwrap();
        let mut loader = SceneLoader::new(&vfs);
        let def = loader.load_scene("scenes/main.toml").expect("scene loads");
        let world = World::new(&def, 1);
        let view = crate::View::new(&project, &def);
        let camera = crate::Camera::new(&def);
        let mut stream = DistrictStream::new(OPEN_WORLD_BANDS);
        let list = crate::list::build_with_stream(&world, &view, &camera, false, Some(&mut stream));
        let proj = crate::project(&list);
        let frame = crate::render(&proj);
        let projector = crate::Projector::new(&list.view, &list.camera);

        // Sample the middle of the south edge street (`y = 34.0`, spans `[27..41]`):
        // `[ground]` is bright green (`#10d020`) across `[0..60]`, so asphalt must win (`G` near `R` and `B`).
        let screen = projector.screen([24.0, 34.0, 0.0]).expect("south street on screen");
        let px = (screen[0].round() as u32).clamp(0, frame.width - 1);
        let py = (screen[1].round() as u32).clamp(0, frame.height - 1);
        let i = ((py * frame.width + px) * 4) as usize;
        let [r, g, b, _] = [frame.rgba[i], frame.rgba[i + 1], frame.rgba[i + 2], frame.rgba[i + 3]];
        assert!(
            g.saturating_sub(r) < 25 && g.saturating_sub(b) < 25,
            "south edge street pixel at ({px}, {py}) was painted over by green [ground]: rgb=({r}, {g}, {b})"
        );

        // Beyond the district's outer edge (`y = 48.0 > 41.0`), the bright green [ground] still shows.
        let screen_g = projector.screen([24.0, 48.0, 0.0]).expect("south ground on screen");
        let gx = (screen_g[0].round() as u32).clamp(0, frame.width - 1);
        let gy = (screen_g[1].round() as u32).clamp(0, frame.height - 1);
        let gi = ((gy * frame.width + gx) * 4) as usize;
        let [gr, gg, gb, _] = [frame.rgba[gi], frame.rgba[gi + 1], frame.rgba[gi + 2], frame.rgba[gi + 3]];
        assert!(
            gg > gr.saturating_add(30) && gg > gb.saturating_add(30),
            "ground beyond district at ({gx}, {gy}) should stay green: rgb=({gr}, {gg}, {gb})"
        );
    }
}
