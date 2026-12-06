//! Photographed textures, from level 1 up (piece E9): which photograph fills which layer, and how
//! a layer is made from it with whole numbers only.
//!
//! Decoding the fetched JPEG files is `ow realism pack`'s work, done once: this module takes the
//! decoded pictures and makes a pack, the base level of every layer for color and for relief.
//! Every consumer of a pack (the GPU, the CPU reference, on any machine) then reads the same
//! texels; whether two JPEG decoders agree to the byte is not this module's question.
use crate::tex::{self, EXTRA, TEXTURES};

/// A decoded picture, RGBA, rows from the top.
pub struct Image {
    pub w: usize,
    pub h: usize,
    pub rgba: Vec<u8>,
}

/// What a photograph's color does in a layer.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Mode {
    /// The photograph's own color: a material's color only nudges it (brick, asphalt, roof tiles).
    Own,
    /// The photograph's pattern, brought to a neutral grey; a material's color tints it (paint).
    Tint,
}

pub struct Photo {
    pub layer: &'static str,
    /// The Poly Haven asset: https://polyhaven.com/a/{asset}.
    pub asset: &'static str,
    /// The metres one repeat of the photograph covers, as its page states.
    pub metres: f32,
    pub mode: Mode,
}

/// The photographs of level 1. A layer not named here, or in [`COMPOSITES`], stays as the rule
/// makes it (plain, metal, clouds).
pub const PHOTOS: [Photo; 13] = [
    Photo { layer: "brick", asset: "red_brick_03", metres: 1.0, mode: Mode::Own },
    Photo { layer: "plaster", asset: "plaster_grey_04", metres: 1.5, mode: Mode::Tint },
    Photo { layer: "concrete", asset: "concrete_wall_008", metres: 2.71, mode: Mode::Tint },
    Photo { layer: "asphalt", asset: "asphalt_02", metres: 3.0, mode: Mode::Own },
    Photo { layer: "tiles", asset: "clay_roof_tiles_02", metres: 2.5, mode: Mode::Tint },
    Photo { layer: "bark", asset: "bark_platanus", metres: 1.5, mode: Mode::Own },
    Photo { layer: "leaves", asset: "forest_leaves_02", metres: 3.0, mode: Mode::Tint },
    Photo { layer: "grass", asset: "leafy_grass", metres: 2.0, mode: Mode::Tint },
    Photo { layer: "pavers", asset: "concrete_pavement", metres: 1.8, mode: Mode::Own },
    Photo { layer: "planks", asset: "wood_planks", metres: 1.5, mode: Mode::Tint },
    Photo { layer: "dirt", asset: "brown_mud_leaves_01", metres: 1.3, mode: Mode::Own },
    Photo { layer: "slates", asset: "roof_slates_02", metres: 3.0, mode: Mode::Own },
    Photo { layer: "granite", asset: "granite_tile", metres: 2.3, mode: Mode::Own },
];

/// Layers made from a photograph and a rule together: the facade's windows, frames and glass
/// are the rule's, the wall between them is a photograph.
pub struct Composite {
    pub layer: &'static str,
    /// The wall's photograph and how many times it repeats across the layer.
    pub asset: &'static str,
    pub repeats: usize,
    pub mode: Mode,
    pub metres: f32,
}

pub const COMPOSITES: [Composite; 5] = [
    Composite { layer: "windows", asset: "plaster_grey_04", repeats: 8, mode: Mode::Tint, metres: 12.8 },
    Composite { layer: "windows_brick", asset: "red_brick_03", repeats: 13, mode: Mode::Own, metres: 12.8 },
    Composite { layer: "windows_tiles", asset: "rectangular_facade_tiles", repeats: 6, mode: Mode::Own, metres: 12.8 },
    // The shop's plinth is granite; its piers and fascia are plaster.
    Composite { layer: "shopfront", asset: "granite_tile", repeats: 1, mode: Mode::Tint, metres: 3.2 },
    // The awning's cloth: linen, four repeats a metre, under the rule's stripes.
    Composite { layer: "stripes", asset: "rough_linen", repeats: 4, mode: Mode::Tint, metres: 1.0 },
];

