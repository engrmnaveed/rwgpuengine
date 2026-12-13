//! Whole-district simulation state (ADR 0039): building lot colliders,
//! kerbside post colliders (lamps and trees), and the road network (lanes and
//! crossings).
//!
//! Held whole in [`World`](super::World) whatever blocks are currently drawn,
//! so a playtest or a vehicle in any corner of the city gets identical physics
//! and traffic without needing a camera there. Colliders are indexed by block
//! in O(1); in checking builds (`World::checking()`), physics compares the
//! block query against a scan of every lot and post (ADR 0026).

use std::ops::Range;
use std::sync::Arc;

use rwgpuengine_data::district::{
    PostKind, RoadSegment, bent_road_segments, lot_height, lots_of_block, posts_of_block,
};
use rwgpuengine_data::{DistrictDef, ZoneKind};

/// One building lot collider in world metres.
#[derive(Clone, Copy, Debug)]
pub struct LotCollider {
    /// Minimum corner `[x, y]` of the building footprint in metres.
    pub lo: [f64; 2],
    /// Maximum corner `[x, y]` of the building footprint in metres.
    pub hi: [f64; 2],
    /// Footprint centre `[x, y]` in metres.
    pub mid: [f64; 2],
    /// Footprint half-extents `[hx, hy]` in metres.
    pub half: [f64; 2],
    /// Street-side front door point `[x, y]` on the pavement in metres.
    pub door: [f64; 2],
    /// Block coordinate `[bx, by]` containing this lot.
    pub block: [u32; 2],
    /// Lot slot index within the block (`0..`).
    pub index: u32,
    /// Zone kind (`rowhouses`, `shops`, `offices`, `park`) of the block.
    pub zone: ZoneKind,
    /// Street side the door faces: `0` = south (`-y`), `1` = east (`+x`), `2` = north (`+y`), `3` = west (`-x`).
    pub facing: u8,
    /// Number of storeys in this building.
    pub floors: u8,
}

impl LotCollider {
    /// Total building height in world metres (pavement kerb, stories, and roof envelope).
    pub fn height(&self) -> f64 {
        lot_height(self.zone, self.floors)
    }
}

/// One named lot reserved empty for game-owned prefabs or yard furniture (`[[lot]]`).
#[derive(Clone, Debug)]
pub struct EmptyLot {
    /// Lot name from `[[lot]] name`.
    pub name: String,
    /// Minimum corner `[x, y]` of the lot rectangle in metres.
    pub lo: [f64; 2],
    /// Maximum corner `[x, y]` of the lot rectangle in metres.
    pub hi: [f64; 2],
    /// Centre `[x, y]` of the lot rectangle in metres.
    pub mid: [f64; 2],
    /// Half-extents `[hx, hy]` of the lot rectangle in metres.
    pub half: [f64; 2],
    /// Street-side entry point `[x, y]` on the pavement in metres.
    pub door: [f64; 2],
    /// Block coordinate `[bx, by]` containing this lot.
    pub block: [u32; 2],
    /// Lot slot index within the block (`0..`).
    pub index: u32,
    /// Street side this lot faces: `0` = south (`-y`), `1` = east (`+x`), `2` = north (`+y`), `3` = west (`-x`).
    pub facing: u8,
}

/// One street lamp or tree trunk collider in world metres.
#[derive(Clone, Copy, Debug)]
pub struct PostCollider {
    /// World centre `[x, y]` of the post in metres.
    pub at: [f64; 2],
    /// Solid collision radius in metres.
    pub radius: f64,
    /// Whether this post is a street lamp or a tree.
    pub kind: PostKind,
    /// Block coordinate `[bx, by]` owning this post.
    pub block: [u32; 2],
    /// Post index within the block.
    pub index: u32,
}

