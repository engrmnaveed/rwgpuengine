//! Street-scale detail for the city. Dynamic objects use the same shape
//! models, skin matrices, lamps and cell picking as ordinary instances.
use std::sync::Arc;

use crate::{
    Instance, Mesh, Model, Part,
    skin::{self, BoneMat, Skeleton},
};
use rwgpuengine_core::color::Rgba;
use rwgpuengine_data::{Axis, PartLink, ShapeDef, ShapeKind, ShapeMore};
use rwgpuengine_sim::{ROAD_DIRS, World};

const CARS: usize = 5;
const TRUCK: usize = CARS;
const SIGNAL: usize = TRUCK + 1;
const WORKER: usize = SIGNAL + 2;
const KINDS: usize = WORKER + 5;

// Shapes in metres about the middle of the road or actor, facing +x.
// One conversion per model, independent of camera and substep count.
fn block(at: [f32; 3], size: [f32; 3], color: u32) -> ShapeDef {
    ShapeDef {
        kind: ShapeKind::Box,
        at,
        size,
        color: Rgba::rgb((color >> 16) as u8, (color >> 8) as u8, color as u8),
        turn: 0,
        source: 0,
        more: None,
    }
}

fn more(s: &mut ShapeDef) -> &mut ShapeMore {
    Arc::make_mut(s.more.get_or_insert_with(Arc::default))
}

fn vehicle(kind: usize) -> Vec<ShapeDef> {
    let truck = kind == TRUCK;
    let paint = [0xed5c46, 0x4a98bd, 0xffce65, 0xf3ead0, 0x49bba0, 0x136380][kind];
    let mut v = vec![
        block([-2.14, -0.91, 0.31], [4.28, 1.82, 0.60], paint),
        block([-2.19, -0.89, 0.24], [4.38, 1.78, 0.13], 0x252c36),
        block([2.135, -0.38, 0.47], [0.06, 0.76, 0.23], 0x172632),
    ];
    let (start, width, roof) = if truck { (0.73, 1.22, 1.84) } else { (-1.32, 2.28, 1.43) };
    let mut glass = block([start, -0.80, 0.9], [width, 1.6, roof - 0.89], 0x55728a);
    more(&mut glass).glass = true;
    v.push(glass);
    v.push(block([start + 0.04, -0.78, roof], [width - 0.08, 1.56, 0.12], paint));
    if truck {
        v.push(block([-2.10, -1.00, 0.83], [2.74, 2.00, 1.60], 0xfff2d3));
        v.push(block([-2.12, -1.02, 1.20], [2.78, 2.04, 0.32], 0xef8338));
    }
    for side in [-1.0, 1.0] {
        for x in [-1.43, 1.40] {
            let mut tyre = block([x - 0.34, side * 0.89 - 0.115, 0.0], [0.68, 0.68, 0.23], 0x19212c);
            tyre.kind = ShapeKind::Cylinder;
            // Rotate through its centre to run along the axle.
            tyre.at[1] = side * 0.89 - 0.34;
            tyre.at[2] = 0.34 - 0.115;
            more(&mut tyre).axis = Axis::X;
            more(&mut tyre).angle = 90.0;
            v.push(tyre);
        }
        for (x, color, glow) in [(2.12, 0xffefbd, 4.0), (-2.21, 0xff3529, 2.1)] {
            let mut lamp = block([x, side * 0.65 - 0.16, 0.55], [0.09, 0.32, 0.19], color);
            more(&mut lamp).glow = glow;
            v.push(lamp);
        }
        if !truck {
            v.push(block([-0.32, side * 0.80 - 0.03, 0.89], [0.105, 0.06, 0.56], paint));
        }
    }
    v
}

fn signal(green: bool) -> Vec<ShapeDef> {
    // One approach. The stop pole stands at the edge of the crossing.
    let mut v = vec![
        block([-3.72, 3.49, 0.01], [0.15, 0.15, 2.9], 0x303746),
        block([-3.85, 3.27, 2.56], [0.37, 0.58, 1.17], 0x19212b),
        block([-3.97, 3.22, 3.70], [0.51, 0.68, 0.11], 0x293242),
    ];
    for (z, on, color) in [(3.21, !green, 0xff2a19), (2.75, green, 0x22ff86)] {
        let mut lens = block([-3.90, 3.40, z], [0.075, 0.32, 0.31], if on { color } else { 0x37414a });
        if on {
            more(&mut lens).glow = 5.0;
        }
        v.push(lens);
    }
    for i in 0..6 {
        v.push(block([-3.74, -2.67 + i as f32 * 0.97, 0.056], [1.0, 0.49, 0.014], 0xe2e3d5));
    }
    v
}

