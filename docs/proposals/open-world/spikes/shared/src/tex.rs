//! Textures made by rule, from whole numbers only, so they are the same on every machine and no
//! file is needed. Each is `SIZE` × `SIZE`, repeats, and is a pattern in greys that a shape's
//! color tints. Alpha is 0 for a tinted surface; above 0 the pixel keeps its own color (glass),
//! and above 128 it shines at night (a lit window).
pub const SIZE: usize = 512;

/// Name, and the metres one repeat covers.
pub const TEXTURES: [(&str, f32); 16] = [
    ("plain", 1.0),
    ("brick", 2.0),
    ("plaster", 4.0),
    ("concrete", 4.0),
    ("asphalt", 4.0),
    ("windows", 12.8),
    ("tiles", 2.0),
    ("bark", 1.0),
    ("leaves", 2.0),
    ("metal", 1.0),
    ("grass", 4.0),
    ("pavers", 2.0),
    ("planks", 2.0),
    ("shopfront", 3.2),
    ("stripes", 1.0),
    ("dirt", 4.0),
];

/// Layers that exist from level 1 up (piece E9), after the sixteen above: facades of brick and
/// of tiles with the same windows, slates for grey roofs, granite for kerbs, sills and steps, and
/// the clouds the sky of level 2 draws. Level 0 has none of them.
pub const EXTRA: [&str; 5] = ["windows_brick", "windows_tiles", "slates", "granite", "clouds"];

/// Level 4's layers (piece E10), after [`EXTRA`]: leaves on a card, cut out where their alpha is
/// under a half.
pub const EXTRA4: [&str; 1] = ["leafcard"];
pub const LEAFCARD: usize = TEXTURES.len() + EXTRA.len();
/// The metres a leaf card is across.
pub const CARD: f32 = 1.4;

/// The layer of a texture's name. Names of [`EXTRA`] resolve from level 1 up only, of [`EXTRA4`]
/// at level 4.
pub fn index(name: &str) -> Option<usize> {
    TEXTURES.iter().position(|(n, _)| *n == name).or_else(|| {
        let level = crate::level::get();
        let extra = if level.photos() { EXTRA.iter().position(|n| *n == name).map(|k| TEXTURES.len() + k) } else { None };
        extra.or_else(|| if level.n >= 4 { EXTRA4.iter().position(|n| *n == name).map(|k| LEAFCARD + k) } else { None })
    })
}

/// A layer's name.
pub fn name(layer: usize) -> &'static str {
    if layer < TEXTURES.len() {
        TEXTURES[layer].0
    } else if layer < LEAFCARD {
        EXTRA[layer - TEXTURES.len()]
    } else {
        EXTRA4[layer - LEAFCARD]
    }
}

/// The metres one repeat of a layer covers: the pattern's at level 0, the photograph's from
/// level 1 up.
pub fn tile(layer: usize) -> f32 {
    if crate::level::get().photos() {
        crate::photo::tile(layer)
    } else {
        TEXTURES[layer].1
    }
}

pub(crate) fn hash(x: u32, y: u32, seed: u32) -> u32 {
    let mut h = x.wrapping_mul(0x9E37_79B1) ^ y.wrapping_mul(0x85EB_CA77) ^ seed.wrapping_mul(0xC2B2_AE3D);
    h ^= h >> 15;
    h = h.wrapping_mul(0x2C1B_3C6D);
    h ^= h >> 12;
    h = h.wrapping_mul(0x297A_2D39);
    h ^ (h >> 15)
}