/// One directed traffic lane between two crossings or road vertices.
#[derive(Clone, Copy, Debug)]
pub struct Lane {
    /// Unique lane index into [`DistrictWorld::lanes`].
    pub id: u32,
    /// Start point `[x, y]` of the lane centreline in metres.
    pub from: [f64; 2],
    /// End point `[x, y]` of the lane centreline in metres.
    pub to: [f64; 2],
    /// Unit direction vector `[dx, dy]` along the lane from `from` to `to`.
    pub dir: [f64; 2],
    /// Total length of the lane in metres.
    pub length: f64,
    /// Heading in degrees (`atan2_deg(dir.y, dir.x)`), precomputed with owned math.
    pub heading: f64,
    /// Crossing index at the end of this lane (`u32::MAX` at an open end).
    pub end_crossing: u32,
    /// Opposing lane index returning along the same street segment (`u32::MAX` if none).
    pub back: u32,
    /// Distance to the right of this lane's centreline for the pedestrian pavement strip.
    pub pavement_offset: f64,
    /// Whether this lane runs along the E-W axis (0) or N-S axis (1) at its crossing (for signal phase).
    pub phase: u8,
    /// True for lanes generated from a bent `[[road]]`.
    pub bent: bool,
}

impl Lane {
    /// World point `[x, y]` in metres at distance `s` along this lane (`0..=length`).
    #[inline]
    pub fn point_at(&self, s: f64) -> [f64; 2] {
        [self.from[0] + self.dir[0] * s, self.from[1] + self.dir[1] * s]
    }

    /// World point `[x, y]` in metres on the right-hand pavement beside distance `s`.
    #[inline]
    pub fn pavement_point_at(&self, s: f64) -> [f64; 2] {
        let p = self.point_at(s);
        [p[0] + self.dir[1] * self.pavement_offset, p[1] - self.dir[0] * self.pavement_offset]
    }
}

/// One road crossing (junction) where lanes meet and signals alternate.
#[derive(Clone, Debug)]
pub struct Crossing {
    /// Unique crossing index into [`DistrictWorld::crossings`].
    pub id: u32,
    /// World centre `[x, y]` of the junction in metres.
    pub at: [f64; 2],
    /// Outgoing lane indices from this crossing (in deterministic order).
    pub out: Vec<u32>,
}

impl Crossing {
    /// Is the signal green for `phase` (`0` = E-W, `1` = N-S) at `frame`?
    #[inline]
    pub fn green(&self, frame: u64, green_frames: u64, phase: u8) -> bool {
        let period = green_frames.max(1);
        let ew = ((frame + u64::from(self.id) * 397) / period).is_multiple_of(2);
        ew == (phase == 0)
    }
}

/// The whole district held by the simulation.
#[derive(Clone, Debug)]
pub struct DistrictWorld {
    /// Parsed district plan from `[district]`, `[[zone]]`, `[[point]]`, `[[road]]`, and `[[lot]]`.
    pub def: Arc<DistrictDef>,
    /// Straight segments derived from bent `[[road]]` polylines.
    pub bent_roads: Vec<RoadSegment>,
    /// All building lot colliders across the district, grouped per block.
    pub lots: Vec<LotCollider>,
    /// Named lots left empty by `[[lot]]` for game-owned prefabs (no building collider).
    pub empty_lots: Vec<EmptyLot>,
    /// All kerbside street lamps and tree colliders across the district, grouped per block.
    pub posts: Vec<PostCollider>,
    /// Per block `by * blocks[0] + bx`: slice in `lots`.
    block_lots: Vec<Range<u32>>,
    /// Per block `by * blocks[0] + bx`: slice in `posts`.
    block_posts: Vec<Range<u32>>,
    /// Per block `by * blocks[0] + bx`: lane IDs whose corridor overlaps this block.
    block_lanes: Vec<Vec<u32>>,
    /// Directed road lanes connecting crossings and bent road segments.
    pub lanes: Vec<Lane>,
    /// Road crossings (junctions) where lanes meet and traffic signals alternate.
    pub crossings: Vec<Crossing>,
    /// Deterministic hash of the district definition (`def.hash()`).
    pub hash: u64,
}

