//! Textures made by rule (ADR 0037), from whole numbers only, so they are
//! the same on every machine and no file is needed: the open-world study's
//! sixteen. Each is [`SIZE`] × [`SIZE`], repeats, and is a pattern in greys
//! that a shape's color tints. Alpha is 0 for a tinted surface; above 0 the
//! pixel keeps its own color (glass), and above 128 it shines at night (a lit
//! window). Both renderers sample the same bytes: the GPU loads them as they
//! are made here.

use std::sync::OnceLock;

/// The side of every texture, in texels.
pub const SIZE: usize = 512;

/// The metres one repeat covers, in the order of `schema::TEXTURES`.
pub const TILE_METRES: [f32; 16] = [1.0, 2.0, 4.0, 4.0, 4.0, 12.8, 2.0, 1.0, 2.0, 1.0, 4.0, 2.0, 2.0, 3.2, 1.0, 4.0];

/// How many surface textures there are (matches `schema::TEXTURES`).
pub const COUNT: usize = TILE_METRES.len();

/// Extra procedural layer index for the sky's cloud deck (ADR 0041, piece N4).
pub const CLOUDS: usize = COUNT;

/// Total texture layers in the GPU texture array (surface textures + clouds).
pub const ALL_COUNT: usize = COUNT + 1;

/// Levels of detail: 512 down to 1.
pub const LEVELS: usize = 10;

#[inline(never)]
pub(crate) fn hash(x: u32, y: u32, seed: u32) -> u32 {
    let mut h = x.wrapping_mul(0x9E37_79B1) ^ y.wrapping_mul(0x85EB_CA77) ^ seed.wrapping_mul(0xC2B2_AE3D);
    h ^= h >> 15;
    h = h.wrapping_mul(0x2C1B_3C6D);
    h ^= h >> 12;
    h = h.wrapping_mul(0x297A_2D39);
    h ^ (h >> 15)
}

/// Smooth noise, 0..=255, that repeats over the texture. `cell` is the size
/// of a lump in texels (a power of two).
#[inline(never)]
fn noise(x: usize, y: usize, cell: usize, seed: u32) -> u32 {
    let n = (SIZE / cell) as u32;
    let (cx, cy) = ((x / cell) as u32, (y / cell) as u32);
    let (fx, fy) = ((x % cell * 256 / cell) as u32, (y % cell * 256 / cell) as u32);
    // Smoothstep on 0..256.
    let s = |t: u32| t * t * (768 - 2 * t) / 65536;
    let (sx, sy) = (s(fx), s(fy));
    let v = |ix: u32, iy: u32| hash(ix % n, iy % n, seed) & 255;
    let top = v(cx, cy) * (256 - sx) + v(cx + 1, cy) * sx;
    let bot = v(cx, cy + 1) * (256 - sx) + v(cx + 1, cy + 1) * sx;
    (top * (256 - sy) + bot * sy) >> 16
}

/// Several sizes of lumps added up, 0..=255.
#[inline(never)]
fn cloud(x: usize, y: usize, seed: u32) -> u32 {
    (noise(x, y, 64, seed) * 4
        + noise(x, y, 16, seed + 1) * 2
        + noise(x, y, 4, seed + 2)
        + (hash(x as u32, y as u32, seed + 3) & 255))
        / 8
}

fn grey(v: u32) -> [u8; 4] {
    let v = v.min(255) as u8;
    [v, v, v, 0]
}

