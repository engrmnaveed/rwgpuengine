//! What a frame is made of, for both renderers of the spikes: a camera, the light of a time of
//! day, lamps in a grid, materials, the still world in chunks and the things that move.
use crate::mesh::{Mesh, Xf, cross, dot, norm, scale, sub};
use crate::modeltext::Material;

#[derive(Clone, Copy, Debug)]
pub struct Camera {
    pub eye: [f32; 3],
    pub fwd: [f32; 3],
    pub right: [f32; 3],
    pub up: [f32; 3],
    /// The tangent of half the upright field of view.
    pub tan_y: f32,
    pub near: f32,
    pub w: u32,
    pub h: u32,
}

impl Camera {
    pub fn look_at(eye: [f32; 3], target: [f32; 3], tan_y: f32, w: u32, h: u32) -> Camera {
        let fwd = norm(sub(target, eye));
        let right = norm(cross(fwd, [0.0, 0.0, 1.0]));
        let up = cross(right, fwd);
        Camera { eye, fwd, right, up, tan_y, near: 0.25, w, h }
    }
    pub fn aspect(&self) -> f32 {
        self.w as f32 / self.h as f32
    }
    /// Rows of the matrix that takes a world point to clip space. Depth is reversed and the far
    /// plane is at infinity: `z / w` is `near / distance`, 1 at the near plane.
    pub fn view_proj(&self) -> [[f32; 4]; 4] {
        let (fx, fy) = (1.0 / (self.tan_y * self.aspect()), 1.0 / self.tan_y);
        let row = |a: [f32; 3], k: f32| [a[0] * k, a[1] * k, a[2] * k, -dot(self.eye, a) * k];
        [row(self.right, fx), row(self.up, fy), [0.0, 0.0, 0.0, self.near], row(self.fwd, 1.0)]
    }
    /// The direction a pixel's centre looks along (not of unit length).
    pub fn ray(&self, nx: f32, ny: f32) -> [f32; 3] {
        let (tx, ty) = (nx * self.tan_y * self.aspect(), ny * self.tan_y);
        [
            self.fwd[0] + self.right[0] * tx + self.up[0] * ty,
            self.fwd[1] + self.right[1] * tx + self.up[1] * ty,
            self.fwd[2] + self.right[2] * tx + self.up[2] * ty,
        ]
    }
}

pub const TEX: u32 = 1;
pub const SHADOW: u32 = 2;
pub const LAMPS: u32 = 4;
pub const FOG: u32 = 8;
pub const SPEC: u32 = 16;
pub const ALL: u32 = 31;
/// Level 2 (piece E9). Lamps that light pools on the ground and windows that light the night, in
/// a night that is dark.
pub const NIGHT2: u32 = 32;
/// Shadow in corners and under things, from the depth of the frame (ambient occlusion).
pub const AO: u32 = 64;
/// Relief on surfaces and roughness from the photographs' maps.
pub const RELIEF: u32 = 128;
/// Glass that shows the sky, and a shine that depends on the angle.
pub const GLASS: u32 = 256;
/// A sky with clouds, and a sun's halo.
pub const SKY2: u32 = 512;
/// An exposure and a filmic curve to the display that keeps bright lights from turning a color.
pub const CURVE2: u32 = 1024;
/// A glow around bright lights.
pub const BLOOM: u32 = 2048;
pub const LOOK2: u32 = NIGHT2 | AO | RELIEF | GLASS | SKY2 | CURVE2 | BLOOM;
/// Level 4 (part `reflect`): what glass and wet ground reflect is taken from the frame itself
/// where the frame holds it, and from the sky where it does not.
pub const REFLECT: u32 = 4096;
/// Level 4: the ground is wet (`Env::wet`): darker, glossy, with puddles and the lamps in it.
pub const WET: u32 = 8192;
/// Level 4 (part `wear`): dirt at the foot of walls, streaks down them, grime on the ground.
pub const WEAR: u32 = 16384;
/// Level 4 (part `light`): light from the sunlit ground onto walls, more sky in the shadows, a
/// haze that takes the sun's color toward the sun.
pub const LIGHT: u32 = 32768;