impl DistrictWorld {
    /// Build colliders and road lanes for every block of `def`.
    pub fn build(def: Arc<DistrictDef>) -> DistrictWorld {
        let bent_roads = bent_road_segments(&def);
        let [nx, ny] = def.blocks;
        let total_blocks = (nx as usize) * (ny as usize);
        let mut lots = Vec::with_capacity(total_blocks * 24);
        let mut empty_lots = Vec::new();
        let mut posts = Vec::with_capacity(total_blocks * 16);
        let mut block_lots = Vec::with_capacity(total_blocks);
        let mut block_posts = Vec::with_capacity(total_blocks);

        for by in 0..ny {
            for bx in 0..nx {
                let l_start = lots.len() as u32;
                for lot in lots_of_block(&def, bx, by, &bent_roads) {
                    let (lo, hi) = lot.footprint_rect();
                    let mid = [(lo[0] + hi[0]) * 0.5, (lo[1] + hi[1]) * 0.5];
                    let half = [(hi[0] - lo[0]) * 0.5, (hi[1] - lo[1]) * 0.5];
                    if lot.empty {
                        if let Some(name) = def.empty_lot_name(lot.block, lot.index) {
                            empty_lots.push(EmptyLot {
                                name: name.to_string(),
                                lo,
                                hi,
                                mid,
                                half,
                                door: lot.door_point(),
                                block: lot.block,
                                index: lot.index,
                                facing: lot.facing,
                            });
                        }
                        continue;
                    }
                    lots.push(LotCollider {
                        lo,
                        hi,
                        mid,
                        half,
                        door: lot.door_point(),
                        block: lot.block,
                        index: lot.index,
                        zone: lot.zone,
                        facing: lot.facing,
                        floors: lot.floors,
                    });
                }
                block_lots.push(l_start..lots.len() as u32);

                let p_start = posts.len() as u32;
                for post in posts_of_block(&def, bx, by, &bent_roads) {
                    posts.push(PostCollider {
                        at: post.at,
                        radius: post.radius,
                        kind: post.kind,
                        block: post.block,
                        index: post.index,
                    });
                }
                block_posts.push(p_start..posts.len() as u32);
            }
        }

        let (lanes, crossings) = build_network(&def, &bent_roads);
        let mut block_lanes: Vec<Vec<u32>> = vec![Vec::new(); total_blocks];
        let [px, py] = def.pitch();
        for lane in &lanes {
            let pad = lane.pavement_offset + 3.0;
            let lo = [lane.from[0].min(lane.to[0]) - pad, lane.from[1].min(lane.to[1]) - pad];
            let hi = [lane.from[0].max(lane.to[0]) + pad, lane.from[1].max(lane.to[1]) + pad];
            let bx0 = ((lo[0] / px).floor() as i64).clamp(0, i64::from(nx) - 1) as u32;
            let bx1 = ((hi[0] / px).floor() as i64).clamp(0, i64::from(nx) - 1) as u32;
            let by0 = ((lo[1] / py).floor() as i64).clamp(0, i64::from(ny) - 1) as u32;
            let by1 = ((hi[1] / py).floor() as i64).clamp(0, i64::from(ny) - 1) as u32;
            for by in by0..=by1 {
                for bx in bx0..=bx1 {
                    block_lanes[(by as usize) * (nx as usize) + (bx as usize)].push(lane.id);
                }
            }
        }
        let hash = def.hash();
        DistrictWorld {
            def,
            bent_roads,
            lots,
            empty_lots,
            posts,
            block_lots,
            block_posts,
            block_lanes,
            lanes,
            crossings,
            hash,
        }
    }

    /// Look up a named game-owned empty lot (`[[lot]] empty = true`).
    pub fn empty_lot(&self, name: &str) -> Option<&EmptyLot> {
        self.empty_lots.iter().find(|l| l.name == name)
    }

    /// World size `[width, height]` in metres.
    pub fn size(&self) -> [f64; 2] {
        self.def.size()
    }

