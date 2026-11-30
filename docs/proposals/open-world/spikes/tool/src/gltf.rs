//! A small reader for glTF 2.0 (`.glb`, or `.gltf` with its files beside it): triangles with
//! positions, normals, texture coordinates and a base color texture. No animation, no skins, no
//! compressed meshes: what it leaves out it counts, so the report can say so.
use ow_shared::mesh::{Mesh, Vertex, cross, norm, sub};
use ow_shared::modeltext::Material;
use ow_shared::tex;
use rwgpuengine_core::json::Json;
use std::path::Path;

#[derive(Default, Debug)]
pub struct Stats {
    pub file_bytes: u64,
    pub side_files: Vec<(String, u64)>,
    pub nodes: usize,
    pub primitives: usize,
    pub skins: usize,
    pub animations: usize,
    /// Width, height, kind, bytes as stored.
    pub images: Vec<(u32, u32, String, usize)>,
    pub notes: Vec<String>,
}

pub struct Imported {
    pub mesh: Mesh,
    pub materials: Vec<Material>,
    /// Each image as a texture layer with its smaller copies. A material's `texture` is
    /// `tex::TEXTURES.len() + n` for image `n`.
    pub layers: Vec<Vec<Vec<u8>>>,
    pub stats: Stats,
}

type M4 = [[f64; 4]; 4];
const ID: M4 = [[1.0, 0.0, 0.0, 0.0], [0.0, 1.0, 0.0, 0.0], [0.0, 0.0, 1.0, 0.0], [0.0, 0.0, 0.0, 1.0]];

fn mul(a: &M4, b: &M4) -> M4 {
    let mut r = [[0.0; 4]; 4];
    for i in 0..4 {
        for j in 0..4 {
            r[i][j] = (0..4).map(|k| a[i][k] * b[k][j]).sum();
        }
    }
    r
}

fn floats(j: Option<&Json>) -> Vec<f64> {
    j.and_then(Json::as_array).map(|a| a.iter().filter_map(Json::as_f64).collect()).unwrap_or_default()
}

fn local(node: &Json) -> M4 {
    let m = floats(node.get("matrix"));
    if m.len() == 16 {
        // Stored by columns.
        let mut r = ID;
        for (i, row) in r.iter_mut().enumerate() {
            for (j, v) in row.iter_mut().enumerate() {
                *v = m[j * 4 + i];
            }
        }
        return r;
    }
    let t = floats(node.get("translation"));
    let q = floats(node.get("rotation"));
    let s = floats(node.get("scale"));
    let (t, s) = (if t.len() == 3 { [t[0], t[1], t[2]] } else { [0.0; 3] }, if s.len() == 3 { [s[0], s[1], s[2]] } else { [1.0; 3] });
    let (x, y, z, w) = if q.len() == 4 { (q[0], q[1], q[2], q[3]) } else { (0.0, 0.0, 0.0, 1.0) };
    let rot = [
        [1.0 - 2.0 * (y * y + z * z), 2.0 * (x * y - z * w), 2.0 * (x * z + y * w)],
        [2.0 * (x * y + z * w), 1.0 - 2.0 * (x * x + z * z), 2.0 * (y * z - x * w)],
        [2.0 * (x * z - y * w), 2.0 * (y * z + x * w), 1.0 - 2.0 * (x * x + y * y)],
    ];
    let mut r = ID;
    for i in 0..3 {
        for j in 0..3 {
            r[i][j] = rot[i][j] * s[j];
        }
        r[i][3] = t[i];
    }
    r
}

struct Doc<'a> {
    json: &'a Json,
    buffers: Vec<Vec<u8>>,
}