/// One texel of texture `kind` (its place in `schema::TEXTURES`).
#[inline(never)]
pub fn texel(kind: usize, x: usize, y: usize) -> [u8; 4] {
    let c = cloud(x, y, kind as u32 * 97);
    match kind {
        // brick
        1 => {
            let row = y / 16;
            let bx = (x + if row % 2 == 1 { 32 } else { 0 }) % SIZE;
            if y % 16 < 2 || bx % 64 < 2 {
                grey(150 + c / 6)
            } else {
                let tone = hash((bx / 64) as u32, row as u32, 11) % 56;
                grey(180 + tone + c / 12)
            }
        }
        // plaster
        2 => grey(205 + c / 6 + noise(x, y, 128, 5) / 12),
        // concrete
        3 => {
            let seam = x % 256 < 3 || y % 128 < 3;
            let stain = noise(x, y, 128, 9) / 8;
            grey(if seam { 150 } else { 195 + c / 7 - stain.min(20) + 10 })
        }
        // asphalt
        4 => grey(170 + (hash(x as u32, y as u32, 3) % 60) + noise(x, y, 64, 4) / 10),
        // windows: four bays by four floors; a bay is 128 texels (3.2 m), its window 60 by 76.
        5 => {
            let (bx, by) = (x % 128, y % 128);
            let (wx, wy) = (bx as i32 - 34, by as i32 - 30);
            let win = (0..60).contains(&wx) && (0..76).contains(&wy);
            let frame = (-4..64).contains(&wx) && (-4..80).contains(&wy);
            let sill = (-8..68).contains(&wx) && (-10..-4).contains(&wy);
            if win {
                let h = hash((x / 128) as u32, (y / 128) as u32, 21);
                let bar = (wx - 29).abs() < 2 || (wy - 44).abs() < 2;
                if bar {
                    [225, 225, 220, 0]
                } else if h % 5 < 2 {
                    // Lit at night: a warm room behind a curtain.
                    let warm = [[255, 214, 140], [255, 232, 180], [226, 236, 255]][(h >> 8) as usize % 3];
                    let k = 200 + c / 5;
                    [(warm[0] * k / 255) as u8, (warm[1] * k / 255) as u8, (warm[2] * k / 255) as u8, 255]
                } else {
                    let sky = 40 + (wy as u32 * 30 / 76) + c / 10;
                    [(sky * 3 / 5) as u8, (sky * 4 / 5) as u8, sky.min(255) as u8, 120]
                }
            } else if frame {
                [232, 232, 226, 0]
            } else if sill {
                grey(170)
            } else {
                grey(200 + c / 6)
            }
        }
        // tiles
        6 => {
            let row = y / 32;
            let tx = (x + if row % 2 == 1 { 32 } else { 0 }) % SIZE;
            let tone = hash((tx / 64) as u32, row as u32, 31) % 40;
            grey(if y % 32 < 5 {
                130
            } else if tx % 64 < 2 {
                150
            } else {
                185 + tone + (y % 32) as u32
            })
        }
        // bark
        7 => grey(140 + noise(x, y / 4, 16, 41) / 3 + (hash((x / 3) as u32, (y / 40) as u32, 42) % 30)),
        // leaves
        8 => {
            let blot = noise(x, y, 32, 51) + noise(x, y, 8, 52) / 2;
            grey(120 + blot / 3 + (hash(x as u32 / 2, y as u32 / 2, 53) % 40))
        }
        // metal
        9 => grey(225 + noise(x, y / 8, 8, 61) / 16 + c / 24),
        // grass
        10 => grey(150 + noise(x, y, 64, 71) / 4 + (hash(x as u32, y as u32, 72) % 50)),
        // pavers
        11 => {
            let seam = x % 128 < 3 || y % 128 < 3;
            let tone = hash((x / 128) as u32, (y / 128) as u32, 81) % 24;
            grey(if seam { 140 } else { 196 + tone + c / 10 })
        }
        // planks
        12 => {
            let grain = noise(x / 4, y, 8, 91 + (y / 64) as u32) / 6;
            grey(if y % 64 < 2 { 120 } else { 190 + grain + (hash(0, (y / 64) as u32, 92) % 24) })
        }
        // shopfront: one bay of a shop, a pane of glass in a frame, a plinth below, a fascia above.
        13 => {
            let (gx, gy) = (x as i32 - 48, y as i32 - 96);
            let glass = (0..416).contains(&gx) && (0..320).contains(&gy);
            let frame = (-10..426).contains(&gx) && (-10..330).contains(&gy);
            if glass {
                if (gx - 208).abs() < 4 {
                    [60, 60, 64, 0]
                } else {
                    let k = 170 + noise(x, y, 64, 95) / 4;
                    [(250 * k / 255) as u8, (228 * k / 255) as u8, (176 * k / 255) as u8, 230]
                }
            } else if frame {
                [60, 60, 64, 0]
            } else if y < 80 {
                grey(160 + c / 8)
            } else if y > 440 {
                grey(235)
            } else {
                grey(205 + c / 8)
            }
        }
        // stripes
        14 => grey(if (x / 64).is_multiple_of(2) { 250 } else { 150 }),
        // dirt
        15 => grey(150 + c / 3 + noise(x, y, 128, 99) / 8),
        // clouds (extra layer CLOUDS = 16, E9's procedural cloud deck at 1,500 m)
        CLOUDS => {
            let f = noise(x, y, SIZE / 4, 301) * 8
                + noise(x, y, SIZE / 8, 302) * 4
                + noise(x, y, SIZE / 32, 303) * 2
                + noise(x, y, SIZE / 128, 304);
            let d = ((f as i32 - 1800).max(0) * 255 / 1400).min(255) as u8;
            [d, d, d, d]
        }
        // plain
        _ => grey(255),
    }
}