/// Every asset a pack needs, each with the maps it reads.
pub fn assets() -> Vec<&'static str> {
    let mut v: Vec<&str> = PHOTOS.iter().map(|p| p.asset).chain(COMPOSITES.iter().map(|c| c.asset)).collect();
    v.sort_unstable();
    v.dedup();
    v
}

/// The metres one repeat of a layer covers, from level 1 up.
pub fn tile(layer: usize) -> f32 {
    let name = tex::name(layer);
    if crate::level::get().rule_textures {
        return match name {
            "leafcard" => 1.0,
            "windows_brick" | "windows_tiles" => 12.8,
            "slates" => 2.0,
            "granite" => 4.0,
            "clouds" => 1.0,
            _ => TEXTURES[layer].1,
        };
    }
    if let Some(p) = PHOTOS.iter().find(|p| p.layer == name) {
        return p.metres;
    }
    if let Some(c) = COMPOSITES.iter().find(|c| c.layer == name) {
        return c.metres;
    }
    if layer < TEXTURES.len() { TEXTURES[layer].1 } else { 1.0 }
}

/// Whether a layer keeps its photograph's own color.
pub fn own(layer: usize) -> bool {
    if crate::level::get().rule_textures {
        return false;
    }
    let name = tex::name(layer);
    PHOTOS.iter().any(|p| p.layer == name && p.mode == Mode::Own) || COMPOSITES.iter().any(|c| c.layer == name && c.mode == Mode::Own)
}

/// A material's color on a layer that keeps its photograph's color: near white, with a quarter of
/// the color's hue left, so that two roofs of two colors still differ a little.
pub fn soften(color: [u8; 3]) -> [u8; 3] {
    let top = color.iter().copied().max().unwrap_or(1).max(1) as u32;
    color.map(|c| (191 + c as u32 * 64 / top).min(255) as u8)
}

/// The layer a material uses from level 1 up: grey roofs are slates, reddish walls are brick, and
/// offices are faced with tiles. The color picks are the rule's, so every building keeps its place.
pub fn layer_for(texture: &str, color: &str, office: bool) -> &'static str {
    match texture {
        "tiles" if matches!(color, "#5f646b") => "slates",
        "windows" if office => "windows_tiles",
        "windows" if matches!(color, "#c98f72" | "#b98068" | "#c9a48c") => "windows_brick",
        _ => leak(texture),
    }
}

fn leak(name: &str) -> &'static str {
    TEXTURES.iter().map(|t| t.0).chain(EXTRA).find(|n| *n == name).expect("a texture of the list")
}

/// The pack: the base level of every layer, for color and for relief, `size` x `size` each.
pub struct Pack {
    pub size: usize,
    /// RGBA as the rule's layers are: color, and alpha for glass (above 0) and lit windows (above 128).
    pub albedo: Vec<Vec<u8>>,
    /// R, G: the surface's slope along the texture's u and v (128 is flat; v points up the
    /// photograph); B: roughness; A: 255 where the layer has its own maps, 0 where the material decides.
    pub relief: Vec<Vec<u8>>,
}

/// A photograph's mip levels, halved with the mean of four, rounded half up.
struct Source {
    side: usize,
    levels: Vec<Vec<u8>>,
}

