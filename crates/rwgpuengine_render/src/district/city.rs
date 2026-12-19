//! City blocks in four detail bands (ADR 0051). The same render list
//! supplies both the reference and the players. No frame depends on how
//! far a background uploader got, or which camera was here last.

use rwgpuengine_core::{color::Rgba, hash::Hasher64};
use rwgpuengine_data::district::Lot;
use rwgpuengine_sim::{CityLot, CityLots, CityZone};

use super::*;
use crate::draw::Part;
use crate::{Camera, Instance, Mesh, Projector, View};

/// The maximum number of detailed city chunks even on a cold draw.
/// More distant blocks use the same instanced boxes as the far band.
const DETAIL_BLOCKS: usize = 64;

impl DistrictStream {
    pub(crate) fn city(
        &mut self,
        world: &World,
        eye: [f64; 3],
        proj: &Projector,
        view: &View,
        camera: &Camera,
    ) -> (Vec<ChunkRef>, Vec<Instance>) {
        let lots = world.city_lots();
        let cell = world.cell;
        let mut far = Vec::new();
        let mut palette = [[None; 32]; 3];
        let mut detailed = Vec::new();
        let planes = screen_planes(proj, view);
        let shadow = f64::from(crate::look::SHADOW_REACH_METRES) / cell;
        for (origin, ids) in lots.blocks() {
            let [x, y] = origin.map(|v| f64::from(v) - 0.5);
            // A lot may start in the last cell and end in the next block.
            let dx = (x - f64::from(camera.center[0])).max(0.0).max(f64::from(camera.center[0]) - x - 9.0);
            let dy = (y - f64::from(camera.center[1])).max(0.0).max(f64::from(camera.center[1]) - y - 9.0);
            if dx * dx + dy * dy > shadow * shadow && !visible(&planes, x, y, 32.0 / cell) {
                continue;
            }
            let dx = (x * cell - eye[0]).max(0.0).max(eye[0] - (x + 9.0) * cell);
            let dy = (y * cell - eye[1]).max(0.0).max(eye[1] - (y + 9.0) * cell);
            let d2 = dx * dx + dy * dy + eye[2] * eye[2];
            if let Some(band) = self.bands.iter().position(|r| d2 < r * r) {
                detailed.push((d2, origin, ids, [Band::Near, Band::Full, Band::Bare][band]));
            } else {
                far_block(lots, ids, cell, &mut palette, &mut far);
            }
        }
        detailed.sort_unstable_by(|a, b| a.0.total_cmp(&b.0).then_with(|| a.1.cmp(&b.1)));
        let mut next = Vec::new();
        let mut kept = 0;
        for (_, origin, ids, band) in detailed {
            if next.len() >= DETAIL_BLOCKS {
                far_block(lots, ids, cell, &mut palette, &mut far);
                continue;
            }
            // The world can be recreated with the same version and different
            // lots, so id includes every input to the mesh, not just revision.
            let mut key = Hasher64::new();
            key.f64(cell);
            let mut occupied = false;
            for lot in buildings(lots, ids) {
                occupied = true;
                key.i64(i64::from(lot.pos[0]))
                    .i64(i64::from(lot.pos[1]))
                    .u8(lot.facing)
                    .u8(lot.zone as u8)
                    .u8(lot.level);
            }
            if !occupied {
                continue;
            }
            let id = ChunkId {
                district: key.finish(),
                kind: 2,
                bx: origin[0] as u32,
                by: origin[1] as u32,
                band: band as u8,
            };
            let mesh = if let Ok(i) = self.cache.binary_search_by_key(&id, |entry| entry.0) {
                kept += 1;
                self.cache[i].1.clone()
            } else {
                Arc::new(bake(lots, ids, cell, id, band))
            };
            next.push((id, mesh));
        }
        next.sort_unstable_by_key(|entry| entry.0);
        let built = next.len() - kept;
        (self.commit(next, kept, built), far)
    }
}

// The rasterizer's guard band is thousands of pixels wide. Use the
// screen itself (plus one pixel for snapping) to skip whole remote blocks.
fn screen_planes(proj: &Projector, view: &View) -> [[f64; 4]; 4] {
    let [x, y, _, w] = *proj.rows();
    let plane = |a: [f64; 4], scale: f64, margin: f64| std::array::from_fn(|i| a[i] * scale + w[i] * margin);
    [
        plane(x, 1.0, 1.0),
        plane(x, -1.0, f64::from(view.width) + 1.0),
        plane(y, 1.0, 1.0),
        plane(y, -1.0, f64::from(view.height) + 1.0),
    ]
}

fn visible(planes: &[[f64; 4]; 4], x: f64, y: f64, h: f64) -> bool {
    planes.iter().all(|[a, b, c, d]| a * x + b * y + d + a.max(0.0) * 9.0 + b.max(0.0) * 9.0 + c.max(0.0) * h >= 0.0)
}