/// Smooth noise, 0..=255, that repeats over the texture. `cell` is the size of a lump in pixels
/// (a power of two).
pub(crate) fn noise(x: usize, y: usize, cell: usize, seed: u32) -> u32 {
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
fn cloud(x: usize, y: usize, seed: u32) -> u32 {
    (noise(x, y, 64, seed) * 4 + noise(x, y, 16, seed + 1) * 2 + noise(x, y, 4, seed + 2) + (hash(x as u32, y as u32, seed + 3) & 255)) / 8
}

fn grey(v: u32) -> [u8; 4] {
    let v = v.min(255) as u8;
    [v, v, v, 0]
}

/// One pixel of texture `kind`.
pub(crate) fn pixel(kind: usize, x: usize, y: usize) -> [u8; 4] {
    let c = cloud(x, y, kind as u32 * 97);
    match TEXTURES[kind].0 {
        "brick" => {
            let row = y / 16;
            let bx = (x + if row % 2 == 1 { 32 } else { 0 }) % SIZE;
            let mortar = y % 16 < 2 || bx % 64 < 2;
            if mortar {
                grey(150 + c / 6)
            } else {
                let tone = hash((bx / 64) as u32, row as u32, 11) % 56;
                grey(180 + tone + c / 12)
            }
        }
        "plaster" => grey(205 + c / 6 + noise(x, y, 128, 5) / 12),
        "concrete" => {
            let seam = x % 256 < 3 || y % 128 < 3;
            let stain = noise(x, y, 128, 9) / 8;
            grey(if seam { 150 } else { 195 + c / 7 - stain.min(20) + 10 })
        }
        "asphalt" => grey(170 + (hash(x as u32, y as u32, 3) % 60) + noise(x, y, 64, 4) / 10),
        "windows" => {
            // Four bays by four floors; a bay is 128 pixels (3.2 m). The window is 60 by 76.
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
        "tiles" => {
            let row = y / 32;
            let tx = (x + if row % 2 == 1 { 32 } else { 0 }) % SIZE;
            let lip = y % 32 < 5;
            let gap = tx % 64 < 2;
            let tone = hash((tx / 64) as u32, row as u32, 31) % 40;
            grey(if lip { 130 } else if gap { 150 } else { 185 + tone + (y % 32) as u32 })
        }
        "bark" => grey(140 + noise(x, y / 4, 16, 41) / 3 + (hash((x / 3) as u32, (y / 40) as u32, 42) % 30)),
        "leaves" => {
            let blot = noise(x, y, 32, 51) + noise(x, y, 8, 52) / 2;
            grey(120 + blot / 3 + (hash(x as u32 / 2, y as u32 / 2, 53) % 40))
        }
        "metal" => grey(225 + noise(x, y / 8, 8, 61) / 16 + c / 24),
        "grass" => grey(150 + noise(x, y, 64, 71) / 4 + (hash(x as u32, y as u32, 72) % 50)),
        "pavers" => {
            let seam = x % 128 < 3 || y % 128 < 3;
            let tone = hash((x / 128) as u32, (y / 128) as u32, 81) % 24;
            grey(if seam { 140 } else { 196 + tone + c / 10 })
        }
        "planks" => {
            let seam = y % 64 < 2;
            let grain = noise(x / 4, y, 8, 91 + (y / 64) as u32) / 6;
            grey(if seam { 120 } else { 190 + grain + (hash(0, (y / 64) as u32, 92) % 24) })
        }
        "shopfront" => {
            // One bay of a shop: a pane of glass in a frame, a plinth below, a fascia above.
            let (gx, gy) = (x as i32 - 48, y as i32 - 96);
            let glass = (0..416).contains(&gx) && (0..320).contains(&gy);
            let frame = (-10..426).contains(&gx) && (-10..330).contains(&gy);
            if glass {
                let post = (gx - 208).abs() < 4;
                if post {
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
        "stripes" => grey(if (x / 64) % 2 == 0 { 250 } else { 150 }),
        "dirt" => grey(150 + c / 3 + noise(x, y, 128, 99) / 8),
        _ => grey(255),
    }
}

/// The texture and its smaller copies down to one pixel, each `width * width * 4` bytes.
pub fn generate(kind: usize) -> Vec<Vec<u8>> {
    let mut base = Vec::with_capacity(SIZE * SIZE * 4);
    for y in 0..SIZE {
        for x in 0..SIZE {
            base.extend(pixel(kind, x, y));
        }
    }
    mips(base, SIZE)
}

/// Halves a square picture until it is one pixel: the mean of four, rounded half up.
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
                    next.push(((at(2 * x, 2 * y) + at(2 * x + 1, 2 * y) + at(2 * x, 2 * y + 1) + at(2 * x + 1, 2 * y + 1) + 2) / 4) as u8);
                }
            }
        }
        out.push(next);
        w = h;
    }
    out
}