    /// Block coordinate range `(bx0..=bx1, by0..=by1)` whose footprint or
    /// pavement can overlap `[lo, hi]`. Every lot and kerbside post of block
    /// `(bx, by)` lies inside `[bx * px, (bx + 1) * px] x [by * py, (by + 1) * py]`.
    pub fn blocks_overlapping(&self, lo: [f64; 2], hi: [f64; 2]) -> (Range<u32>, Range<u32>) {
        let [px, py] = self.def.pitch();
        let [nx, ny] = self.def.blocks;
        let size = self.def.size();
        let pad = self.def.street * 0.5 + 2.0;
        if hi[0] < -pad || lo[0] > size[0] + pad || hi[1] < -pad || lo[1] > size[1] + pad {
            return (0..0, 0..0);
        }
        let bx0 = ((lo[0] / px).floor() as i64).clamp(0, i64::from(nx) - 1) as u32;
        let bx1 = ((hi[0] / px).floor() as i64).clamp(0, i64::from(nx) - 1) as u32;
        let by0 = ((lo[1] / py).floor() as i64).clamp(0, i64::from(ny) - 1) as u32;
        let by1 = ((hi[1] / py).floor() as i64).clamp(0, i64::from(ny) - 1) as u32;
        (bx0..bx1 + 1, by0..by1 + 1)
    }

    /// Lot collider slice for block `(bx, by)`, with starting index in `self.lots`.
    pub fn block_lots(&self, bx: u32, by: u32) -> (u32, &[LotCollider]) {
        let idx = (by as usize) * (self.def.blocks[0] as usize) + (bx as usize);
        let r = self.block_lots[idx].clone();
        (r.start, &self.lots[r.start as usize..r.end as usize])
    }

    /// Post collider slice for block `(bx, by)`, with starting index in `self.posts`.
    pub fn block_posts(&self, bx: u32, by: u32) -> (u32, &[PostCollider]) {
        let idx = (by as usize) * (self.def.blocks[0] as usize) + (bx as usize);
        let r = self.block_posts[idx].clone();
        (r.start, &self.posts[r.start as usize..r.end as usize])
    }

    /// Lane IDs whose roadway or pavement overlaps block `(bx, by)`.
    pub fn block_lanes(&self, bx: u32, by: u32) -> &[u32] {
        let idx = (by as usize) * (self.def.blocks[0] as usize) + (bx as usize);
        &self.block_lanes[idx]
    }

    /// Approximate heap memory held by the simulation's whole district, in bytes.
    pub fn memory_bytes(&self) -> usize {
        self.lots.len() * std::mem::size_of::<LotCollider>()
            + self.posts.len() * std::mem::size_of::<PostCollider>()
            + self.block_lots.len() * std::mem::size_of::<Range<u32>>()
            + self.block_posts.len() * std::mem::size_of::<Range<u32>>()
            + self.lanes.len() * std::mem::size_of::<Lane>()
            + self.crossings.len() * std::mem::size_of::<Crossing>()
            + self.crossings.iter().map(|c| c.out.len() * std::mem::size_of::<u32>()).sum::<usize>()
    }
}

#[allow(clippy::too_many_arguments)]
fn push_lane(
    lanes: &mut Vec<Lane>,
    from: [f64; 2],
    to: [f64; 2],
    end_crossing: u32,
    back: u32,
    pavement_offset: f64,
    phase: u8,
    bent: bool,
) -> u32 {
    let dx = to[0] - from[0];
    let dy = to[1] - from[1];
    let length = (dx * dx + dy * dy).sqrt();
    let dir = if length > 1e-9 { [dx / length, dy / length] } else { [1.0, 0.0] };
    let heading = rwgpuengine_core::math::atan2_deg(dir[1], dir[0]);
    let id = lanes.len() as u32;
    lanes.push(Lane { id, from, to, dir, length, heading, end_crossing, back, pavement_offset, phase, bent });
    id
}

