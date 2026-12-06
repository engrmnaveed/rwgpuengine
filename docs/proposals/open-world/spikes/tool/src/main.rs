//! Study spike (not engine code): `ow`, a command that checks a model, says what it is made of
//! and draws it, with no GPU. A model is a `.toml` of shapes, or a `.toml` that names a glTF
//! file. It also draws the spike's district. Run `ow help`.
mod gltf;
mod img;

use ow_shared::district::{self, Kit, Plan};
use ow_shared::mesh::{KINDS, Mesh, Xf};
use ow_shared::modeltext::{Material, Model, Value, nums, parse_tables};
use ow_shared::refcpu::{self, Textures};
use ow_shared::scene::{Camera, Chunk, Env, Lamp, LampGrid, Scene};
use ow_shared::tex::TEXTURES;
use std::path::Path;
use std::time::Instant;

const HELP: &str = r##"ow: check, measure and draw a model, with no GPU

  ow model check FILE.toml             is the file a valid model?
  ow model info  FILE.toml             what it is made of: shapes, triangles, bytes, the box each shape fills
  ow model shot  FILE.toml OUT.png     a picture of it
        --view corner|front|back|left|right|top     (default corner; the model's front is +x)
        --night                        at night: what glows, glows
        --size WxH                     (default 640x480)
  ow district shot OUT.png             the spike's district
        --cam street|corner|roof  --time day|dusk|night  --size WxH  --only tex,shadow,lamps,fog,spec
        --raw OUT.rgba  --owners OUT.u32  --faces OUT.u32
  ow diff A.rgba B.rgba WxH            how far apart two pictures are
        --faces F.u32                  the first picture's map of faces, to tell edges from insides
  ow district facts                    what the district is made of
  ow city 60x50                        a city of that many blocks: what it holds, and a drive across it
                                       with blocks made as they come near and dropped behind
  ow textures OUT.png                  the textures, side by side: made by rule, or from level 1 up the pack's (--relief)
  ow sheet OUT.png IN.png...           pictures side by side (--cols N, --size WxH of a cell)
  ow skin strip OUT.png                one person walking, eight frames from the side (SPIKE_LEVEL=4)
  ow realism pack DIR                  decode the photographs realism/fetch.sh put in DIR into DIR/textures.pack,
                                       which levels 1 and above read (--size N: layers of N x N, default 1024;
                                       --rule: every layer made by rule, no photograph, for SPIKE_TEXTURES=rule)

  SPIKE_LEVEL=0..3 draws the district at that level of realism (`district shot`, `model shot`);
  levels 1 and above read SPIKE_ASSETS=DIR, the folder of fetched files.

A MODEL AS SHAPES. Lengths are metres. z is up, +x is the model's front, the ground is z = 0.

  [model]
  name = "street lamp"

  [[shape]]
  kind = "cylinder"            # box, roof, wedge, cylinder, cone, sphere, prism
  at = [-0.08, -0.08, 0]       # the low corner of the box the shape fills
  size = [0.16, 0.16, 5.5]     # that box's size along x, y, z
  color = "#39424a"
  texture = "metal"            # optional (default plain); see TEXTURES below
  turn = [0, 0, 0]             # optional: degrees about z, then about y, then about x,
                               #   each about the middle of the shape's box. A single number turns about z.
  rough = 0.4                  # optional: 0 shiny .. 1 dull (default 0.8)
  glow = 0                     # optional: how brightly it shines at night (lamp glass 14, a sign 1.5)
  sides = 12                   # optional, round kinds: how many sides (default 16)
  outline = [[0,0],[1,0],[1,1]]   # prism only

  KINDS, each filling its box:
    box       all of it
    roof      a gable roof: the ridge runs along x, at the top, in the middle of y
    wedge     a ramp: zero height at x = 0, full height at x = size
    cylinder  upright (its axis along z); turn it to lay it down
    cone      upright, its point at the top
    sphere    a ball, or an egg when the three sizes differ
    prism     an outline in x and z, pushed through the box along y. `outline` lists its corners
              as fractions of the box (0..1), counter-clockwise seen with x to the right and z up.
              It may be concave. A car's side view is a prism.

  TEXTURES (a pattern in greys that `color` tints):
    plain brick plaster concrete asphalt windows tiles bark leaves metal grass pavers planks
    shopfront stripes dirt
    `windows` is a facade: a window every 3.2 m along and every 3.2 m up; some are lit at night.
    `shopfront` is one shop window per 3.2 m, 3.2 m high.

  Optional, for things that move in parts (a walking person):
    [[part]]
    name = "leg_l"
    pivot = [0, 0.1, 0.9]      # the point the part swings about
  and `part = "leg_l"` on the shapes of that part.

  Optional, a light the model gives at night:
    [light]
    at = [1.3, 0, 5.3]
    radius = 17
    color = "#ffd28a"
    strength = 5.5

A MODEL FROM A FILE. A .toml that names a glTF 2.0 file (.glb, or .gltf with its files beside it):

  [model]
  name = "car"
  file = "car.glb"             # beside this .toml
  scale = 1.0                  # optional: the file's units to metres
  turn = [0, 0, 0]             # optional: degrees about z, y, x, so that the front is +x and z is up
  at = [0, 0, 0]               # optional: moved by this after the turn, so that it stands on z = 0
  source = "https://..."       # where the file came from
  licence = "CC0-1.0"

  glTF's own convention (y up, front toward +z) is turned to z up, front +x before `turn`.
"##;

struct Loaded {
    name: String,
    mesh: Mesh,
    materials: Vec<Material>,
    layers: Vec<Vec<Vec<u8>>>,
    light: Option<([f32; 3], f32, [f32; 3])>,
    report: Vec<String>,
}

fn load(path: &str) -> Result<Loaded, String> {
    let text = std::fs::read_to_string(path).map_err(|e| format!("cannot read {path}: {e}"))?;
    let tables = parse_tables(&text).map_err(|p| format!("{path}:{}: {}", p.line, p.message))?;
    let head = tables.iter().find(|t| t.0 == "model");
    let file = head.and_then(|t| t.2.get("file")).and_then(|(v, _)| if let Value::Str(s) = v { Some(s.clone()) } else { None });
    let Some(file) = file else {
        let m = Model::parse(&text).map_err(|p| format!("{path}:{}: {}", p.line, p.message))?;
        let mesh = m.mesh();
        let mut report = vec![format!("model \"{}\": {} shapes, written as text ({} bytes)", m.name, m.shapes.len(), text.len())];
        let mut one = Mesh::default();
        for (n, s) in m.shapes.iter().enumerate() {
            one.v.clear();
            one.i.clear();
            one.shape(s, 1.0);
            let (lo, hi) = one.bounds();
            let kind = KINDS.iter().find(|k| k.1 == s.kind).map_or("?", |k| k.0);
            let mat = &m.materials[s.mat as usize];
            report.push(format!(
                "  shape {:>2} {:<8} fills x {:.2}..{:.2}  y {:.2}..{:.2}  z {:.2}..{:.2}  #{:02x}{:02x}{:02x} {}{} ({} triangles)",
                n + 1, kind, lo[0], hi[0], lo[1], hi[1], lo[2], hi[2], mat.color[0], mat.color[1], mat.color[2], TEXTURES[mat.texture as usize].0,
                if s.part > 0 { format!(", part {}", m.parts[s.part as usize].0) } else { String::new() }, one.tris()
            ));
        }
        report.push(format!("  textures: {} made by rule, 0 files", {
            let mut t: Vec<u32> = m.materials.iter().map(|x| x.texture).collect();
            t.sort_unstable();
            t.dedup();
            t.len()
        }));
        return Ok(Loaded { name: m.name.clone(), mesh, materials: m.materials.clone(), layers: Vec::new(), light: m.light, report });
    };
    let t = &head.expect("a [model] table").2;
    let num = |k: &str, d: f32| match t.get(k) {
        Some((Value::Num(n), _)) => *n as f32,
        _ => d,
    };
    let v3 = |k: &str| t.get(k).and_then(|(v, _)| nums::<3>(v)).unwrap_or([0.0; 3]);
    let name = match t.get("name") {
        Some((Value::Str(s), _)) => s.clone(),
        _ => file.clone(),
    };
    let glb = Path::new(path).parent().unwrap_or(Path::new(".")).join(&file);
    let imp = gltf::load(&glb)?;
    let (scale, turn, at) = (num("scale", 1.0), v3("turn"), v3("at"));
    let mut xf = Xf::turn(turn[0], turn[1], turn[2]);
    for row in &mut xf.m {
        for v in row {
            *v *= scale;
        }
    }
    xf.t = at;
    let mut mesh = Mesh::default();
    mesh.append(&imp.mesh, &xf, 0);
    for v in &mut mesh.v {
        v.n = ow_shared::mesh::norm(v.n);
    }
    let s = &imp.stats;
    let side: u64 = s.side_files.iter().map(|f| f.1).sum();
    let mut report = vec![format!("model \"{name}\": from {file} ({} bytes{})", s.file_bytes, if side > 0 { format!(", and {} bytes in {} files beside it", side, s.side_files.len()) } else { String::new() })];
    report.push(format!("  nodes {}, primitives {}, materials {}, skins {}, animations {}", s.nodes, s.primitives, imp.materials.len(), s.skins, s.animations));
    for (w, h, kind, bytes) in &s.images {
        report.push(format!("  texture file: {kind} {w} x {h}, {bytes} bytes as stored, {} bytes on the GPU at that size with its smaller copies", w * h * 4 * 4 / 3));
    }
    report.push(format!("  textures: 0 made by rule, {} files", s.images.len()));
    for n in &s.notes {
        report.push(format!("  note: {n}"));
    }
    for (k, key) in [("source", "source"), ("licence", "licence")] {
        match t.get(key) {
            Some((Value::Str(v), _)) => report.push(format!("  {k}: {v}")),
            _ => report.push(format!("  {k}: NOT STATED (add `{key} = \"...\"` to [model])")),
        }
    }
    Ok(Loaded { name, mesh, materials: imp.materials, layers: imp.layers, light: None, report })
}

fn facts(l: &Loaded) -> Vec<String> {
    let (lo, hi) = l.mesh.bounds();
    vec![
        format!("  triangles {}, vertices {}, materials {}", l.mesh.tris(), l.mesh.v.len(), l.materials.len()),
        format!(
            "  on the GPU: {} bytes of mesh; {} texture files, held by this spike's renderer as {} bytes (each resampled to 512 x 512, with its smaller copies)",
            l.mesh.bytes(),
            l.layers.len(),
            l.layers.iter().flatten().map(Vec::len).sum::<usize>()
        ),
        format!("  it fills x {:.2}..{:.2}  y {:.2}..{:.2}  z {:.2}..{:.2}  (size {:.2} x {:.2} x {:.2} m)", lo[0], hi[0], lo[1], hi[1], lo[2], hi[2], hi[0] - lo[0], hi[1] - lo[1], hi[2] - lo[2]),
    ]
}

fn flag<'a>(args: &'a [String], name: &str) -> Option<&'a str> {
    args.iter().position(|a| a == name).and_then(|i| args.get(i + 1)).map(String::as_str)
}