fn worker(palette: usize) -> Vec<ShapeDef> {
    let coat = [0xff9d29, 0x23879e, 0xea544b, 0x769736, 0x765588][palette];
    let face = [0x985c3c, 0xe3ae80, 0xffc99a, 0x76412e, 0xc08459][palette];
    let joint = |name: &str, y, z| PartLink { name: Arc::from(name), axis: Axis::Y, pivot: [0.0, y, z] };
    let spine = joint("spine", 0., 0.82);
    let head = joint("head", 0., 1.42);
    let mut body = Vec::new();
    let mut add = |pos, size, color, links: &[PartLink]| {
        let mut shape = block(pos, size, color);
        more(&mut shape).parts = links.to_vec();
        body.push(shape);
    };
    add([-0.15, -0.22, 0.8], [0.30, 0.44, 0.6], coat, std::slice::from_ref(&spine));
    add([-0.13, -0.14, 1.39], [0.28, 0.28, 0.31], face, &[head.clone(), spine.clone()]);
    add([-0.15, -0.16, 1.62], [0.36, 0.32, 0.105], 0x332c32, &[head, spine.clone()]);
    for (side, leg, knee, arm) in [(-1.0, "thigh_l", "shin_l", "arm_l"), (1.0, "thigh_r", "shin_r", "arm_r")] {
        let y = side * 0.115;
        let hip = joint(leg, y, 0.83);
        let shin = joint(knee, y, 0.43);
        add([-0.10, y - 0.087, 0.4], [0.20, 0.174, 0.44], 0x304358, std::slice::from_ref(&hip));
        add([-0.085, y - 0.075, 0.09], [0.17, 0.15, 0.35], 0x2a384b, &[shin.clone(), hip.clone()]);
        add([-0.09, y - 0.08, 0.0], [0.27, 0.16, 0.11], 0x1d242c, &[shin, hip]);
        let shoulder = joint(arm, side * 0.28, 1.32);
        add([-0.07, side * 0.28 - 0.065, 0.78], [0.14, 0.13, 0.57], coat, &[shoulder, spine.clone()]);
    }
    body
}

fn local(mut point: [f32; 3], cell: f32) -> [f32; 3] {
    point[0] = 0.5 + point[0] / cell;
    point[1] = 0.5 + point[1] / cell;
    point[2] /= cell;
    point
}

fn model(kind: usize, turn: u8, cell: f32) -> Model {
    let mut shapes = if kind < SIGNAL {
        vehicle(kind)
    } else if kind < WORKER {
        signal(kind == SIGNAL + 1)
    } else {
        worker(kind - WORKER)
    };
    for s in &mut shapes {
        s.at = local(s.at, cell);
        s.size = s.size.map(|v| v / cell);
        if let Some(m) = &mut s.more {
            for link in &mut Arc::make_mut(m).parts {
                link.pivot = local(link.pivot, cell);
            }
        }
    }
    Model {
        shapes: shapes.into(),
        footprint: [1, 1],
        turn,
        heading: None,
        pose: None,
        skin_cell: if kind >= WORKER { cell } else { 0. },
    }
}

fn offset(p: [f64; 2], dir: u8, along: f64, across: f64) -> [f64; 2] {
    let [x, y] = ROAD_DIRS[dir as usize].map(f64::from);
    [p[0] + x * along - y * across, p[1] + y * along + x * across]
}