/// The light of one time of day. Colors are linear light.
#[derive(Clone, Copy, Debug)]
pub struct Env {
    /// Toward the sun (or the moon), of unit length.
    pub sun_dir: [f32; 3],
    pub sun: [f32; 3],
    pub sky: [f32; 3],
    pub ground: [f32; 3],
    pub horizon: [f32; 3],
    pub zenith: [f32; 3],
    /// Fog: the distance in metres at which a thing has lost three quarters of its color is `1 / fog`.
    pub fog: f32,
    /// 0 by day, 1 at night: how much lamps and lit windows shine.
    pub night: f32,
    pub flags: u32,
    /// Level 2: how much the light is scaled before the curve to the display.
    pub exposure: f32,
    /// Level 2: how much of the sky the clouds cover, 0 to 1.
    pub clouds: f32,
    /// Level 2: how strongly bright lights glow.
    pub bloom: f32,
    /// Level 2: how strong a lamp is, and how brightly a lit window shines.
    pub lamp_gain: f32,
    pub window_glow: f32,
    /// Level 4: how wet the ground is, 0 to 1 (with the flag `WET`).
    pub wet: f32,
}

/// What level 2 adds to an `Env` of level 0: nothing, unless its flags ask.
const PLAIN: (f32, f32, f32, f32, f32) = (1.0, 0.0, 0.0, 1.0, 1.1);

impl Env {
    pub fn day() -> Env {
        Env {
            sun_dir: norm([-0.45, -0.62, 0.64]),
            sun: [2.5, 2.3, 2.0],
            sky: [0.42, 0.52, 0.72],
            ground: [0.22, 0.20, 0.18],
            horizon: [0.62, 0.74, 0.90],
            zenith: [0.16, 0.36, 0.78],
            fog: 1.0 / 1800.0,
            night: 0.0,
            flags: ALL,
            exposure: PLAIN.0,
            clouds: PLAIN.1,
            bloom: PLAIN.2,
            lamp_gain: PLAIN.3,
            window_glow: PLAIN.4,
            wet: 0.0,
        }
    }
    pub fn dusk() -> Env {
        Env {
            sun_dir: norm([-0.80, -0.45, 0.17]),
            sun: [2.6, 1.25, 0.55],
            sky: [0.30, 0.30, 0.48],
            ground: [0.10, 0.08, 0.08],
            horizon: [0.95, 0.52, 0.30],
            zenith: [0.10, 0.14, 0.38],
            fog: 1.0 / 1400.0,
            night: 0.55,
            flags: ALL,
            exposure: PLAIN.0,
            clouds: PLAIN.1,
            bloom: PLAIN.2,
            lamp_gain: PLAIN.3,
            window_glow: PLAIN.4,
            wet: 0.0,
        }
    }
    pub fn night() -> Env {
        Env {
            sun_dir: norm([0.35, -0.55, 0.76]),
            sun: [0.10, 0.13, 0.22],
            sky: [0.020, 0.030, 0.060],
            ground: [0.012, 0.012, 0.016],
            horizon: [0.030, 0.040, 0.075],
            zenith: [0.004, 0.008, 0.024],
            fog: 1.0 / 1200.0,
            night: 1.0,
            flags: ALL,
            exposure: PLAIN.0,
            clouds: PLAIN.1,
            bloom: PLAIN.2,
            lamp_gain: PLAIN.3,
            window_glow: PLAIN.4,
            wet: 0.0,
        }
    }
    /// Level 2's day: the same sun, a sky with clouds, an exposure for the filmic curve.
    pub fn day2() -> Env {
        Env {
            sun: [2.6, 2.4, 2.1],
            sky: [0.34, 0.44, 0.64],
            ground: [0.20, 0.18, 0.15],
            horizon: [0.70, 0.78, 0.88],
            zenith: [0.13, 0.30, 0.68],
            fog: 1.0 / 1500.0,
            flags: ALL | LOOK2,
            exposure: 1.25,
            clouds: 0.55,
            bloom: 0.04,
            lamp_gain: 1.0,
            window_glow: 2.0,
            ..Env::day()
        }
    }
    pub fn dusk2() -> Env {
        Env { flags: ALL | LOOK2, exposure: 1.6, clouds: 0.5, bloom: 0.15, lamp_gain: 14.0, window_glow: 0.7, ..Env::dusk() }
    }
    /// Level 2's night: the moon and the sky give almost nothing; lamps and windows light the street.
    pub fn night2() -> Env {
        Env {
            sun_dir: norm([0.35, -0.55, 0.76]),
            sun: [0.022, 0.028, 0.050],
            sky: [0.0080, 0.0100, 0.0170],
            ground: [0.0050, 0.0045, 0.0045],
            horizon: [0.020, 0.017, 0.022],
            zenith: [0.0015, 0.0025, 0.0070],
            fog: 1.0 / 900.0,
            night: 1.0,
            flags: ALL | LOOK2,
            exposure: 2.4,
            clouds: 0.45,
            bloom: 0.3,
            lamp_gain: 14.0,
            window_glow: 0.7,
            wet: 0.0,
        }
    }
}