fn size(args: &[String], default: (u32, u32)) -> (u32, u32) {
    flag(args, "--size").and_then(|s| s.split_once('x')).and_then(|(w, h)| Some((w.parse().ok()?, h.parse().ok()?))).unwrap_or(default)
}

/// The textures of this process's level: made by rule at level 0, the pack of photographs above.
fn textures() -> Result<Textures, String> {
    if ow_shared::level::get().photos() { Ok(Textures::from_pack(&ow_shared::photo::Pack::from_level()?)) } else { Ok(Textures::procedural()) }
}

/// Decodes the fetched photographs once into the texture pack that levels 1 and above read.
fn realism_pack(dir: &str, size: usize) -> Result<(), String> {
    let t = Instant::now();
    let load = |asset: &str, map: &str| -> Result<ow_shared::photo::Image, String> {
        // Poly Haven names the color map `diff` or `diffuse`.
        let names: &[&str] = if map == "diff" { &["diff", "diffuse"] } else { &[map] };
        let path = names.iter().map(|m| format!("{dir}/polyhaven/{asset}/{asset}_{m}_1k.jpg")).find(|p| Path::new(p).exists());
        let path = path.ok_or_else(|| format!("no {map} map of {asset} in {dir}/polyhaven/{asset} (run realism/fetch.sh {dir})"))?;
        let data = std::fs::read(&path).map_err(|e| format!("cannot read {path}: {e}"))?;
        let (w, h, rgba, _) = img::decode(&data)?;
        Ok(ow_shared::photo::Image { w: w as usize, h: h as usize, rgba })
    };
    let pack = ow_shared::photo::build(size, &load)?;
    let bytes = pack.to_bytes();
    let out = format!("{dir}/textures.pack");
    std::fs::write(&out, &bytes).map_err(|e| format!("cannot write {out}: {e}"))?;
    println!(
        "wrote {out}: {} layers of {size} x {size}, color and relief, {} bytes, pack {:016x}, made in {:.0} ms",
        pack.albedo.len(),
        bytes.len(),
        rwgpuengine_core::hash::fnv1a64(&bytes),
        t.elapsed().as_secs_f64() * 1e3
    );
    Ok(())
}