impl Source {
    /// A photograph that is not a square of a power of two (one is 1024 x 1026) loses its edges
    /// to the largest such square in its middle.
    fn new(img: &Image) -> Result<Source, String> {
        let side = 1usize << (usize::BITS - 1 - img.w.min(img.h).max(1).leading_zeros());
        if side < 64 || img.rgba.len() != img.w * img.h * 4 {
            return Err(format!("a photograph of {} x {} is too small or not RGBA", img.w, img.h));
        }
        let (x0, y0) = ((img.w - side) / 2, (img.h - side) / 2);
        let mut sq = Vec::with_capacity(side * side * 4);
        for y in 0..side {
            let at = ((y0 + y) * img.w + x0) * 4;
            sq.extend_from_slice(&img.rgba[at..at + side * 4]);
        }
        Ok(Source { side, levels: tex::mips(sq, side) })
    }
    /// The photograph repeated `repeats` times across a layer of `size`, turned so that its top
    /// is at the layer's highest row (a texture's v points up a wall). Whole numbers only: the
    /// level whose texels are no smaller than a pixel of the layer, then bilinear weights in 1/256.
    fn tiled(&self, size: usize, repeats: usize) -> Vec<u8> {
        let mut k = 0;
        while (self.side >> k) * repeats > size && (self.side >> k) > 1 {
            k += 1;
        }
        let w = self.side >> k;
        let src = &self.levels[k];
        let at = |x: usize, y: usize, c: usize| src[(y * w + x) * 4 + c] as i64;
        // Pixel x of the layer covers source position ((2x + 1) * w * repeats / (2 size) - 0.5).
        let pos = |x: usize| -> (usize, usize, i64) {
            let num = ((2 * x + 1) * w * repeats * 256 / (2 * size)) as i64 - 128;
            let i = num.div_euclid(256);
            let f = num.rem_euclid(256);
            (i.rem_euclid(w as i64) as usize, (i + 1).rem_euclid(w as i64) as usize, f)
        };
        let mut out = Vec::with_capacity(size * size * 4);
        for y in 0..size {
            let (y0, y1, fy) = pos(size - 1 - y);
            for x in 0..size {
                let (x0, x1, fx) = pos(x);
                for c in 0..4 {
                    let top = at(x0, y0, c) * (256 - fx) + at(x1, y0, c) * fx;
                    let bot = at(x0, y1, c) * (256 - fx) + at(x1, y1, c) * fx;
                    // y0 is the row above in the photograph, which is the row below in the layer.
                    out.push(((top * (256 - fy) + bot * fy + 32768) >> 16) as u8);
                }
            }
        }
        out
    }
}

/// Brings a layer's color to a neutral grey of mean 200, channel by channel, keeping its pattern.
fn neutral(rgba: &mut [u8]) {
    let mut sum = [0u64; 3];
    for p in rgba.chunks_exact(4) {
        for c in 0..3 {
            sum[c] += p[c] as u64;
        }
    }
    let n = (rgba.len() / 4) as u64;
    let mean = sum.map(|s| (s / n).max(1));
    for p in rgba.chunks_exact_mut(4) {
        for c in 0..3 {
            p[c] = (p[c] as u64 * 200 / mean[c]).min(255) as u8;
        }
    }
}

/// Which part of the rule's facade a pixel of the 512-pixel pattern is (see `tex::pixel`).
#[derive(PartialEq, Eq)]
enum Part {
    Wall,
    Paint,
    Glass,
}

fn window_part(x: usize, y: usize) -> Part {
    let (bx, by) = ((x % 128) as i32, (y % 128) as i32);
    let (wx, wy) = (bx - 34, by - 30);
    if (0..60).contains(&wx) && (0..76).contains(&wy) {
        let bar = (wx - 29).abs() < 2 || (wy - 44).abs() < 2;
        if bar { Part::Paint } else { Part::Glass }
    } else if ((-4..64).contains(&wx) && (-4..80).contains(&wy)) || ((-8..68).contains(&wx) && (-10..-4).contains(&wy)) {
        Part::Paint
    } else {
        Part::Wall
    }
}

fn shop_part(x: usize, y: usize) -> (Part, bool) {
    let (gx, gy) = (x as i32 - 48, y as i32 - 96);
    let glass = (0..416).contains(&gx) && (0..320).contains(&gy);
    let frame = (-10..426).contains(&gx) && (-10..330).contains(&gy);
    if glass {
        (if (gx - 208).abs() < 4 { Part::Paint } else { Part::Glass }, false)
    } else if frame {
        (Part::Paint, false)
    } else {
        (Part::Wall, y < 80)
    }
}