#[derive(Clone, Copy, Debug)]
pub struct Lamp {
    pub pos: [f32; 3],
    pub radius: f32,
    pub color: [f32; 3],
}

/// Which lamps reach each square of ground, so that a pixel asks only for those.
#[derive(Clone, Debug, Default)]
pub struct LampGrid {
    pub origin: [f32; 2],
    pub cell: f32,
    pub nx: u32,
    pub ny: u32,
    /// Per cell: where its lamps start in `index`, and how many.
    pub cells: Vec<[u32; 2]>,
    pub index: Vec<u32>,
}

pub const LAMPS_PER_CELL: usize = 12;

impl LampGrid {
    pub fn build(lamps: &[Lamp], lo: [f32; 2], hi: [f32; 2], cell: f32) -> LampGrid {
        let nx = (((hi[0] - lo[0]) / cell).ceil() as u32).max(1);
        let ny = (((hi[1] - lo[1]) / cell).ceil() as u32).max(1);
        let mut lists: Vec<Vec<u32>> = vec![Vec::new(); (nx * ny) as usize];
        for (i, l) in lamps.iter().enumerate() {
            let span = |p: f32, o: f32, n: u32| {
                let a = (((p - l.radius - o) / cell).floor().max(0.0)) as u32;
                let b = (((p + l.radius - o) / cell).floor().max(0.0) as u32).min(n - 1);
                a..=b
            };
            for cy in span(l.pos[1], lo[1], ny) {
                for cx in span(l.pos[0], lo[0], nx) {
                    let list = &mut lists[(cy * nx + cx) as usize];
                    if list.len() < LAMPS_PER_CELL {
                        list.push(i as u32);
                    }
                }
            }
        }
        let mut g = LampGrid { origin: lo, cell, nx, ny, cells: Vec::new(), index: Vec::new() };
        for list in lists {
            g.cells.push([g.index.len() as u32, list.len() as u32]);
            g.index.extend(list);
        }
        g
    }
    pub fn at(&self, x: f32, y: f32) -> &[u32] {
        let cx = ((x - self.origin[0]) / self.cell).floor();
        let cy = ((y - self.origin[1]) / self.cell).floor();
        if cx < 0.0 || cy < 0.0 || cx >= self.nx as f32 || cy >= self.ny as f32 {
            return &[];
        }
        let [start, n] = self.cells[(cy as u32 * self.nx + cx as u32) as usize];
        &self.index[start as usize..(start + n) as usize]
    }
}

/// A thing that moves: one copy of a model.
#[derive(Clone, Copy, Debug)]
pub struct Inst {
    pub model: u32,
    pub xf: Xf,
    pub owner: u32,
}

/// A piece of the still world, as one mesh in world coordinates.
#[derive(Clone, Debug, Default)]
pub struct Chunk {
    pub mesh: Mesh,
    pub lo: [f32; 3],
    pub hi: [f32; 3],
    /// Level 4's detail by distance: 0 always drawn; 1 near, 2 full, 3 bare, each drawn only at
    /// its distance from the camera (`band_for`).
    pub band: u8,
}

/// Level 4: within this many metres of the camera a block is drawn near (all its detail); within
/// `FULL_UNTIL` with level 2's detail; beyond, bare.
pub const NEAR_UNTIL: f32 = 90.0;
pub const FULL_UNTIL: f32 = 260.0;