fn model_shot(l: &Loaded, args: &[String], out: &str) -> Result<(), String> {
    let (w, h) = size(args, (640, 480));
    let night = args.iter().any(|a| a == "--night");
    let mut scene = Scene::default();
    let mut textures = textures()?;
    textures.layers.extend(l.layers.iter().cloned());
    let (lo, hi) = l.mesh.bounds();
    let c = [(lo[0] + hi[0]) / 2.0, (lo[1] + hi[1]) / 2.0, (lo[2] + hi[2]) / 2.0];
    let r = (((hi[0] - lo[0]).powi(2) + (hi[1] - lo[1]).powi(2) + (hi[2] - lo[2]).powi(2)).sqrt() / 2.0).max(0.05);
    // The ground it stands on.
    let ground = scene.material(&Material { color: [176, 172, 164], texture: 11, rough: 0.9, glow: 0.0 });
    let mut g = Mesh::default();
    g.shape(&ow_shared::mesh::Shape { kind: ow_shared::mesh::Kind::Box, at: [c[0] - 60.0, c[1] - 60.0, -0.2], size: [120.0, 120.0, 0.2], turn: [0.0; 3], mat: ground, sides: 4, outline: Vec::new(), sections: Vec::new(), part: 0 }, 2.0);
    let map: Vec<u32> = l.materials.iter().map(|m| scene.material(m)).collect();
    let mut m = l.mesh.clone();
    for v in &mut m.v {
        v.mat = map[v.mat as usize];
        v.owner = 1;
    }
    scene.owners = vec!["ground".into(), l.name.clone()];
    scene.chunks = vec![Chunk { mesh: g, ..Chunk::default() }, Chunk { mesh: m, ..Chunk::default() }];
    if let Some((at, radius, color)) = l.light {
        scene.lamps.push(Lamp { pos: at, radius, color });
    }
    scene.grid = LampGrid::build(&scene.lamps, [c[0] - 60.0, c[1] - 60.0], [c[0] + 60.0, c[1] + 60.0], 16.0);
    let dir = match flag(args, "--view").unwrap_or("corner") {
        "front" => [1.0, 0.0, 0.12],
        "back" => [-1.0, 0.0, 0.12],
        "left" => [0.0, 1.0, 0.12],
        "right" => [0.0, -1.0, 0.12],
        "top" => [0.02, 0.0, 1.0],
        "corner" => [1.0, -0.9, 0.55],
        other => return Err(format!("no view `{other}`; the views are corner, front, back, left, right, top")),
    };
    let dir = ow_shared::mesh::norm(dir);
    let tan_y = 0.36;
    let dist = r / tan_y * 1.2;
    let eye = [c[0] + dir[0] * dist, c[1] + dir[1] * dist, (c[2] + dir[2] * dist).max(0.2)];
    let cam = Camera::look_at(eye, c, tan_y, w, h);
    let mut env = if night { Env::night() } else { Env::day() };
    env.fog = 0.0;
    if !night {
        // The sun from behind the camera's left shoulder, whatever the view.
        env.sun_dir = ow_shared::mesh::norm([dir[0] * 0.5 - cam.right[0] * 0.5, dir[1] * 0.5 - cam.right[1] * 0.5, 0.75]);
    }
    let pic = refcpu::render(&scene, cam, &env, &textures);
    img::write_png(out, w, h, &pic.rgba)?;
    let shown = pic.owner.iter().filter(|&&o| o == 2).count();
    println!("wrote {out}: {w} x {h}, the model covers {shown} pixels ({:.1} % of the picture)", shown as f64 * 100.0 / (w * h) as f64);
    Ok(())
}