pub(crate) fn append(
    world: &World,
    eye: [f64; 3],
    bands: [f64; 3],
    seq: &mut u32,
    instances: &mut Vec<Instance>,
    models: &mut Vec<Model>,
    bones: &mut Vec<BoneMat>,
) {
    if eye[2].abs() > bands[1] {
        return;
    }
    let cell = world.cell;
    let net = world.network();
    let distance2 = |[x, y]: [f64; 2]| (x - eye[0]) * (x - eye[0]) + (y - eye[1]) * (y - eye[1]) + eye[2] * eye[2];
    let mut slots = [[None; 4]; KINDS];
    let mut skeletons: [Option<Skeleton>; 5] = std::array::from_fn(|_| None);
    let mut place = |kind: usize, dir: u8, pos: [f64; 2], height: f64, stride: f64| {
        let turn = if kind >= WORKER { 0 } else { dir };
        let (slot, top) = *slots[kind][turn as usize].get_or_insert_with(|| {
            let m = model(kind, turn, cell as f32);
            let top = m.height();
            if kind >= WORKER {
                skeletons[kind - WORKER] = Skeleton::from_shapes(&m.shapes, [1, 1]);
            }
            models.push(m);
            ((models.len() - 1) as u32, top)
        });
        let [x, y] = pos.map(|v| (v / cell) as f32);
        let skin_base = if kind >= WORKER {
            let skel = skeletons[kind - WORKER].as_ref().unwrap();
            let base = skin::pose_walk_into(skel, stride / skin::STRIDE_METRES, f64::from(dir) * 90.0, bones);
            // The district walk's bob is in one-metre cells.
            let bob = bones[base as usize].rows[2][3];
            for bone in &mut bones[base as usize..] {
                bone.rows[2][3] += bob / (cell as f32) - bob;
            }
            base
        } else {
            u32::MAX
        };
        let half = if kind >= WORKER { 0. } else { 0.5 };
        *seq += 1;
        instances.push(Instance {
            entity: None,
            part: Part::Shape(ShapeKind::Box),
            enabled: true,
            cell: [x.round() as i32, y.round() as i32],
            mesh: Mesh::Model(slot),
            pos: [x - half, y - half, (height / cell) as f32],
            size: [1., 1., top],
            color: Rgba::WHITE,
            top: Rgba::WHITE,
            layer: 0,
            seq: *seq,
            texture: 0,
            skin_base,
        });
    };
    if world.city_traffic().driving() > 0 {
        for car in world.city_traffic().iter_cars() {
            let lane = net.lanes[car.lane as usize];
            let start = lane.key.start.map(|v| f64::from(v) * cell);
            let dir = lane.key.dir;
            let p = offset(start, dir, car.s, 1.57);
            if distance2(p) > bands[1] * bands[1] {
                continue;
            }
            let kind = if world.population().is_truck(car.who) { TRUCK } else { car.who as usize % CARS };
            place(kind, dir, p, 0.06, 0.);
        }
    }
    if eye[2].abs() > bands[0] {
        return;
    }
    for walker in world.city_walkers() {
        let p = offset(walker.pos, walker.dir, 0.0, 3.61);
        if distance2(p) <= bands[0] * bands[0] {
            place(WORKER + walker.citizen as usize % 5, walker.dir, p, 0.14, walker.metres);
        }
    }
    for node in &net.nodes {
        if !node.signal {
            continue;
        }
        let p = node.cell.map(|v| f64::from(v) * cell);
        if distance2(p) > bands[0] * bands[0] {
            continue;
        }
        for &out in node.out_lanes() {
            let incoming = out ^ 1;
            let green = world.city_traffic().is_green(net, incoming, world.city_traffic_tick());
            place(SIGNAL + usize::from(green), net.lanes[incoming as usize].key.dir, p, 0., 0.);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use rwgpuengine_data::{SceneLoader, Vfs};
    use rwgpuengine_sim::{InputFrame, NoSystems, PopulationUse, Step};

    #[test]
    fn mobility_has_live_signals_shared_car_models_and_skinned_walkers() {
        let mut files = Vfs::new();
        let mut text = String::from("[scene]\ncell=8.0\n");
        files.insert("prefabs/road.toml", "road={speed=50}\ntile={color=\"#555\"}\n");
        for x in 0..=8 {
            for y in 0..=8 {
                if x == 4 || y == 4 {
                    text.push_str(&format!("[[entity]]\nprefab=\"road\"\npos=[{x},{y}]\n"));
                }
            }
        }
        files.insert("scenes/main.toml", text);
        let scene = SceneLoader::new(&files).load_scene("scenes/main.toml").unwrap();
        let mut w = World::new(&scene, 7);
        let input = InputFrame::default();
        let mut s = Step::new(&mut w, &input, "town");
        s.set_premises(1, [0, 4], PopulationUse::Homes, 1);
        s.set_premises(2, [4, 4], PopulationUse::Shops, 1);
        s.spawn_city_trip([4, 0], [4, 8], 2);
        s.spawn_city_trip([4, 4], [4, 8], 7);
        w.tick(&input, &mut NoSystems);
        Step::new(&mut w, &input, "town").advance_population(540);
        let draw = |world: &World, z| {
            let (mut seq, mut instances, mut models, mut bones) = (0, Vec::new(), Vec::new(), Vec::new());
            append(world, [32., 32., z], [90., 260., 900.], &mut seq, &mut instances, &mut models, &mut bones);
            (instances, models, bones)
        };
        let (instances, models, bones) = draw(&w, 8.);
        assert_eq!((instances.len(), models.len()), (7, 6));
        assert!(!bones.is_empty());
        assert!(instances.iter().all(|i| i.entity.is_none()));
        assert_eq!(instances.iter().filter(|i| i.skin_base != u32::MAX).count(), 1);
        let lens = |models: &[Model]| {
            models
                .iter()
                .filter(|m| m.turn == 0)
                .flat_map(|m| m.shapes.iter())
                .find(|s| s.more().glow == 5.)
                .unwrap()
                .color
        };
        w.frame += w.city_traffic().green_frames;
        assert_ne!(lens(&models), lens(&draw(&w, 8.).1));
        let (mid, shared, _) = draw(&w, 150.);
        assert_eq!((mid.len(), shared.len()), (2, 1));
        assert!(draw(&w, 300.).0.is_empty());
    }
}