impl Doc<'_> {
    fn list(&self, key: &str) -> &[Json] {
        self.json.get(key).and_then(Json::as_array).unwrap_or(&[])
    }
    fn view(&self, index: usize) -> Result<&[u8], String> {
        let v = self.list("bufferViews").get(index).ok_or("a buffer view is missing")?;
        let buf = self.buffers.get(v.get("buffer").and_then(Json::as_i64).unwrap_or(0) as usize).ok_or("a buffer is missing")?;
        let off = v.get("byteOffset").and_then(Json::as_i64).unwrap_or(0) as usize;
        let len = v.get("byteLength").and_then(Json::as_i64).unwrap_or(0) as usize;
        buf.get(off..off + len).ok_or_else(|| "a buffer view reaches past its buffer".to_string())
    }
    /// An accessor's numbers, `width` to an element.
    fn accessor(&self, index: usize, width: usize) -> Result<Vec<f64>, String> {
        let a = self.list("accessors").get(index).ok_or("an accessor is missing")?;
        if a.get("sparse").is_some() {
            return Err("sparse accessors are not read".into());
        }
        let comps = match a.get("type").and_then(Json::as_str).unwrap_or("") {
            "SCALAR" => 1,
            "VEC2" => 2,
            "VEC3" => 3,
            "VEC4" => 4,
            t => return Err(format!("accessor type {t} is not read")),
        };
        if comps < width {
            return Err("an accessor has fewer numbers per element than asked for".into());
        }
        let count = a.get("count").and_then(Json::as_i64).unwrap_or(0) as usize;
        let kind = a.get("componentType").and_then(Json::as_i64).unwrap_or(0);
        let size = match kind {
            5120 | 5121 => 1,
            5122 | 5123 => 2,
            5125 | 5126 => 4,
            k => return Err(format!("component type {k} is not read")),
        };
        let normalized = a.get("normalized").and_then(Json::as_bool).unwrap_or(false);
        let view_index = a.get("bufferView").and_then(Json::as_i64).ok_or("an accessor has no buffer view")? as usize;
        let view = self.view(view_index)?;
        let stride = self.list("bufferViews")[view_index].get("byteStride").and_then(Json::as_i64).map_or(size * comps, |s| s as usize);
        let base = a.get("byteOffset").and_then(Json::as_i64).unwrap_or(0) as usize;
        let mut out = Vec::with_capacity(count * width);
        for e in 0..count {
            for c in 0..width {
                let at = base + e * stride + c * size;
                let b = view.get(at..at + size).ok_or("an accessor reaches past its buffer view")?;
                out.push(match kind {
                    5120 => { let v = b[0] as i8 as f64; if normalized { (v / 127.0).max(-1.0) } else { v } }
                    5121 => { let v = b[0] as f64; if normalized { v / 255.0 } else { v } }
                    5122 => { let v = i16::from_le_bytes([b[0], b[1]]) as f64; if normalized { (v / 32767.0).max(-1.0) } else { v } }
                    5123 => { let v = u16::from_le_bytes([b[0], b[1]]) as f64; if normalized { v / 65535.0 } else { v } }
                    5125 => u32::from_le_bytes([b[0], b[1], b[2], b[3]]) as f64,
                    _ => f32::from_le_bytes([b[0], b[1], b[2], b[3]]) as f64,
                });
            }
        }
        Ok(out)
    }
}