fn buildings<'a>(lots: &'a CityLots, ids: &'a [u32]) -> impl Iterator<Item = &'a CityLot> {
    ids.iter().filter_map(|&id| lots.get(id)).filter(|lot| lot.level > 0)
}

/// Keep the district's window bays in metres. Its local -Y front maps
/// to the lot's road-facing direction. A forecourt keeps the awning and
/// steps inside the 16 m square.
fn building(site: &CityLot) -> Lot {
    let zone = match site.zone {
        CityZone::Homes => ZoneKind::Rowhouses,
        CityZone::Shops => ZoneKind::Shops,
        CityZone::Works => ZoneKind::Offices,
        CityZone::Park => unreachable!("parks have no building"),
    };
    let facing = (site.facing + 1) % 4;
    let seed = ((site.pos[0] as u32).wrapping_mul(17) ^ (site.pos[1] as u32).wrapping_mul(13)) & 31;
    let floors = match site.zone {
        CityZone::Homes => [1, 2, 4][usize::from(site.level - 1)],
        _ => site.level + 1,
    };
    let width = 4.0 * BAY;
    let depth = 10.0;
    let mut lot =
        Lot { block: [0, 0], index: site.id, zone, lo: [0.0; 2], width, depth, facing, floors, seed, empty: false };
    let center = lot.world_point([width * 0.5, depth * 0.5, 0.0]);
    lot.lo = [-center[0], -center[1]];
    lot
}

fn bake(lots: &CityLots, ids: &[u32], cell: f64, id: ChunkId, band: Band) -> ChunkMesh {
    let mut b = Builder::new(&Light::DEFAULT);
    for site in buildings(lots, ids) {
        let lot = building(site);
        let [x, y] = site.pos.map(|v| f64::from(v) + 0.5);
        let xf = |p| {
            let q = lot.world_point(p);
            [x + q[0] / cell, y + q[1] / cell, (q[2] - KERB) / cell]
        };
        b.group = (site.pos[0].rem_euclid(8) + 8 * site.pos[1].rem_euclid(8)) as u16;
        for solid in building_solids(&lot, band) {
            b.solid(&solid, &xf, 1);
        }
        if site.zone == CityZone::Works && band != Band::Bare {
            // A works hall uses the district's large glazed frontage
            // and a brick chimney on its industrial roof.
            b.box_xf(
                [1.0, 6.0, f64::from(lot.floors) * BAY + 0.5],
                [1.0, 1.0, 5.7],
                0.0,
                Mat::of("#9e5942", "brick", false, 0.0),
                &xf,
                1,
            );
        }
    }
    b.finish(id, true)
}

type Palette = [[Option<(Rgba, Rgba)>; 32]; 3];