/// A texture and its smaller copies down to one texel, each `w * w * 4`
/// bytes, `w` halving from [`SIZE`].
#[inline(never)]
pub fn generate(kind: usize) -> Vec<Vec<u8>> {
    let mut base = Vec::with_capacity(SIZE * SIZE * 4);
    for y in 0..SIZE {
        for x in 0..SIZE {
            base.extend(texel(kind, x, y));
        }
    }
    mips(base, SIZE)
}

/// Halve a square picture until it is one texel: the mean of four, rounded
/// half up.
#[inline(never)]
pub fn mips(base: Vec<u8>, size: usize) -> Vec<Vec<u8>> {
    let mut out = vec![base];
    let mut w = size;
    while w > 1 {
        let prev = out.last().expect("a level");
        let h = w / 2;
        let mut next = Vec::with_capacity(h * h * 4);
        for y in 0..h {
            for x in 0..h {
                for ch in 0..4 {
                    let at = |xx: usize, yy: usize| prev[(yy * w + xx) * 4 + ch] as u32;
                    let sum = at(2 * x, 2 * y) + at(2 * x + 1, 2 * y) + at(2 * x, 2 * y + 1) + at(2 * x + 1, 2 * y + 1);
                    next.push(((sum + 2) / 4) as u8);
                }
            }
        }
        out.push(next);
        w = h;
    }
    out
}

/// Texture `kind` (`0..ALL_COUNT`) and its levels, made once per program the
/// first time it is asked for.
pub fn levels(kind: usize) -> &'static [Vec<u8>] {
    static MADE: [OnceLock<Vec<Vec<u8>>>; ALL_COUNT] = [const { OnceLock::new() }; ALL_COUNT];
    let kind = kind.min(ALL_COUNT - 1);
    MADE[kind].get_or_init(|| generate(kind))
}

/// The base-2 logarithm from the float's own exponent and a parabola for the
/// rest: exact operations only, within 0.01.
pub fn log2(x: f32) -> f32 {
    let bits = x.to_bits();
    let e = ((bits >> 23) & 255) as i32 - 127;
    let m = f32::from_bits((bits & 0x007f_ffff) | 0x3f80_0000);
    e as f32 + (-0.344_845 * m + 2.024_658) * m - 1.674_873
}

fn fetch(level: &[u8], w: i64, x: i64, y: i64) -> [f32; 4] {
    let (x, y) = (x.rem_euclid(w), y.rem_euclid(w));
    let i = ((y * w + x) * 4) as usize;
    [level[i] as f32 / 255.0, level[i + 1] as f32 / 255.0, level[i + 2] as f32 / 255.0, level[i + 3] as f32 / 255.0]
}