/// Level 4: leaves on a card, by rule and in whole numbers: 110 leaves (ellipses with a vein) at
/// places, sizes, angles and greens drawn from a hash, later ones over earlier ones; alpha 255 on a
/// leaf and 0 between them, which is what cuts the card out.
fn leaf_card(size: usize) -> Vec<u8> {
    // Sixteen directions, cosine and sine in 1/1024.
    const DIR: [(i64, i64); 16] = [
        (1024, 0), (946, 392), (724, 724), (392, 946), (0, 1024), (-392, 946), (-724, 724), (-946, 392),
        (-1024, 0), (-946, -392), (-724, -724), (-392, -946), (0, -1024), (392, -946), (724, -724), (946, -392),
    ];
    const GREEN: [[i64; 3]; 4] = [[92, 140, 62], [70, 118, 48], [112, 156, 70], [60, 100, 44]];
    let mut out = vec![0u8; size * size * 4];
    let k512 = |v: i64| v * size as i64 / 512;
    for n in 0..110u32 {
        let h = tex::hash(n, 7, 411) as i64;
        let len = k512(34 + h % 40);
        let wid = len * 9 / 20;
        let (cx, cy) = (k512(60 + (h >> 8) % 392), k512(60 + (h >> 17) % 392));
        let (c, s) = DIR[((h >> 26) % 16) as usize];
        let g = GREEN[((h >> 4) % 4) as usize];
        for y in (cy - len).max(0)..(cy + len).min(size as i64) {
            for x in (cx - len).max(0)..(cx + len).min(size as i64) {
                let (dx, dy) = (x - cx, y - cy);
                let u = (dx * c + dy * s) / 1024;
                let v = (-dx * s + dy * c) / 1024;
                if u * u * wid * wid + v * v * len * len > len * len * wid * wid {
                    continue;
                }
                // Lighter toward the tip, a darker vein down the middle.
                let lift = 100 + 30 * (u + len) / (2 * len).max(1);
                let vein = if v.abs() <= k512(1).max(1) { 80 } else { 100 };
                let i = (y as usize * size + x as usize) * 4;
                for ch in 0..3 {
                    out[i + ch] = (g[ch] * lift / 100 * vein / 100).min(255) as u8;
                }
                out[i + 3] = 255;
            }
        }
    }
    out
}

/// Clouds made by rule: soft lumps of several sizes that repeat across the layer; the value is
/// how thick the cloud is (0 is clear sky).
fn clouds(size: usize) -> Vec<u8> {
    let noise = |x: usize, y: usize, cell: usize, seed: u32| -> u32 {
        let n = (size / cell) as u32;
        let (cx, cy) = ((x / cell) as u32, (y / cell) as u32);
        let (fx, fy) = ((x % cell * 256 / cell) as u32, (y % cell * 256 / cell) as u32);
        let s = |t: u32| t * t * (768 - 2 * t) / 65536;
        let (sx, sy) = (s(fx), s(fy));
        let v = |ix: u32, iy: u32| tex::hash(ix % n, iy % n, seed) & 255;
        let top = v(cx, cy) * (256 - sx) + v(cx + 1, cy) * sx;
        let bot = v(cx, cy + 1) * (256 - sx) + v(cx + 1, cy + 1) * sx;
        (top * (256 - sy) + bot * sy) >> 16
    };
    let mut out = Vec::with_capacity(size * size * 4);
    for y in 0..size {
        for x in 0..size {
            let f = noise(x, y, size / 4, 301) * 8 + noise(x, y, size / 8, 302) * 4 + noise(x, y, size / 32, 303) * 2 + noise(x, y, size / 128, 304);
            // 0..3825; clear below a threshold, thick toward the top.
            let d = (f as i32 - 1800).max(0) * 255 / 1400;
            let d = d.min(255) as u8;
            out.extend([d, d, d, d]);
        }
    }
    out
}

/// The decoded photographs a pack reads, each decoded and halved once.
struct Sources<'a> {
    load: &'a dyn Fn(&str, &str) -> Result<Image, String>,
    list: Vec<(String, Source)>,
}