fn far_block(lots: &CityLots, ids: &[u32], cell: f64, palette: &mut Palette, far: &mut Vec<Instance>) {
    for site in buildings(lots, ids) {
        let lot = building(site);
        let (color, top) = *palette[site.zone as usize][lot.seed as usize].get_or_insert_with(|| {
            let solids = building_solids(&lot, Band::Bare);
            let wall = usize::from(lot.zone != ZoneKind::Rowhouses);
            (solids[wall].mat.color, solids.last().unwrap().mat.color)
        });
        let (a, b) = lot.footprint_rect();
        let [x, y] = site.pos.map(|v| f64::from(v) + 0.5);
        far.push(Instance {
            entity: None,
            part: Part::Block,
            cell: site.pos,
            enabled: true,
            mesh: Mesh::Box,
            pos: [(x + a[0] / cell) as f32, (y + a[1] / cell) as f32, 0.0],
            size: [((b[0] - a[0]) / cell) as f32, ((b[1] - a[1]) / cell) as f32, ((lot.height() - KERB) / cell) as f32],
            color,
            top,
            layer: 0,
            seq: 0,
            texture: 0,
            skin_base: u32::MAX,
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use rwgpuengine_data::{CameraView, SceneLoader, Vfs};
    use rwgpuengine_sim::{InputFrame, NoSystems};

    fn city(blocks: i32) -> (World, View, Camera) {
        let mut v = Vfs::new();
        let width = blocks * 8;
        v.insert(
            "scenes/main.toml",
            format!("[scene]\ncell=8\n[ground]\nsize=[{width},8]\n[[entity]]\nprefab=\"road\"\npos=[0,0]\n"),
        );
        v.insert("prefabs/road.toml", format!("road={{speed=50}}\nfootprint=[{width},1]\ntile={{color=\"#555\"}}\n"));
        let mut loader = SceneLoader::new(&v);
        let scene = loader.load_scene("scenes/main.toml").unwrap();
        let mut w = World::new(&scene, 7);
        for block in 0..blocks {
            w.paint_lot([8 * block + 1, 1], CityZone::Homes).unwrap();
        }
        for _ in 0..2 {
            w.grow_lots([0, 0], 0, 1, |_, _, _| true);
            w.tick(&InputFrame::default(), &mut NoSystems);
        }
        let view = View {
            width: 640,
            height: 480,
            background: Rgba::BLACK,
            tile_w: 64,
            tile_h: 32,
            z_h: 32,
            pivot: [320., 240.],
            look: None,
        };
        let camera = Camera {
            view: CameraView::Iso,
            center: [width as f32 / 2.0, 2.0],
            turn: 315.0,
            zoom: 0.02,
            tilt: 30.0,
            distance: None,
        };
        (w, view, camera)
    }

    #[test]
    fn changing_one_building_reuses_the_other_chunk_and_cold_draw_agrees() {
        let (mut w, view, cam) = city(2);
        let mut stream = DistrictStream::default();
        let before = crate::list::build_with_stream(&w, &view, &cam, false, Some(&mut stream));
        assert_eq!(stream.stats.built_last, 2);
        assert!(before.chunks.iter().all(|c| c.0.id.band == 0));
        assert!(before.chunks.iter().all(|c| c.0.bounds[1][2] > 0.0 && c.0.bounds[1][2] < 1.0));
        assert_eq!(w.grow_lots([0, 0], 1, 1, |lot, _, _| lot.id == 0).len(), 1);
        let after = crate::list::build_with_stream(&w, &view, &cam, false, Some(&mut stream));
        assert_eq!((stream.stats.built_last, stream.stats.dropped_last), (1, 1));
        assert!(after.chunks.iter().any(|a| before.chunks.iter().any(|b| Arc::ptr_eq(&a.0, &b.0))));
        assert_eq!(after, crate::list::build(&w, &view, &cam, false));
        let cold = crate::list::build(&w, &view, &cam, false);
        for (a, b) in after.chunks.iter().zip(&cold.chunks) {
            assert_eq!(a.0.points, b.0.points);
            assert_eq!(a.0.faces, b.0.faces);
        }
    }

    #[test]
    fn picks_identify_the_lot_without_stealing_other_ground_or_road_cells() {
        let (w, mut view, mut cam) = city(1);
        cam.zoom = 1.0;
        view.look = Some(crate::LookClock {
            hour: 12.,
            minutes_per_step: 0.,
            sunrise: 6.,
            sunset: 18.,
            cell: 8.,
            ao: false,
            clouds: 0.,
            bloom: 0.,
            curve: crate::LookCurve::Aces,
            wet: 0.,
            reflect: false,
            light: false,
        });
        let draw = crate::list::build(&w, &view, &cam, false);
        assert_eq!(draw.instances.iter().filter(|i| i.part == Part::Ground).count(), 1);
        let mut list = crate::list::build(&w, &view, &cam, true);
        assert_eq!(list.instances.iter().filter(|i| i.part == Part::Ground).count(), 64);
        list.look = None;
        let p = crate::project(&list);
        let frame = crate::render(&p);
        let tap = |cell| {
            let [x, y] = crate::pick::cell_tap_point(&p, &frame, cell).unwrap();
            crate::pick::pick(&p, x as f32, y as f32)
        };
        assert_eq!(tap([5, 4]).ground, Some([5, 4]));
        assert_eq!(tap([0, 0]).hit, Some(0));
        let index = p.items.iter().position(|i| i.part == Part::Block && i.cell == [1, 1]).unwrap();
        let px = frame.owner.iter().position(|&n| n == index as u32 + 1).unwrap();
        assert_eq!(crate::pick::pick(&p, (px % 640) as f32, (px / 640) as f32).ground, Some([1, 1]));
    }

    #[test]
    fn upload_budget_has_no_holes_and_eye_height_sends_every_building_to_far() {
        let (w, view, mut cam) = city(72);
        let mut stream = DistrictStream::new([10., 20., 4000.]);
        let list = crate::list::build_with_stream(&w, &view, &cam, false, Some(&mut stream));
        assert_eq!(list.chunks.len(), DETAIL_BLOCKS);
        assert_eq!(list.instances.iter().filter(|i| i.far_building()).count(), 72 - DETAIL_BLOCKS);
        let _ = crate::list::build_with_stream(&w, &view, &cam, false, Some(&mut stream));
        assert_eq!(stream.stats.built_last, 0);
        stream.bands = OPEN_WORLD_BANDS;
        cam.view = CameraView::Perspective;
        cam.distance = None;
        cam.tilt = 60.;
        let overview = crate::list::build_with_stream(&w, &view, &cam, false, Some(&mut stream));
        assert_eq!(stream.stats.dropped_last, DETAIL_BLOCKS);
        assert!(overview.chunks.is_empty());
        assert_eq!(overview.instances.iter().filter(|i| i.far_building()).count(), 72);
        assert!(crate::look::casters(&overview, &[]).0.is_empty());
    }
}