fn flags(args: &[String], all: u32) -> Result<u32, String> {
    let Some(list) = flag(args, "--only") else { return Ok(all) };
    let mut f = 0;
    for word in list.split(',').filter(|w| !w.is_empty() && *w != "none") {
        f |= match word {
            "tex" => ow_shared::scene::TEX,
            "shadow" => ow_shared::scene::SHADOW,
            "lamps" => ow_shared::scene::LAMPS,
            "fog" => ow_shared::scene::FOG,
            "spec" => ow_shared::scene::SPEC,
            other => return Err(format!("no feature `{other}`; they are tex, shadow, lamps, fog, spec, none")),
        };
    }
    Ok(f)
}

/// A city by the district's rules: what its simulation holds whole, what its pictures cost block
/// by block, and a drive across it at 30 m/s with blocks made as they come near.
fn city(blocks: [u32; 2]) -> Result<(), String> {
    let plan = Plan::city(blocks);
    let [sx, sy] = plan.size();
    println!("city of {} x {} blocks: {:.2} x {:.2} km, {:.1} square km", blocks[0], blocks[1], sx / 1000.0, sy / 1000.0, sx * sy / 1e6);
    // What the simulation holds, whole, whatever is drawn: a box per building, a lane per side of a street.
    let t = Instant::now();
    let mut buildings = 0usize;
    for by in 0..blocks[1] {
        for bx in 0..blocks[0] {
            buildings += district::lots(&plan, bx, by).len();
        }
    }
    let lanes = 2 * (blocks[0] * (blocks[1] + 1) + blocks[1] * (blocks[0] + 1));
    println!(
        "  simulation, held whole: {buildings} buildings as boxes ({} bytes at 16 each), {lanes} lanes ({} bytes at 48 each), listed in {:.1} ms",
        buildings * 16,
        lanes * 48,
        t.elapsed().as_secs_f64() * 1e3
    );
    // One block's pictures at two details.
    let mut scene = Scene::default();
    let kit = district::install_kit(&mut scene, &Kit::standard());
    let mut lamps = Vec::new();
    let sample = blocks[0].min(12) * blocks[1].min(10);
    for detail in [0, 1] {
        let t = Instant::now();
        let (mut tris, mut bytes) = (0, 0);
        for by in 0..blocks[1].min(10) {
            for bx in 0..blocks[0].min(12) {
                let c = district::block(&plan, &mut scene, &kit, bx, by, detail, &mut lamps);
                tris += c.mesh.tris();
                bytes += c.mesh.bytes();
            }
        }
        let ms = t.elapsed().as_secs_f64() * 1e3 / sample as f64;
        let all = (blocks[0] * blocks[1]) as usize;
        println!(
            "  a block at detail {detail}: {} triangles, {} bytes of mesh, made in {ms:.3} ms (mean of {sample}); the whole city would be {:.1} million triangles, {:.0} MB",
            tris / sample as usize,
            bytes / sample as usize,
            (tris / sample as usize * all) as f64 / 1e6,
            (bytes / sample as usize * all) as f64 / 1e6
        );
    }
    // The drive: along the middle street. Blocks within 300 m are held in full, within 900 m bare.
    let (near, far, speed, seconds) = (300.0f32, 900.0f32, 30.0f32, 120.0f32);
    let [px, py] = plan.pitch();
    let y = (blocks[1] / 2) as f32 * py;
    let mut held: std::collections::BTreeMap<(u32, u32), (u32, usize)> = std::collections::BTreeMap::new();
    let (mut made, mut worst, mut total_ms, mut peak, mut dropped) = (0usize, 0.0f64, 0.0f64, 0usize, 0usize);
    let frames = (seconds * 60.0) as u32;
    let mut worst_backlog = 0usize;
    for f in 0..frames {
        let x = (f as f32 / 60.0 * speed).min(sx - 1.0);
        let want = |bx: u32, by: u32| {
            let c = [bx as f32 * px + px / 2.0, by as f32 * py + py / 2.0];
            let d = ((c[0] - x) * (c[0] - x) + (c[1] - y) * (c[1] - y)).sqrt();
            if d < near { Some(0) } else if d < far { Some(1) } else { None }
        };
        let (b0, b1) = (((x - far) / px).floor().max(0.0) as u32, (((x + far) / px).ceil() as u32).min(blocks[0]));
        let (c0, c1) = (((y - far) / py).floor().max(0.0) as u32, (((y + far) / py).ceil() as u32).min(blocks[1]));
        let before = held.len();
        held.retain(|&(bx, by), _| want(bx, by).is_some());
        dropped += before - held.len();
        // At most two blocks made in one frame; the rest wait for the next.
        let t = Instant::now();
        let (mut built, mut waiting) = (0, 0usize);
        for by in c0..c1 {
            for bx in b0..b1 {
                let Some(detail) = want(bx, by) else { continue };
                if held.get(&(bx, by)).is_some_and(|h| h.0 == detail) {
                    continue;
                }
                if built == 2 && f > 0 {
                    waiting += 1;
                    continue;
                }
                let c = district::block(&plan, &mut scene, &kit, bx, by, detail, &mut lamps);
                held.insert((bx, by), (detail, c.mesh.bytes()));
                built += 1;
                made += 1;
            }
        }
        let ms = t.elapsed().as_secs_f64() * 1e3;
        if f > 0 {
            worst = worst.max(ms);
            total_ms += ms;
            worst_backlog = worst_backlog.max(waiting);
        } else {
            println!("  the drive starts: {} blocks made at once in {ms:.1} ms", held.len());
        }
        peak = peak.max(held.values().map(|h| h.1).sum());
    }
    println!(
        "  a drive of {:.1} km at {speed} m/s ({frames} frames): {made} blocks made, {dropped} dropped; making took {:.3} ms a frame on average and {worst:.2} ms in the worst frame; at most {worst_backlog} blocks waited; at most {:.1} MB of mesh held ({} blocks)",
        (seconds * speed).min(sx) / 1000.0,
        total_ms / frames as f64,
        peak as f64 / 1e6,
        held.len()
    );
    Ok(())
}