impl Sources<'_> {
    fn get(&mut self, asset: &str, map: &str) -> Result<&Source, String> {
        let key = format!("{asset}/{map}");
        let i = match self.list.iter().position(|(k, _)| *k == key) {
            Some(i) => i,
            None => {
                let s = Source::new(&(self.load)(asset, map)?).map_err(|e| format!("{key}: {e}"))?;
                self.list.push((key, s));
                self.list.len() - 1
            }
        };
        Ok(&self.list[i].1)
    }
    /// The color of a photograph across a layer; brought to grey for `Mode::Tint`; alpha 0.
    fn color(&mut self, asset: &str, size: usize, repeats: usize, mode: Mode) -> Result<Vec<u8>, String> {
        let mut a = self.get(asset, "diff")?.tiled(size, repeats);
        if mode == Mode::Tint {
            neutral(&mut a);
        }
        for px in a.chunks_exact_mut(4) {
            px[3] = 0;
        }
        Ok(a)
    }
    /// The relief of a photograph across a layer: its normal map's slopes and its roughness.
    fn relief(&mut self, asset: &str, size: usize, repeats: usize) -> Result<Vec<u8>, String> {
        let n = self.get(asset, "nor_gl")?.tiled(size, repeats);
        let r = self.get(asset, "rough")?.tiled(size, repeats);
        Ok(n.chunks_exact(4).zip(r.chunks_exact(4)).flat_map(|(n, r)| [n[0], n[1], r[0], 255]).collect())
    }
}

fn rough(v: u8) -> [u8; 4] {
    [128, 128, v, 255]
}

/// A lit room seen through a window at night, by rule: a warm or a cool light, brighter at the
/// top, curtains drawn a little at the sides. `x`, `y` are in the 512-pixel pattern; `(wx, wy)`
/// is the pixel's place in the window's glass (60 x 76).
fn lit_room(x: usize, y: usize, wx: i32, wy: i32) -> [u8; 4] {
    let h = tex::hash((x / 128) as u32, (y / 128) as u32, 21);
    let warm = [[255u32, 186, 104], [255, 214, 160], [214, 226, 255], [238, 160, 92]][(h >> 8) as usize % 4];
    let k = 140 + (h >> 12) % 116;
    // Brighter toward the ceiling (wy grows upward).
    let lift = 70 + wy as u32 * 30 / 76;
    let curtain = wx < 9 + (h >> 20) as i32 % 6 || wx > 50 - (h >> 24) as i32 % 6;
    let fold = if curtain && wx % 3 == 0 { 70 } else { 100 };
    let c = if curtain { 55 * fold / 100 } else { 100 };
    let px = warm.map(|v| (v * k / 255 * lift / 100 * c / 100).min(255) as u8);
    [px[0], px[1], px[2], 255]
}

/// A lit shop at night, by rule: shelves with goods on them, lights along the ceiling.
fn lit_shop(x: usize, gx: i32, gy: i32) -> [u8; 4] {
    if gy > 296 {
        return [255, 246, 226, 230];
    }
    let shelf = gy % 72;
    if shelf < 5 {
        return [70, 52, 40, 230];
    }
    let cell = tex::hash((gx / 18) as u32, (gy / 72) as u32, 97 + x as u32 / 512);
    if shelf < 40 && cell % 3 != 0 {
        let goods = [[214u8, 74, 58], [236, 206, 120], [80, 140, 196], [236, 236, 230], [96, 160, 98]][(cell >> 4) as usize % 5];
        return [goods[0], goods[1], goods[2], 230];
    }
    [228, 214, 186, 230]
}