pub fn load(path: &Path) -> Result<Imported, String> {
    let bytes = std::fs::read(path).map_err(|e| format!("cannot read {}: {e}", path.display()))?;
    let dir = path.parent().unwrap_or(Path::new("."));
    let mut stats = Stats { file_bytes: bytes.len() as u64, ..Stats::default() };
    let (text, mut buffers) = if bytes.starts_with(b"glTF") {
        let mut at = 12;
        let (mut text, mut bin) = (String::new(), Vec::new());
        while at + 8 <= bytes.len() {
            let len = u32::from_le_bytes([bytes[at], bytes[at + 1], bytes[at + 2], bytes[at + 3]]) as usize;
            let chunk = bytes.get(at + 8..at + 8 + len).ok_or("the file ends inside a chunk")?;
            match &bytes[at + 4..at + 8] {
                b"JSON" => text = String::from_utf8_lossy(chunk).into_owned(),
                b"BIN\0" => bin = chunk.to_vec(),
                _ => {}
            }
            at += 8 + len;
        }
        (text, vec![bin])
    } else {
        (String::from_utf8_lossy(&bytes).into_owned(), Vec::new())
    };
    let json = Json::parse(&text).map_err(|e| format!("the glTF's JSON does not parse: {e}"))?;
    let side = |uri: &str, stats: &mut Stats| -> Result<Vec<u8>, String> {
        if uri.starts_with("data:") {
            return Err("data: addresses inside the file are not read".into());
        }
        let p = dir.join(uri.replace("%20", " "));
        let b = std::fs::read(&p).map_err(|e| format!("cannot read {}: {e}", p.display()))?;
        stats.side_files.push((uri.to_string(), b.len() as u64));
        Ok(b)
    };
    for (i, b) in json.get("buffers").and_then(Json::as_array).unwrap_or(&[]).iter().enumerate() {
        if let Some(uri) = b.get("uri").and_then(Json::as_str) {
            let data = side(uri, &mut stats)?;
            if i < buffers.len() { buffers[i] = data } else { buffers.push(data) }
        }
    }
    for e in json.get("extensionsRequired").and_then(Json::as_array).unwrap_or(&[]) {
        let name = e.as_str().unwrap_or("");
        if name.contains("draco") || name.contains("meshopt") {
            return Err(format!("the file needs {name}, which is not read"));
        }
        stats.notes.push(format!("the file asks for {name}; it is ignored"));
    }
    let doc = Doc { json: &json, buffers };
    stats.nodes = doc.list("nodes").len();
    stats.skins = doc.list("skins").len();
    stats.animations = doc.list("animations").len();

    // Images, each as one texture layer.
    let mut layers = Vec::new();
    let mut layer_of_image = Vec::new();
    for img in doc.list("images") {
        let data = match (img.get("bufferView").and_then(Json::as_i64), img.get("uri").and_then(Json::as_str)) {
            (Some(v), _) => doc.view(v as usize)?.to_vec(),
            (None, Some(uri)) => match side(uri, &mut stats) {
                Ok(d) => d,
                Err(e) => { stats.notes.push(e); Vec::new() }
            },
            _ => Vec::new(),
        };
        match crate::img::decode(&data) {
            Ok((w, h, rgba, kind)) => {
                stats.images.push((w, h, kind.to_string(), data.len()));
                let mut square = crate::img::resize(&rgba, w as usize, h as usize, tex::SIZE);
                for px in square.chunks_exact_mut(4) {
                    px[3] = 0;
                }
                layer_of_image.push(Some(layers.len()));
                layers.push(tex::mips(square, tex::SIZE));
            }
            Err(e) => {
                stats.notes.push(format!("an image is not read: {e}"));
                layer_of_image.push(None);
            }
        }
    }
    let mut materials = Vec::new();
    for m in doc.list("materials") {
        let pbr = m.get("pbrMetallicRoughness");
        let f = floats(pbr.and_then(|p| p.get("baseColorFactor")));
        let byte = |k: usize| ((f.get(k).copied().unwrap_or(1.0).clamp(0.0, 1.0).sqrt() * 255.0) + 0.5) as u8;
        let image = pbr
            .and_then(|p| p.get("baseColorTexture"))
            .and_then(|t| t.get("index"))
            .and_then(Json::as_i64)
            .and_then(|t| doc.list("textures").get(t as usize))
            .and_then(|t| t.get("source"))
            .and_then(Json::as_i64)
            .and_then(|s| layer_of_image.get(s as usize).copied().flatten());
        let rough = pbr.and_then(|p| p.get("roughnessFactor")).and_then(Json::as_f64).unwrap_or(1.0) as f32;
        let e = floats(m.get("emissiveFactor"));
        let glow = if e.len() == 3 { (e[0] + e[1] + e[2]) as f32 * 2.0 } else { 0.0 };
        materials.push(Material { color: [byte(0), byte(1), byte(2)], texture: image.map_or(0, |i| (tex::TEXTURES.len() + i) as u32), rough: rough.clamp(0.0, 1.0), glow });
    }
    let fallback = materials.len() as u32;
    let mut used_fallback = false;

    let mut mesh = Mesh::default();
    let scene = doc.json.get("scene").and_then(Json::as_i64).unwrap_or(0) as usize;
    let roots: Vec<usize> = match doc.list("scenes").get(scene).and_then(|s| s.get("nodes")).and_then(Json::as_array) {
        Some(r) => r.iter().filter_map(|n| n.as_i64().map(|n| n as usize)).collect(),
        None => (0..stats.nodes).collect(),
    };
    let mut stack: Vec<(usize, M4)> = roots.into_iter().map(|n| (n, ID)).collect();
    let mut visited = 0;
    while let Some((n, parent)) = stack.pop() {
        visited += 1;
        if visited > 100_000 {
            return Err("the node tree does not end".into());
        }
        let Some(node) = doc.list("nodes").get(n) else { continue };
        let world = mul(&parent, &local(node));
        for c in node.get("children").and_then(Json::as_array).unwrap_or(&[]) {
            if let Some(c) = c.as_i64() {
                stack.push((c as usize, world));
            }
        }
        let Some(mi) = node.get("mesh").and_then(Json::as_i64) else { continue };
        let Some(m) = doc.list("meshes").get(mi as usize) else { continue };
        for prim in m.get("primitives").and_then(Json::as_array).unwrap_or(&[]) {
            if prim.get("mode").and_then(Json::as_i64).unwrap_or(4) != 4 {
                stats.notes.push("a primitive that is not triangles is left out".into());
                continue;
            }
            if prim.get("extensions").is_some_and(|e| e.get("KHR_draco_mesh_compression").is_some()) {
                return Err("the mesh is Draco-compressed, which is not read".into());
            }
            let attr = |name: &str| prim.get("attributes").and_then(|a| a.get(name)).and_then(Json::as_i64).map(|i| i as usize);
            let Some(pi) = attr("POSITION") else { continue };
            stats.primitives += 1;
            let pos = doc.accessor(pi, 3)?;
            let nrm = match attr("NORMAL") { Some(i) => doc.accessor(i, 3)?, None => Vec::new() };
            let uv = match attr("TEXCOORD_0") { Some(i) => doc.accessor(i, 2)?, None => Vec::new() };
            let idx: Vec<u32> = match prim.get("indices").and_then(Json::as_i64) {
                Some(i) => doc.accessor(i as usize, 1)?.into_iter().map(|v| v as u32).collect(),
                None => (0..(pos.len() / 3) as u32).collect(),
            };
            let mat = match prim.get("material").and_then(Json::as_i64) {
                Some(m) => m as u32,
                None => { used_fallback = true; fallback }
            };
            let base = mesh.v.len() as u32;
            // glTF: y up, the front toward +z. Here: z up, the front toward +x.
            let turn = |v: [f64; 3]| [v[2] as f32, v[0] as f32, v[1] as f32];
            for k in 0..pos.len() / 3 {
                let p = [pos[k * 3], pos[k * 3 + 1], pos[k * 3 + 2]];
                let wp = [0, 1, 2].map(|i| world[i][0] * p[0] + world[i][1] * p[1] + world[i][2] * p[2] + world[i][3]);
                let n = if nrm.len() >= (k + 1) * 3 {
                    let n = [nrm[k * 3], nrm[k * 3 + 1], nrm[k * 3 + 2]];
                    norm(turn([0, 1, 2].map(|i| world[i][0] * n[0] + world[i][1] * n[1] + world[i][2] * n[2])))
                } else {
                    [0.0; 3]
                };
                let t = if uv.len() >= (k + 1) * 2 { [uv[k * 2] as f32, uv[k * 2 + 1] as f32] } else { [0.0; 2] };
                mesh.v.push(Vertex { p: turn(wp), n, uv: t, mat, owner: 0 });
            }
            let det = world[0][0] * (world[1][1] * world[2][2] - world[1][2] * world[2][1]) - world[0][1] * (world[1][0] * world[2][2] - world[1][2] * world[2][0])
                + world[0][2] * (world[1][0] * world[2][1] - world[1][1] * world[2][0]);
            for t in idx.chunks_exact(3) {
                // A mirrored node turns its triangles over.
                let t = if det < 0.0 { [t[0], t[2], t[1]] } else { [t[0], t[1], t[2]] };
                if t.iter().any(|&i| i as usize >= pos.len() / 3) {
                    return Err("an index points past the vertices".into());
                }
                mesh.i.extend(t.map(|i| i + base));
                if nrm.is_empty() {
                    let (a, b, c) = (mesh.v[(base + t[0]) as usize].p, mesh.v[(base + t[1]) as usize].p, mesh.v[(base + t[2]) as usize].p);
                    let n = norm(cross(sub(b, a), sub(c, a)));
                    for i in t {
                        mesh.v[(base + i) as usize].n = n;
                    }
                }
            }
        }
    }
    if used_fallback {
        materials.push(Material { color: [200, 200, 200], texture: 0, rough: 0.8, glow: 0.0 });
    }
    if mesh.i.is_empty() {
        return Err("the file has no triangles this reader can use".into());
    }
    Ok(Imported { mesh, materials, layers, stats })
}