fn bilinear(level: &[u8], n: usize, u: f32, v: f32) -> [f32; 4] {
    let w = (SIZE >> n).max(1) as f32;
    let (x, y) = (u * w - 0.5, v * w - 0.5);
    let (x0, y0) = (x.floor(), y.floor());
    let (fx, fy) = (x - x0, y - y0);
    let (xi, yi, wi) = (x0 as i64, y0 as i64, w as i64);
    let (a, b, c, d) = (
        fetch(level, wi, xi, yi),
        fetch(level, wi, xi + 1, yi),
        fetch(level, wi, xi, yi + 1),
        fetch(level, wi, xi + 1, yi + 1),
    );
    std::array::from_fn(|k| {
        let top = a[k] + (b[k] - a[k]) * fx;
        let bot = c[k] + (d[k] - c[k]) * fx;
        top + (bot - top) * fy
    })
}

/// Texture `kind` at (u, v) (one repeat is 0 to 1), between two levels of
/// detail chosen by how many texels one pixel covers (`rho2`, that number
/// squared). The GPU samples the same way, by hand.
pub fn sample(kind: usize, u: f32, v: f32, rho2: f32) -> [f32; 4] {
    sample_lod(kind, u, v, 0.5 * log2(rho2.max(1.0e-12)))
}

/// Texture `kind` at (u, v) at explicit mip `lod` (clamped to `0..LEVELS`).
pub fn sample_lod(kind: usize, u: f32, v: f32, lod: f32) -> [f32; 4] {
    let set = levels(kind);
    let lod = lod.clamp(0.0, (LEVELS - 1) as f32);
    let l0 = lod.floor();
    let f = lod - l0;
    let n = l0 as usize;
    let a = bilinear(&set[n], n, u, v);
    if f == 0.0 || n + 1 >= LEVELS {
        return a;
    }
    let b = bilinear(&set[n + 1], n + 1, u, v);
    std::array::from_fn(|k| a[k] + (b[k] - a[k]) * f)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn there_is_a_texture_for_every_name_and_each_has_its_levels() {
        assert_eq!(COUNT, rwgpuengine_data::schema::TEXTURES.len());
        assert_eq!(ALL_COUNT, COUNT + 1);
        let brick = generate(1);
        assert_eq!(brick.len(), LEVELS);
        assert_eq!(brick[0].len(), SIZE * SIZE * 4);
        assert_eq!(brick[LEVELS - 1].len(), 4);
        let cloud = generate(CLOUDS);
        assert_eq!(cloud.len(), LEVELS);
        assert_eq!(cloud[0].len(), SIZE * SIZE * 4);
    }

    #[test]
    fn textures_are_the_bytes_they_were_when_the_owner_chose_the_look() {
        // The study's textures, as hashes of every level (the rules here were
        // compared with the study's tex.rs texel by texel: all 16 the same).
        // A change to a rule changes the picture of every open world.
        let hashes: Vec<String> = [1, 5, 13]
            .iter()
            .map(|k| {
                let bytes: Vec<u8> = generate(*k).concat();
                format!("{:016x}", rwgpuengine_core::hash::fnv1a64(&bytes))
            })
            .collect();
        assert_eq!(hashes, ["7daf24a8cf6c7f60", "40d48e6781dfd750", "52909aa32ed221c0"], "brick, windows, shopfront");
        let cloud_bytes: Vec<u8> = generate(CLOUDS).concat();
        let cloud_hash = format!("{:016x}", rwgpuengine_core::hash::fnv1a64(&cloud_bytes));
        assert_eq!(cloud_hash, "898cd7702450ebe9", "procedural clouds layer");
    }

    #[test]
    fn the_logarithm_is_within_a_hundredth() {
        for k in 0..2000 {
            let x = 0.001 * 1.013_f32.powi(k);
            let exact = (x as f64).log2() as f32;
            assert!((log2(x) - exact).abs() < 0.01, "{x}: {} {exact}", log2(x));
        }
    }
}