/// The band a box is drawn in from `eye`: by the distance to its nearest point.
pub fn band_for(eye: [f32; 3], lo: [f32; 3], hi: [f32; 3]) -> u8 {
    let mut d2 = 0.0;
    for k in 0..3 {
        let d = (lo[k] - eye[k]).max(eye[k] - hi[k]).max(0.0);
        d2 += d * d;
    }
    if d2 < NEAR_UNTIL * NEAR_UNTIL {
        1
    } else if d2 < FULL_UNTIL * FULL_UNTIL {
        2
    } else {
        3
    }
}

impl Chunk {
    /// Whether this chunk is drawn from `eye` (both renderers ask the same question).
    pub fn shown(&self, eye: [f32; 3]) -> bool {
        self.band == 0 || self.band == band_for(eye, self.lo, self.hi)
    }
}

/// Level 4 (part `skin`): a skinned model's vertex carries two bones and the second one's weight
/// in its `owner` (bone 0 in bits 0 to 7, bone 1 in 8 to 15, weight in 16 to 31, of 65535).
pub fn skin_code(b0: u32, b1: u32, w1: f32) -> u32 {
    b0 | (b1 << 8) | (((w1.clamp(0.0, 1.0) * 65535.0 + 0.5).floor() as u32) << 16)
}

/// A point and a direction through two bones, as the GPU's `model_point` does it: each bone's row
/// dotted with the point, the two blended by the weight.
pub fn skin_point(pose: &[Xf], code: u32, p: [f32; 3], n: [f32; 3]) -> ([f32; 3], [f32; 3]) {
    let (b0, b1) = ((code & 255) as usize, ((code >> 8) & 255) as usize);
    let w1 = (code >> 16) as f32 / 65535.0;
    let w0 = 1.0 - w1;
    let row = |x: &Xf, r: usize, v: [f32; 3], t: f32| x.m[r][0] * v[0] + x.m[r][1] * v[1] + x.m[r][2] * v[2] + t * x.t[r];
    let mut q = [0.0; 3];
    let mut m = [0.0; 3];
    for r in 0..3 {
        q[r] = row(&pose[b0], r, p, 1.0) * w0 + row(&pose[b1], r, p, 1.0) * w1;
        m[r] = row(&pose[b0], r, n, 0.0) * w0 + row(&pose[b1], r, n, 0.0) * w1;
    }
    (q, crate::mesh::norm(m))
}

#[derive(Clone, Debug, Default)]
pub struct Scene {
    pub chunks: Vec<Chunk>,
    pub models: Vec<Mesh>,
    pub insts: Vec<Inst>,
    /// Level 4: the bones' places of each skinned copy (`None` for a copy that is not skinned),
    /// one entry per entry of `insts`.
    pub poses: Vec<Option<Vec<Xf>>>,
    /// Every vertex's `mat` is an index into this list.
    pub materials: Vec<Material>,
    pub lamps: Vec<Lamp>,
    pub grid: LampGrid,
    /// What each owner number is, for reports: `owners[n - 1]` names owner `n`.
    pub owners: Vec<String>,
}