/// Makes the pack from decoded pictures. `load(asset, map)` returns the picture of a map
/// ("diff", "nor_gl", "rough") of an asset.
pub fn build(size: usize, load: &dyn Fn(&str, &str) -> Result<Image, String>) -> Result<Pack, String> {
    assert!(size.is_power_of_two() && size >= 512, "a layer is a power of two of 512 or more on a side");
    let names: Vec<&str> = TEXTURES.iter().map(|t| t.0).chain(EXTRA).collect();
    let mut src = Sources { load, list: Vec::new() };
    let scale = |x: usize| x * 512 / size;
    let (mut albedo, mut relief) = (Vec::new(), Vec::new());
    for (layer, name) in names.iter().enumerate() {
        let (a, r) = if let Some(p) = PHOTOS.iter().find(|p| p.layer == *name) {
            (src.color(p.asset, size, 1, p.mode)?, src.relief(p.asset, size, 1)?)
        } else if let Some(c) = COMPOSITES.iter().find(|c| c.layer == *name) {
            let bg = src.color(c.asset, size, c.repeats, c.mode)?;
            let bg_relief = src.relief(c.asset, size, c.repeats)?;
            // The shop's piers and fascia: plaster, once across the bay.
            let (pier, pier_relief) = if c.layer == "shopfront" {
                (src.color("plaster_grey_04", size, 2, Mode::Tint)?, src.relief("plaster_grey_04", size, 2)?)
            } else {
                (Vec::new(), Vec::new())
            };
            let (mut a, mut r) = (vec![0u8; size * size * 4], vec![0u8; size * size * 4]);
            for y in 0..size {
                for x in 0..size {
                    let i = (y * size + x) * 4;
                    let (x5, y5) = (scale(x), scale(y));
                    let wall = |k: u32, bg: &[u8], rel: &[u8]| -> ([u8; 4], [u8; 4]) {
                        let px = [0, 1, 2].map(|c| (bg[i + c] as u32 * k / 200).min(255) as u8);
                        ([px[0], px[1], px[2], 0], [rel[i], rel[i + 1], rel[i + 2], 255])
                    };
                    let (out, rel) = match c.layer {
                        "stripes" => wall(if (x5 / 64) % 2 == 0 { 250 } else { 150 }, &bg, &bg_relief),
                        "shopfront" => match shop_part(x5, y5) {
                            (Part::Glass, _) => (lit_shop(x5, x5 as i32 - 48, y5 as i32 - 96), rough(20)),
                            (Part::Paint, _) => (tex::pixel(13, x5, y5), rough(110)),
                            (Part::Wall, true) => wall(200, &bg, &bg_relief),
                            (Part::Wall, false) => wall(if y5 > 440 { 235 } else { 205 }, &pier, &pier_relief),
                        },
                        // A facade: the rule's windows, frames and sills on a photographed wall.
                        _ => match window_part(x5, y5) {
                            Part::Glass => {
                                let rule = tex::pixel(5, x5, y5);
                                let (wx, wy) = ((x5 % 128) as i32 - 34, (y5 % 128) as i32 - 30);
                                (if rule[3] == 255 { lit_room(x5, y5, wx, wy) } else { rule }, rough(20))
                            }
                            Part::Paint => (tex::pixel(5, x5, y5), rough(120)),
                            Part::Wall => wall(200, &bg, &bg_relief),
                        },
                    };
                    a[i..i + 4].copy_from_slice(&out);
                    r[i..i + 4].copy_from_slice(&rel);
                }
            }
            (a, r)
        } else if *name == "clouds" {
            (clouds(size), vec![0u8; size * size * 4])
        } else {
            // A pattern made by rule, as at level 0, each of its pixels made two by two.
            let mut a = Vec::with_capacity(size * size * 4);
            for y in 0..size {
                for x in 0..size {
                    a.extend(tex::pixel(layer, scale(x), scale(y)));
                }
            }
            (a, (0..size * size).flat_map(|_| [128u8, 128, 0, 0]).collect())
        };
        albedo.push(a);
        relief.push(r);
    }
    Ok(Pack { size, albedo, relief })
}