/// Build the grid road network (two-way lanes between every crossing) plus
/// two-way lanes along every bent `[[road]]`.
fn build_network(def: &DistrictDef, bent_roads: &[RoadSegment]) -> (Vec<Lane>, Vec<Crossing>) {
    let [nx, ny] = def.blocks;
    let [px, py] = def.pitch();
    let road_w = (def.street - 2.0 * def.pavement).max(2.0);
    let lane_off = road_w * 0.25;
    let pav_off = road_w * 0.25 + def.pavement * 0.55;
    let stop = def.street * 0.5;

    let cx_count = nx + 1;
    let cy_count = ny + 1;
    let cid = |ix: u32, iy: u32| iy * cx_count + ix;
    let mut crossings = Vec::with_capacity((cx_count * cy_count) as usize);
    for iy in 0..cy_count {
        for ix in 0..cx_count {
            crossings.push(Crossing { id: cid(ix, iy), at: [f64::from(ix) * px, f64::from(iy) * py], out: Vec::new() });
        }
    }
    let mut lanes = Vec::with_capacity(((nx * cy_count + cx_count * ny) * 2) as usize + bent_roads.len() * 2);

    // East-west streets (phase 0).
    for iy in 0..cy_count {
        let y = f64::from(iy) * py;
        for ix in 0..nx {
            let x0 = f64::from(ix) * px + stop;
            let x1 = f64::from(ix + 1) * px - stop;
            if x1 <= x0 + 0.5 {
                continue;
            }
            let e_id = lanes.len() as u32;
            let w_id = e_id + 1;
            // Keep-left in the ground plane (+x east, +y south): eastbound (+x, 0 deg)
            // runs at y - lane_off (north lane); westbound (-x, 180 deg) at y + lane_off (south lane).
            let e =
                push_lane(&mut lanes, [x0, y - lane_off], [x1, y - lane_off], cid(ix + 1, iy), w_id, pav_off, 0, false);
            crossings[cid(ix, iy) as usize].out.push(e);
            let w = push_lane(&mut lanes, [x1, y + lane_off], [x0, y + lane_off], cid(ix, iy), e_id, pav_off, 0, false);
            crossings[cid(ix + 1, iy) as usize].out.push(w);
        }
    }

    // North-south streets (phase 1).
    for ix in 0..cx_count {
        let x = f64::from(ix) * px;
        for iy in 0..ny {
            let y0 = f64::from(iy) * py + stop;
            let y1 = f64::from(iy + 1) * py - stop;
            if y1 <= y0 + 0.5 {
                continue;
            }
            let n_id = lanes.len() as u32;
            let s_id = n_id + 1;
            // Keep-left in the ground plane (+x east, +y south): southbound (+y, 90 deg)
            // runs at x + lane_off (east lane); northbound (-y, 270 deg) at x - lane_off (west lane).
            let n =
                push_lane(&mut lanes, [x + lane_off, y0], [x + lane_off, y1], cid(ix, iy + 1), s_id, pav_off, 1, false);
            crossings[cid(ix, iy) as usize].out.push(n);
            let s = push_lane(&mut lanes, [x - lane_off, y1], [x - lane_off, y0], cid(ix, iy), n_id, pav_off, 1, false);
            crossings[cid(ix, iy + 1) as usize].out.push(s);
        }
    }

    // Bent `[[road]]` lanes (two opposing lanes per polyline segment, linked across vertices).
    for road in &def.roads {
        let off = road.width * 0.25;
        let r_pav = road.width * 0.25 + road.pavement * 0.55;
        let base_c = crossings.len() as u32;
        for &pi in &road.points {
            let id = crossings.len() as u32;
            crossings.push(Crossing { id, at: def.points[pi].at, out: Vec::new() });
        }
        for (seg_i, pair) in road.points.windows(2).enumerate() {
            let a = def.points[pair[0]].at;
            let b = def.points[pair[1]].at;
            let dx = b[0] - a[0];
            let dy = b[1] - a[1];
            let len = (dx * dx + dy * dy).sqrt();
            if len <= 1e-6 {
                continue;
            }
            // Right-hand normal of direction (dx, dy) is (dy/len, -dx/len).
            let rn = [dy / len, -dx / len];
            let c0 = base_c + seg_i as u32;
            let c1 = base_c + seg_i as u32 + 1;
            let fwd_id = lanes.len() as u32;
            let rev_id = fwd_id + 1;
            let fwd = push_lane(
                &mut lanes,
                [a[0] + rn[0] * off, a[1] + rn[1] * off],
                [b[0] + rn[0] * off, b[1] + rn[1] * off],
                c1,
                rev_id,
                r_pav,
                0,
                true,
            );
            crossings[c0 as usize].out.push(fwd);
            let rev = push_lane(
                &mut lanes,
                [b[0] - rn[0] * off, b[1] - rn[1] * off],
                [a[0] - rn[0] * off, a[1] - rn[1] * off],
                c0,
                fwd_id,
                r_pav,
                0,
                true,
            );
            crossings[c1 as usize].out.push(rev);
        }
    }

    (lanes, crossings)
}