fn run(args: &[String]) -> Result<(), String> {
    let words: Vec<&str> = args.iter().map(String::as_str).collect();
    match words.as_slice() {
        ["model", "check", file, ..] => {
            let l = load(file)?;
            println!("ok: {}", l.report[0]);
        }
        ["model", "info", file, ..] => {
            let l = load(file)?;
            for line in l.report.iter().chain(&facts(&l)) {
                println!("{line}");
            }
        }
        ["model", "shot", file, out, ..] => {
            let l = load(file)?;
            model_shot(&l, args, out)?;
        }
        ["district", "facts", ..] => {
            let plan = Plan::standard();
            let t = Instant::now();
            let scene = district::build(&plan, &Kit::standard(), 0);
            let ms = t.elapsed().as_secs_f64() * 1e3;
            let stat: usize = scene.chunks.iter().map(|c| c.mesh.tris()).sum();
            println!("district \"{}\": {} x {} m, {} blocks, built in {ms:.1} ms", plan.name, plan.size()[0], plan.size()[1], plan.blocks[0] * plan.blocks[1]);
            println!("  still world: {} chunks, {stat} triangles, {} bytes of mesh", scene.chunks.len(), scene.chunks.iter().map(|c| c.mesh.bytes()).sum::<usize>());
            println!("  moving things: {} copies of {} models, {} triangles", scene.insts.len(), scene.models.len(), scene.tris() - stat);
            println!("  materials {}, lamps {}, things with a name {}", scene.materials.len(), scene.lamps.len(), scene.owners.len());
        }
        ["district", "shot", out, ..] => {
            let (w, h) = size(args, (1280, 720));
            let plan = Plan::standard();
            let scene = district::build(&plan, &Kit::standard(), 0);
            let cam_name = flag(args, "--cam").unwrap_or("street");
            let cam = district::camera(&plan, cam_name, w, h).ok_or_else(|| format!("no camera `{cam_name}`; they are street, corner, roof"))?;
            let time = flag(args, "--time").unwrap_or("day");
            let mut env = district::time_of_day(time).ok_or_else(|| format!("no time `{time}`; they are day, dusk, night"))?;
            env.flags = flags(args, env.flags)?;
            let textures = textures()?;
            let t = Instant::now();
            let pic = refcpu::render(&scene, cam, &env, &textures);
            let ms = t.elapsed().as_secs_f64() * 1e3;
            img::write_png(out, w, h, &pic.rgba)?;
            if let Some(raw) = flag(args, "--raw") {
                std::fs::write(raw, &pic.rgba).map_err(|e| e.to_string())?;
            }
            if let Some(o) = flag(args, "--owners") {
                let bytes: Vec<u8> = pic.owner.iter().flat_map(|v| v.to_le_bytes()).collect();
                std::fs::write(o, bytes).map_err(|e| e.to_string())?;
            }
            if let Some(o) = flag(args, "--faces") {
                let bytes: Vec<u8> = pic.face.iter().flat_map(|v| v.to_le_bytes()).collect();
                std::fs::write(o, bytes).map_err(|e| e.to_string())?;
            }
            let mut seen: Vec<u32> = pic.owner.clone();
            seen.sort_unstable();
            seen.dedup();
            println!(
                "wrote {out}: {w} x {h}, {} triangles, CPU reference {ms:.0} ms, picture {:016x}, owners {:016x}, {} things own a pixel",
                scene.tris(),
                rwgpuengine_core::hash::fnv1a64(&pic.rgba),
                rwgpuengine_core::hash::fnv1a64(&pic.owner.iter().flat_map(|v| v.to_le_bytes()).collect::<Vec<u8>>()),
                seen.len()
            );
        }
        ["diff", a, b, dims, ..] => {
            let (w, h) = dims.split_once('x').and_then(|(w, h)| Some((w.parse::<usize>().ok()?, h.parse::<usize>().ok()?))).ok_or("the size is WxH")?;
            let read = |p: &str| std::fs::read(p).map_err(|e| format!("cannot read {p}: {e}"));
            let (pa, pb) = (read(a)?, read(b)?);
            if pa.len() != w * h * 4 || pb.len() != w * h * 4 {
                return Err(format!("the pictures are {} and {} bytes; {w} x {h} needs {}", pa.len(), pb.len(), w * h * 4));
            }
            let faces: Option<Vec<u32>> = match flag(args, "--faces") {
                Some(f) => Some(read(f)?.chunks_exact(4).map(|c| u32::from_le_bytes([c[0], c[1], c[2], c[3]])).collect()),
                None => None,
            };
            println!("{}", ow_shared::compare::look(&pa, &pb, w, h, faces.as_deref()).row());
        }
        ["city", dims, ..] => {
            let blocks = dims.split_once('x').and_then(|(a, b)| Some([a.parse::<u32>().ok()?, b.parse::<u32>().ok()?])).ok_or("the size is BLOCKSxBLOCKS, for example 60x50")?;
            city(blocks)?;
        }
        ["sheet", out, rest @ ..] => {
            // Pictures side by side, each scaled to fit a cell: for the proposal's small pictures.
            let cols: usize = flag(args, "--cols").and_then(|c| c.parse().ok()).unwrap_or(5);
            let (cw, ch) = size(args, (320, 240));
            let files: Vec<&&str> = rest.iter().filter(|f| f.ends_with(".png")).collect();
            let rows = files.len().div_ceil(cols).max(1);
            let (w, h) = (cols * cw as usize, rows * ch as usize);
            let mut rgba = vec![255u8; w * h * 4];
            for (k, f) in files.iter().enumerate() {
                let data = std::fs::read(f).map_err(|e| format!("cannot read {f}: {e}"))?;
                let (pw, ph, px, _) = img::decode(&data)?;
                let cell = img::resize_to(&px, pw as usize, ph as usize, cw as usize, ch as usize);
                for y in 0..ch as usize {
                    let dst = ((k / cols * ch as usize + y) * w + k % cols * cw as usize) * 4;
                    rgba[dst..dst + cw as usize * 4].copy_from_slice(&cell[y * cw as usize * 4..(y + 1) * cw as usize * 4]);
                }
            }
            img::write_png(out, w as u32, h as u32, &rgba)?;
            println!("wrote {out}: {w} x {h}, {} pictures", files.len());
        }
        ["skin", "strip", out, ..] => {
            // Level 4: one person walking, eight points of a stride side by side, from the side.
            let frames: usize = flag(args, "--frames").and_then(|f| f.parse().ok()).unwrap_or(8);
            let (fw, fh) = size(args, (240, 400));
            let kit = Kit::standard();
            let mut scene = Scene::default();
            let inst = district::install_kit(&mut scene, &kit);
            let sk = inst.skeleton.clone().ok_or("the strip needs SPIKE_LEVEL=4 with the part skin")?;
            let ground = scene.material(&Material { color: [176, 172, 164], texture: 11, rough: 0.9, glow: 0.0 });
            let mut g = Mesh::default();
            g.shape(&ow_shared::mesh::Shape { kind: ow_shared::mesh::Kind::Box, at: [-30.0, -30.0, -0.2], size: [60.0, 60.0, 0.2], turn: [0.0; 3], mat: ground, sides: 4, outline: Vec::new(), sections: Vec::new(), part: 0 }, 2.0);
            scene.chunks = vec![Chunk { mesh: g, ..Chunk::default() }];
            scene.owners = vec!["ground".into(), "person".into()];
            let textures = textures()?;
            let mut env = district::time_of_day("day").ok_or("no day")?;
            env.fog = 0.0;
            let cam = Camera::look_at([0.3, -4.6, 1.15], [0.3, 0.0, 0.9], 0.3, fw, fh);
            let mut strip = vec![0u8; frames * fw as usize * fh as usize * 4];
            let t = Instant::now();
            for k in 0..frames {
                scene.insts = vec![ow_shared::scene::Inst { model: inst.person0 + 1, xf: ow_shared::mesh::Xf::ID, owner: 1 }];
                scene.poses = vec![Some(district::walk(&sk, k as f32 / frames as f32))];
                let pic = refcpu::render(&scene, cam, &env, &textures);
                for y in 0..fh as usize {
                    let dst = (y * frames * fw as usize + k * fw as usize) * 4;
                    strip[dst..dst + fw as usize * 4].copy_from_slice(&pic.rgba[y * fw as usize * 4..(y + 1) * fw as usize * 4]);
                }
            }
            img::write_png(out, frames as u32 * fw, fh, &strip)?;
            println!("wrote {out}: {frames} frames of a stride, {} x {fh} each, CPU reference {:.0} ms a frame", fw, t.elapsed().as_secs_f64() * 1e3 / frames as f64);
        }
        ["realism", "pack", dir, ..] => {
            let size = flag(args, "--size").and_then(|s| s.parse().ok()).unwrap_or(1024);
            if args.iter().any(|a| a == "--rule") {
                // Every layer made by rule, no photograph: for SPIKE_TEXTURES=rule.
                let bytes = ow_shared::photo::build_rule(size).to_bytes();
                let out = format!("{dir}/textures.pack");
                std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
                std::fs::write(&out, &bytes).map_err(|e| format!("cannot write {out}: {e}"))?;
                println!("wrote {out}: layers made by rule only, {} bytes, pack {:016x}", bytes.len(), rwgpuengine_core::hash::fnv1a64(&bytes));
            } else {
                realism_pack(dir, size)?;
            }
        }
        ["textures", out, ..] => {
            // At level 0 the patterns made by rule; from level 1 up the pack's layers.
            let set = textures()?;
            let relief = args.iter().any(|a| a == "--relief");
            let layers = if relief { &set.relief } else { &set.layers };
            let n = layers.len();
            let (cols, cell) = (8, 256);
            let rows = n.div_ceil(cols);
            let mut rgba = vec![255u8; cols * cell * rows * cell * 4];
            for k in 0..n {
                let level = (set.size / cell).trailing_zeros() as usize;
                let t = &layers[k][level];
                for y in 0..cell {
                    for x in 0..cell {
                        let dst = ((k / cols * cell + y) * cols * cell + k % cols * cell + x) * 4;
                        let src = (y * cell + x) * 4;
                        rgba[dst..dst + 3].copy_from_slice(&t[src..src + 3]);
                    }
                }
            }
            img::write_png(out, (cols * cell) as u32, (rows * cell) as u32, &rgba)?;
            println!("wrote {out}");
        }
        _ => print!("{HELP}"),
    }
    Ok(())
}

fn main() {
    ow_shared::level::from_env();
    let args: Vec<String> = std::env::args().skip(1).collect();
    if let Err(e) = run(&args) {
        eprintln!("error: {e}");
        std::process::exit(1);
    }
}