/// The pack with every layer made by rule (`SPIKE_TEXTURES=rule`): the patterns of level 0 drawn
/// at `size`, the facades' brick and tiles from the brick and concrete patterns, the lit rooms
/// and shops of the photographed pack, and no relief (the materials' roughness).
pub fn build_rule(size: usize) -> Pack {
    let four = crate::level::get().n >= 4;
    let names: Vec<&str> = TEXTURES.iter().map(|t| t.0).chain(EXTRA).chain(tex::EXTRA4.iter().copied().filter(|_| four)).collect();
    let scale = |x: usize| x * 512 / size;
    let (mut albedo, mut relief) = (Vec::new(), Vec::new());
    for (layer, name) in names.iter().enumerate() {
        let mut a = Vec::with_capacity(size * size * 4);
        for y in 0..size {
            for x in 0..size {
                let (x5, y5) = (scale(x), scale(y));
                let px = match *name {
                    "windows" | "windows_brick" | "windows_tiles" => match window_part(x5, y5) {
                        Part::Glass => {
                            let rule = tex::pixel(5, x5, y5);
                            if rule[3] == 255 { lit_room(x5, y5, (x5 % 128) as i32 - 34, (y5 % 128) as i32 - 30) } else { rule }
                        }
                        Part::Paint => tex::pixel(5, x5, y5),
                        // The wall: plaster, brick six times across, concrete four times.
                        Part::Wall => match *name {
                            "windows_brick" => tex::pixel(1, x5 * 6 % 512, y5 * 6 % 512),
                            "windows_tiles" => tex::pixel(3, x5 * 4 % 512, y5 * 4 % 512),
                            _ => tex::pixel(5, x5, y5),
                        },
                    },
                    "shopfront" => match shop_part(x5, y5) {
                        (Part::Glass, _) => lit_shop(x5, x5 as i32 - 48, y5 as i32 - 96),
                        _ => tex::pixel(13, x5, y5),
                    },
                    "slates" => tex::pixel(6, x5, y5),
                    "granite" => tex::pixel(3, x5, y5),
                    _ => [0; 4],
                };
                a.extend(px);
            }
        }
        if *name == "clouds" {
            a = clouds(size);
        } else if *name == "leafcard" {
            a = leaf_card(size);
        } else if a.iter().all(|&v| v == 0) {
            a.clear();
            for y in 0..size {
                for x in 0..size {
                    a.extend(tex::pixel(layer, scale(x), scale(y)));
                }
            }
        }
        albedo.push(a);
        relief.push((0..size * size).flat_map(|_| [128u8, 128, 0, 0]).collect());
    }
    Pack { size, albedo, relief }
}

const MAGIC: &[u8; 8] = b"OWPACK1\n";

impl Pack {
    /// The pack as bytes: a header, then each layer's color and relief.
    pub fn to_bytes(&self) -> Vec<u8> {
        let mut out = Vec::with_capacity(16 + self.albedo.len() * self.size * self.size * 8);
        out.extend(MAGIC);
        out.extend((self.size as u32).to_le_bytes());
        out.extend((self.albedo.len() as u32).to_le_bytes());
        for (a, r) in self.albedo.iter().zip(&self.relief) {
            out.extend(a);
            out.extend(r);
        }
        out
    }
    pub fn from_bytes(b: &[u8]) -> Result<Pack, String> {
        if b.len() < 16 || &b[..8] != MAGIC {
            return Err("not a texture pack (make one with `ow realism pack`)".into());
        }
        let size = u32::from_le_bytes([b[8], b[9], b[10], b[11]]) as usize;
        let n = u32::from_le_bytes([b[12], b[13], b[14], b[15]]) as usize;
        let one = size * size * 4;
        if b.len() != 16 + n * one * 2 {
            return Err(format!("a pack of {n} layers of {size} should be {} bytes; this one is {}", 16 + n * one * 2, b.len()));
        }
        let (mut albedo, mut relief) = (Vec::new(), Vec::new());
        for k in 0..n {
            let at = 16 + k * one * 2;
            albedo.push(b[at..at + one].to_vec());
            relief.push(b[at + one..at + 2 * one].to_vec());
        }
        Ok(Pack { size, albedo, relief })
    }
    /// Reads `textures.pack` from the level's folder of fetched files.
    pub fn from_level() -> Result<Pack, String> {
        let level = crate::level::get();
        if level.rule_textures && level.assets.is_none() {
            // Made by rule in the process: no file at all (level 4's default).
            return Ok(build_rule(512));
        }
        let dir = level.assets.clone().ok_or("levels 1 to 3 need SPIKE_ASSETS, the folder `realism/fetch.sh` filled")?;
        let path = format!("{dir}/textures.pack");
        let b = std::fs::read(&path).map_err(|e| format!("cannot read {path}: {e} (make it with `ow realism pack {dir}`)"))?;
        Pack::from_bytes(&b)
    }
}