impl Scene {
    pub fn material(&mut self, m: &Material) -> u32 {
        let mut m = m.clone();
        // From level 1 up, a layer that keeps its photograph's color is only nudged by the material's.
        if crate::level::get().photos() && crate::photo::own(m.texture as usize) {
            m.color = crate::photo::soften(m.color);
        }
        let m = &m;
        match self.materials.iter().position(|x| x == m) {
            Some(i) => i as u32,
            None => {
                self.materials.push(m.clone());
                self.materials.len() as u32 - 1
            }
        }
    }
    pub fn owner(&mut self, name: impl Into<String>) -> u32 {
        self.owners.push(name.into());
        self.owners.len() as u32
    }
    /// Everything as one mesh in world coordinates: what the CPU reference draws.
    pub fn flat(&self) -> Mesh {
        self.flat_from(None)
    }
    /// What the CPU reference draws from `cam`: with level 4's detail by distance, the band of each
    /// block that the camera's distance asks for.
    pub fn flat_for(&self, cam: &Camera) -> Mesh {
        self.flat_from(Some(cam.eye))
    }
    fn flat_from(&self, eye: Option<[f32; 3]>) -> Mesh {
        let mut all = Mesh::default();
        for c in &self.chunks {
            if eye.is_none_or(|e| c.shown(e)) {
                all.append(&c.mesh, &Xf::ID, u32::MAX);
            }
        }
        for (k, i) in self.insts.iter().enumerate() {
            match self.poses.get(k).and_then(Option::as_ref) {
                Some(pose) => {
                    let mut posed = self.models[i.model as usize].clone();
                    for v in &mut posed.v {
                        (v.p, v.n) = skin_point(pose, v.owner, v.p, v.n);
                    }
                    all.append(&posed, &i.xf, i.owner);
                }
                None => all.append(&self.models[i.model as usize], &i.xf, i.owner),
            }
        }
        all
    }
    pub fn tris(&self) -> usize {
        self.chunks.iter().map(|c| c.mesh.tris()).sum::<usize>() + self.insts.iter().map(|i| self.models[i.model as usize].tris()).sum::<usize>()
    }
}

/// One of the sun's shadow maps: a square of ground seen from the sun.
#[derive(Clone, Copy, Debug)]
pub struct Cascade {
    pub center: [f32; 3],
    pub right: [f32; 3],
    pub up: [f32; 3],
    pub toward: [f32; 3],
    /// Half the side of the square, in metres.
    pub radius: f32,
    /// How far toward the sun and away from it the map reaches.
    pub reach: f32,
    /// The map covers the view up to this distance along the camera's forward.
    pub until: f32,
}

pub const SHADOW_SIZE: u32 = 2048;
pub const CASCADE_REACH: f32 = 400.0;

impl Cascade {
    /// Where a world point lies in the map: x and y in -1..1, depth 0 (nearest the sun) to 1.
    pub fn place(&self, p: [f32; 3]) -> [f32; 3] {
        let d = sub(p, self.center);
        [dot(d, self.right) / self.radius, dot(d, self.up) / self.radius, (self.reach - dot(d, self.toward)) / (2.0 * self.reach)]
    }
    /// Rows of the matrix for `place`, with a last row of 0 0 0 1.
    pub fn matrix(&self) -> [[f32; 4]; 4] {
        let row = |a: [f32; 3], k: f32, add: f32| [a[0] * k, a[1] * k, a[2] * k, -dot(self.center, a) * k + add];
        [
            row(self.right, 1.0 / self.radius, 0.0),
            row(self.up, 1.0 / self.radius, 0.0),
            row(self.toward, -1.0 / (2.0 * self.reach), 0.5),
            [0.0, 0.0, 0.0, 1.0],
        ]
    }
}

/// Two maps: one for the near part of the view, one for the rest up to `far`.
pub fn cascades(cam: &Camera, env: &Env, split: f32, far: f32) -> [Cascade; 2] {
    let toward = env.sun_dir;
    let right = norm(cross([0.0, 0.0, 1.0], toward));
    let up = cross(toward, right);
    let make = |from: f32, until: f32| {
        // A ball around the slice of the view from `from` to `until`.
        let k = (1.0 + cam.tan_y * cam.tan_y * (1.0 + cam.aspect() * cam.aspect())).sqrt();
        let mid = (from + until) * 0.5;
        let corner = ((until - mid) * (until - mid) + (until * until) * (k * k - 1.0)).sqrt();
        let center = [cam.eye[0] + cam.fwd[0] * mid, cam.eye[1] + cam.fwd[1] * mid, cam.eye[2] + cam.fwd[2] * mid];
        Cascade { center, right, up, toward, radius: corner, reach: CASCADE_REACH, until }
    };
    [make(cam.near, split), make(split, far)]
}

pub fn lerp3(a: [f32; 3], b: [f32; 3], t: f32) -> [f32; 3] {
    [a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t, a[2] + (b[2] - a[2]) * t]
}
pub fn mul3(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    [a[0] * b[0], a[1] * b[1], a[2] * b[2]]
}
pub fn scale3(a: [f32; 3], k: f32) -> [f32; 3] {
    scale(a, k)
}
