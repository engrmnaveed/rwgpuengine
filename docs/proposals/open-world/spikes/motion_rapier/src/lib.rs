//! Study spike (not engine code): the movement scene in a rented library, Rapier 0.36.1 in 3D
//! with its `enhanced-determinism` feature. Cars are boxes pushed by forces, people are capsules
//! that keep upright, buildings and posts are fixed. Same district, same drivers' wishes from
//! the same random numbers as the owned spike; the physics is Rapier's.
use ow_shared::district::{self, Plan};
use rapier3d::prelude::*;
use rwgpuengine_core::hash::Hasher64;
use rwgpuengine_core::math::sin_cos_deg64;
use rwgpuengine_core::rng::Rng;

pub struct Scene {
    pub world: PhysicsWorld,
    pub rng: Rng,
    pub frame: u64,
    /// The moving bodies in the order they were made, with what each wants: push and steer for a
    /// car, direction (turns) and speed for a walker.
    pub movers: Vec<(RigidBodyHandle, bool, [f32; 2])>,
    pub fixed: usize,
}

impl Scene {
    pub fn new(plan: &Plan, cars: u32, walkers: u32, seed: u64) -> Scene {
        let mut world = PhysicsWorld::new();
        world.gravity = Vector::new(0.0, 0.0, -9.81);
        world.integration_parameters.dt = 1.0 / 60.0;
        let [sx, sy] = plan.size();
        world.insert(RigidBodyBuilder::fixed().translation(Vector::new(sx / 2.0, sy / 2.0, -0.5)), ColliderBuilder::cuboid(sx, sy, 0.5).friction(0.9));
        // A wall around the district, where the owned spike keeps positions inside its size.
        for (mid, half) in [([sx / 2.0, -1.0], [sx, 1.0]), ([sx / 2.0, sy + 1.0], [sx, 1.0]), ([-1.0, sy / 2.0], [1.0, sy]), ([sx + 1.0, sy / 2.0], [1.0, sy])] {
            world.insert(RigidBodyBuilder::fixed().translation(Vector::new(mid[0], mid[1], 5.0)), ColliderBuilder::cuboid(half[0], half[1], 5.0));
        }
        let mut fixed = 5;
        for by in 0..plan.blocks[1] {
            for bx in 0..plan.blocks[0] {
                for lot in district::lots(plan, bx, by) {
                    let (mid, half) = lot.rect();
                    world.insert(RigidBodyBuilder::fixed().translation(Vector::new(mid[0], mid[1], 5.0)), ColliderBuilder::cuboid(half[0], half[1], 5.0));
                    fixed += 1;
                }
                let lo = plan.block_lo(bx, by);
                let [bw, bh] = plan.block;
                let mut s = 6.4;
                while s < bw {
                    for y in [lo[1] - 2.3, lo[1] + bh + 2.3] {
                        world.insert(RigidBodyBuilder::fixed().translation(Vector::new(lo[0] + s, y, 3.0)), ColliderBuilder::capsule_z(3.0, 0.16));
                        fixed += 1;
                    }
                    s += 25.6;
                }
            }
        }
        let mut rng = Rng::new(seed);
        let mut movers = Vec::new();
        let [px, py] = plan.pitch();
        for k in 0..cars + walkers {
            let car = k < cars;
            let along_x = rng.below(2) == 0;
            let lane = if car { 2.0 } else { 5.5 } * if rng.below(2) == 0 { 1.0 } else { -1.0 };
            let (x, y, heading) = if along_x {
                let j = rng.below(plan.blocks[1] + 1) as f32;
                (rng.below((sx * 10.0) as u32) as f32 / 10.0, j * py + lane, if lane < 0.0 { 0.0 } else { 180.0 })
            } else {
                let i = rng.below(plan.blocks[0] + 1) as f32;
                (i * px + lane, rng.below((sy * 10.0) as u32) as f32 / 10.0, if lane > 0.0 { 90.0 } else { 270.0 })
            };
            let (x, y) = (x.clamp(1.0, sx - 1.0), y.clamp(1.0, sy - 1.0));
            let handle = if car {
                let (s, c) = sin_cos_deg64(heading as f64 / 2.0);
                let body = RigidBodyBuilder::dynamic().pose(Pose::from_parts(Vector::new(x, y, 0.75), Rotation::from_xyzw(0.0, 0.0, s as f32, c as f32))).linear_damping(0.3).angular_damping(2.0);
                world.insert(body, ColliderBuilder::cuboid(2.2, 0.9, 0.6).friction(0.03).friction_combine_rule(CoefficientCombineRule::Min).density(180.0)).0
            } else {
                let body = RigidBodyBuilder::dynamic().translation(Vector::new(x, y, 0.9)).lock_rotations();
                world.insert(body, ColliderBuilder::capsule_z(0.55, 0.3).friction(0.2).density(250.0)).0
            };
            movers.push((handle, car, if car { [0.6, 0.0] } else { [heading / 360.0, 1.4] }));
        }
        Scene { world, rng, frame: 0, movers, fixed }
    }

    pub fn step(&mut self) {
        if self.frame.is_multiple_of(40) {
            for m in &mut self.movers {
                m.2 = if m.1 {
                    [self.rng.range_i32(-300, 1000) as f32 / 1000.0, self.rng.range_i32(-1000, 1000) as f32 / 1000.0]
                } else {
                    [self.rng.range_i32(0, 999) as f32 / 1000.0, self.rng.range_i32(600, 1800) as f32 / 1000.0]
                };
            }
        }
        for (handle, car, want) in &self.movers {
            let Some(b) = self.world.bodies.get_mut(*handle) else { continue };
            b.reset_forces(true);
            b.reset_torques(true);
            if *car {
                let fwd = *b.rotation() * Vector::X;
                let mass = b.mass();
                let speed = b.linvel().dot(fwd);
                // A box has no wheels: it slides on the ground with almost no friction, and what a
                // tyre does (grip sideways) is a force against its sideways speed.
                let side = *b.rotation() * Vector::Y;
                let slip = b.linvel().dot(side);
                b.add_force(fwd * (want[0] * 6.0 * mass) - side * (slip * 4.0 * mass), true);
                b.add_torque(Vector::new(0.0, 0.0, want[1] * speed * 0.35 * mass), true);
            } else {
                let (s, c) = sin_cos_deg64(want[0] as f64 * 360.0);
                let v = b.linvel();
                b.set_linvel(Vector::new(c as f32 * want[1], s as f32 * want[1], v.z), true);
            }
        }
        self.world.step();
        self.frame += 1;
    }

    pub fn hash(&self) -> u64 {
        let mut h = Hasher64::new();
        h.u64(self.frame);
        for (handle, _, _) in &self.movers {
            let b = &self.world.bodies[*handle];
            let (t, r, v) = (b.translation(), b.rotation(), b.linvel());
            for f in [t.x, t.y, t.z, r.x, r.y, r.z, r.w, v.x, v.y, v.z] {
                h.u32(if f.is_nan() { f32::NAN.to_bits() } else { (f + 0.0).to_bits() });
            }
        }
        h.finish()
    }

    /// Where the first car is, to see that the scene lives.
    pub fn first(&self) -> [f32; 3] {
        let t = self.world.bodies[self.movers[0].0].translation();
        [t.x, t.y, t.z]
    }
}

pub fn run(cars: u32, walkers: u32, blocks: [u32; 2], steps: u32) -> (u64, [f32; 3], usize) {
    let mut s = Scene::new(&Plan::city(blocks), cars, walkers, 20_261_130);
    for _ in 0..steps {
        s.step();
    }
    (s.hash(), s.first(), s.fixed)
}

/// For the wasm build: the state hash of a scene.
#[unsafe(no_mangle)]
pub extern "C" fn rapier_hash(cars: u32, walkers: u32, bx: u32, by: u32, steps: u32) -> u64 {
    run(cars, walkers, [bx, by], steps).0
}
