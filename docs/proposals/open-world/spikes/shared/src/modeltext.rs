//! A model written as text: the engine's `[[shape]]` list, with what this study proposes to add
//! (two kinds, any angle, a texture and a few numbers for the surface, moving parts).
//!
//! ```toml
//! [model]
//! name = "street lamp"
//!
//! [[shape]]
//! kind = "cylinder"            # box roof wedge cylinder cone sphere prism
//! at = [-0.08, -0.08, 0]       # the low corner of the box the shape fills, in metres; z is up
//! size = [0.16, 0.16, 5.5]
//! color = "#39424a"
//! texture = "metal"            # optional: one of TEXTURES
//! turn = [0, 0, 0]             # optional: degrees about z, then y, then x, about the box's middle
//! rough = 0.4                  # optional, 0 (a mirror) to 1 (chalk); default 0.8
//! glow = 0                     # optional, how brightly it shines at night; default 0
//! sides = 12                   # optional, round kinds only; default 16
//! outline = [[0,0],[1,0],[1,1]]  # prism only: x and z as fractions of size, counter-clockwise
//! part = "arm"                 # optional: a moving part, declared in [[part]]
//!
//! [[part]]
//! name = "arm"
//! pivot = [0, 0, 5.2]
//!
//! [light]                      # optional: the light the model gives at night
//! at = [1.3, 0, 5.3]
//! radius = 17
//! color = "#ffd28a"
//! strength = 5.5
//! ```
use crate::mesh::{KINDS, Kind, Mesh, Shape};
use crate::tex::TEXTURES;
use std::collections::BTreeMap;

#[derive(Clone, Debug, PartialEq)]
pub struct Material {
    /// Linear-light is not stored: these are the bytes of the text's `#rrggbb`.
    pub color: [u8; 3],
    pub texture: u32,
    pub rough: f32,
    pub glow: f32,
}

#[derive(Clone, Debug, Default)]
pub struct Model {
    pub name: String,
    pub shapes: Vec<Shape>,
    pub materials: Vec<Material>,
    /// Moving parts: a name and the point it turns about. Part 0 is the body.
    pub parts: Vec<(String, [f32; 3])>,
    /// Level 4's skeletons: the part each part hangs from (`parent`; the body when none is named).
    pub parents: Vec<u32>,
    /// The light the model gives at night: where, how far it reaches, its color in linear light.
    pub light: Option<([f32; 3], f32, [f32; 3])>,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Value {
    Num(f64),
    Str(String),
    List(Vec<Value>),
}

#[derive(Debug)]
pub struct Problem {
    pub line: usize,
    pub message: String,
}

type Table = BTreeMap<String, (Value, usize)>;

/// The small part of TOML the models use: `[name]`, `[[name]]`, `key = value`, comments;
/// values are numbers, "strings" and lists (which may run over several lines).
pub fn parse_tables(text: &str) -> Result<Vec<(String, usize, Table)>, Problem> {
    let mut out: Vec<(String, usize, Table)> = vec![(String::new(), 1, Table::new())];
    let lines: Vec<&str> = text.lines().collect();
    let mut n = 0;
    while n < lines.len() {
        let line_no = n + 1;
        let line = strip_comment(lines[n]).trim().to_string();
        n += 1;
        if line.is_empty() {
            continue;
        }
        if let Some(h) = line.strip_prefix("[[").and_then(|r| r.strip_suffix("]]")).or_else(|| line.strip_prefix('[').and_then(|r| r.strip_suffix(']'))) {
            out.push((h.trim().to_string(), line_no, Table::new()));
            continue;
        }
        let Some((key, rest)) = line.split_once('=') else {
            return Err(Problem { line: line_no, message: format!("expected `key = value` or a `[table]`, found `{line}`") });
        };
        let mut value = rest.trim().to_string();
        // A list may continue on the next lines until its brackets close.
        while depth(&value) > 0 && n < lines.len() {
            value.push(' ');
            value.push_str(strip_comment(lines[n]).trim());
            n += 1;
        }
        let mut chars = value.chars().peekable();
        let v = parse_value(&mut chars).map_err(|message| Problem { line: line_no, message })?;
        if chars.any(|c| !c.is_whitespace()) {
            return Err(Problem { line: line_no, message: format!("something follows the value of `{}`", key.trim()) });
        }
        let table = &mut out.last_mut().expect("a table").2;
        if table.insert(key.trim().to_string(), (v, line_no)).is_some() {
            return Err(Problem { line: line_no, message: format!("`{}` is set twice", key.trim()) });
        }
    }
    Ok(out)
}

fn strip_comment(line: &str) -> &str {
    let mut in_str = false;
    for (i, c) in line.char_indices() {
        match c {
            '"' => in_str = !in_str,
            '#' if !in_str => return &line[..i],
            _ => {}
        }
    }
    line
}

fn depth(s: &str) -> i32 {
    let mut d = 0;
    let mut in_str = false;
    for c in s.chars() {
        match c {
            '"' => in_str = !in_str,
            '[' if !in_str => d += 1,
            ']' if !in_str => d -= 1,
            _ => {}
        }
    }
    d
}

fn parse_value(c: &mut std::iter::Peekable<std::str::Chars>) -> Result<Value, String> {
    while c.peek().is_some_and(|x| x.is_whitespace()) {
        c.next();
    }
    match c.peek().copied() {
        Some('"') => {
            c.next();
            let mut s = String::new();
            for x in c.by_ref() {
                if x == '"' {
                    return Ok(Value::Str(s));
                }
                s.push(x);
            }
            Err("a string is not closed".into())
        }
        Some('[') => {
            c.next();
            let mut items = Vec::new();
            loop {
                while c.peek().is_some_and(|x| x.is_whitespace() || *x == ',') {
                    c.next();
                }
                match c.peek() {
                    Some(']') => {
                        c.next();
                        return Ok(Value::List(items));
                    }
                    None => return Err("a list is not closed".into()),
                    _ => items.push(parse_value(c)?),
                }
            }
        }
        Some(x) if x.is_ascii_digit() || x == '-' || x == '+' || x == '.' => {
            let mut s = String::new();
            while c.peek().is_some_and(|x| x.is_ascii_digit() || matches!(x, '-' | '+' | '.' | 'e' | 'E' | '_')) {
                s.push(c.next().expect("peeked"));
            }
            s.replace('_', "").parse::<f64>().map(Value::Num).map_err(|_| format!("`{s}` is not a number"))
        }
        Some(_) => {
            let word: String = std::iter::from_fn(|| c.next_if(|x| x.is_alphanumeric())).collect();
            match word.as_str() {
                "true" => Ok(Value::Num(1.0)),
                "false" => Ok(Value::Num(0.0)),
                _ => Err(format!("expected a number, a \"string\" or a [list], found `{word}`")),
            }
        }
        None => Err("a value is missing".into()),
    }
}

pub fn nums<const N: usize>(v: &Value) -> Option<[f32; N]> {
    let Value::List(l) = v else { return None };
    if l.len() != N {
        return None;
    }
    let mut out = [0.0; N];
    for (o, x) in out.iter_mut().zip(l) {
        let Value::Num(n) = x else { return None };
        *o = *n as f32;
    }
    Some(out)
}

pub fn color(text: &str) -> Option<[u8; 3]> {
    let h = text.strip_prefix('#')?;
    if h.len() != 6 {
        return None;
    }
    let b = |i: usize| u8::from_str_radix(&h[i..i + 2], 16).ok();
    Some([b(0)?, b(2)?, b(4)?])
}

const SHAPE_KEYS: [&str; 14] = ["kind", "at", "size", "color", "texture", "turn", "rough", "glow", "sides", "outline", "part", "name", "sections", "mirror"];

impl Model {
    pub fn parse(text: &str) -> Result<Model, Problem> {
        let mut m = Model { parts: vec![("body".into(), [0.0; 3])], ..Model::default() };
        let tables = parse_tables(text)?;
        // Parts first: a shape may name one that is declared below it.
        for (name, line, t) in &tables {
            if name == "part" {
                let err = |message: &str| Problem { line: *line, message: message.into() };
                let Some((Value::Str(n), _)) = t.get("name") else { return Err(err("a [[part]] needs a `name`")) };
                let pivot = t.get("pivot").and_then(|(v, _)| nums::<3>(v)).ok_or_else(|| err("a [[part]] needs `pivot = [x, y, z]`"))?;
                m.parts.push((n.clone(), pivot));
            }
        }
        // Each part's parent, by name, once every part is known.
        m.parents = vec![u32::MAX];
        for (name, line, t) in &tables {
            if name == "part" {
                let parent = match t.get("parent") {
                    Some((Value::Str(p), l)) => m.parts.iter().position(|(n, _)| n == p).ok_or_else(|| Problem { line: *l, message: format!("no [[part]] is named `{p}`") })? as u32,
                    Some((_, l)) => return Err(Problem { line: *l, message: "`parent` must be a part's name in quotes".into() }),
                    None => 0,
                };
                // This part's index is the number of parents so far; its parent comes before it.
                if parent as usize >= m.parents.len() {
                    return Err(Problem { line: *line, message: "a part's parent must be declared before it".into() });
                }
                m.parents.push(parent);
            }
        }
        for (name, line, t) in &tables {
            let err = |line: usize, message: String| Problem { line, message };
            match name.as_str() {
                "" if t.is_empty() => {}
                "model" => {
                    if let Some((Value::Str(n), _)) = t.get("name") {
                        m.name = n.clone();
                    }
                }
                "part" => {}
                "light" => {
                    let at = t.get("at").and_then(|(v, _)| nums::<3>(v)).ok_or_else(|| err(*line, "a [light] needs `at = [x, y, z]`".into()))?;
                    let num = |key: &str, default: f32| match t.get(key) {
                        Some((Value::Num(n), _)) => *n as f32,
                        _ => default,
                    };
                    let c = match t.get("color") {
                        Some((Value::Str(c), l)) => color(c).ok_or_else(|| err(*l, format!("`{c}` is not a color; write \"#rrggbb\"")))?,
                        _ => [255, 255, 255],
                    };
                    let k = num("strength", 4.0);
                    let lin = |b: u8| (b as f32 / 255.0) * (b as f32 / 255.0) * k;
                    m.light = Some((at, num("radius", 15.0), [lin(c[0]), lin(c[1]), lin(c[2])]));
                }
                "shape" => {
                    for (k, (_, l)) in t {
                        if !SHAPE_KEYS.contains(&k.as_str()) {
                            return Err(err(*l, format!("a shape has no key `{k}`; its keys are {}", SHAPE_KEYS.join(", "))));
                        }
                    }
                    let kind = match t.get("kind") {
                        Some((Value::Str(k), l)) => KINDS.iter().find(|(n, _)| n == k).map(|(_, k)| *k).ok_or_else(|| {
                            err(*l, format!("no shape kind `{k}`; the kinds are {}", KINDS.map(|(n, _)| n).join(", ")))
                        })?,
                        _ => return Err(err(*line, "a shape needs `kind`".into())),
                    };
                    // A loft: `sections = [[x, [y, z], [y, z], ...], ...]`; with `mirror = true` each
                    // ring is its half at y >= 0, from the bottom middle up to the top middle.
                    let sections: Vec<(f32, Vec<[f32; 2]>)> = match t.get("sections") {
                        Some((Value::List(list), l)) => {
                            let mut out = Vec::new();
                            for sec in list {
                                let Value::List(items) = sec else { return Err(err(*l, "a section is `[x, [y, z], [y, z], ...]`".into())) };
                                let Some(Value::Num(x)) = items.first() else { return Err(err(*l, "a section starts with its x".into())) };
                                let ring: Option<Vec<[f32; 2]>> = items[1..].iter().map(nums::<2>).collect();
                                let mut ring = ring.ok_or_else(|| err(*l, "a section's corners are `[y, z]`".into()))?;
                                if matches!(t.get("mirror"), Some((Value::Num(n), _)) if *n != 0.0) {
                                    let back: Vec<[f32; 2]> = ring.iter().rev().filter(|p| p[0] > 0.0).map(|p| [-p[0], p[1]]).collect();
                                    ring.extend(back);
                                    ring.dedup();
                                }
                                out.push((*x as f32, ring));
                            }
                            if out.len() < 2 || out.iter().any(|(_, r)| r.len() != out[0].1.len() || r.len() < 3) {
                                return Err(err(*l, "a loft needs two sections or more, each with the same number of corners (three or more)".into()));
                            }
                            out
                        }
                        Some((_, l)) => return Err(err(*l, "`sections` must be a list of sections".into())),
                        None if kind == Kind::Loft => return Err(err(*line, "a loft needs `sections`".into())),
                        None => Vec::new(),
                    };
                    let size = match t.get("size").and_then(|(v, _)| nums::<3>(v)) {
                        Some(s) => s,
                        None if kind == Kind::Loft => [1.0; 3],
                        None => return Err(err(*line, "a shape needs `size = [x, y, z]`".into())),
                    };
                    if size.iter().any(|s| !(*s > 0.0 && *s <= 1000.0)) {
                        return Err(err(t["size"].1, "each number of `size` must be above 0 and at most 1000".into()));
                    }
                    let at = match t.get("at") {
                        Some((v, l)) => nums::<3>(v).ok_or_else(|| err(*l, "`at` must be `[x, y, z]`".into()))?,
                        None => [0.0; 3],
                    };
                    let turn = match t.get("turn") {
                        Some((Value::Num(n), _)) => [*n as f32, 0.0, 0.0],
                        Some((v, l)) => nums::<3>(v).ok_or_else(|| err(*l, "`turn` must be a number of degrees or `[about z, about y, about x]`".into()))?,
                        None => [0.0; 3],
                    };
                    let col = match t.get("color") {
                        Some((Value::Str(c), l)) => color(c).ok_or_else(|| err(*l, format!("`{c}` is not a color; write \"#rrggbb\"")))?,
                        Some((_, l)) => return Err(err(*l, "`color` must be \"#rrggbb\"".into())),
                        None => [200, 200, 200],
                    };
                    let texture = match t.get("texture") {
                        Some((Value::Str(x), l)) => crate::tex::index(x).ok_or_else(|| {
                            err(*l, format!("no texture `{x}`; the textures are {}", TEXTURES.map(|(n, _)| n).join(", ")))
                        })? as u32,
                        Some((_, l)) => return Err(err(*l, "`texture` must be a name in quotes".into())),
                        None => 0,
                    };
                    let num = |key: &str, default: f32, lo: f32, hi: f32| match t.get(key) {
                        Some((Value::Num(n), _)) if (*n as f32) >= lo && (*n as f32) <= hi => Ok(*n as f32),
                        Some((_, l)) => Err(err(*l, format!("`{key}` must be a number from {lo} to {hi}"))),
                        None => Ok(default),
                    };
                    let material = Material { color: col, texture, rough: num("rough", 0.8, 0.0, 1.0)?, glow: num("glow", 0.0, 0.0, 50.0)? };
                    let mat = match m.materials.iter().position(|x| *x == material) {
                        Some(i) => i,
                        None => {
                            m.materials.push(material);
                            m.materials.len() - 1
                        }
                    } as u32;
                    let outline = match t.get("outline") {
                        Some((Value::List(pts), l)) => {
                            let o: Option<Vec<[f32; 2]>> = pts.iter().map(nums::<2>).collect();
                            let o = o.filter(|o| o.len() >= 3).ok_or_else(|| err(*l, "`outline` must be a list of at least three `[x, z]`".into()))?;
                            if kind != Kind::Prism {
                                return Err(err(*l, "only a prism has an `outline`".into()));
                            }
                            let area: f32 = (0..o.len()).map(|k| o[k][0] * o[(k + 1) % o.len()][1] - o[(k + 1) % o.len()][0] * o[k][1]).sum();
                            if area <= 0.0 {
                                return Err(err(*l, "an `outline` goes counter-clockwise (seen with x to the right and z up); this one goes clockwise".into()));
                            }
                            o
                        }
                        Some((_, l)) => return Err(err(*l, "`outline` must be a list of `[x, z]`".into())),
                        None if kind == Kind::Prism => return Err(err(*line, "a prism needs an `outline`".into())),
                        None => Vec::new(),
                    };
                    let part = match t.get("part") {
                        Some((Value::Str(p), l)) => {
                            m.parts.iter().position(|(n, _)| n == p).ok_or_else(|| err(*l, format!("no [[part]] is named `{p}`")))? as u32
                        }
                        Some((_, l)) => return Err(err(*l, "`part` must be a name in quotes".into())),
                        None => 0,
                    };
                    m.shapes.push(Shape { kind, at, size, turn, mat, sides: num("sides", 16.0, 3.0, 64.0)? as u32, outline, sections, part });
                }
                other => return Err(err(*line, format!("no table `[{other}]`; a model has [model], [[shape]], [[part]] and [light]"))),
            }
        }
        if m.shapes.is_empty() {
            return Err(Problem { line: 1, message: "a model needs at least one [[shape]]".into() });
        }
        Ok(m)
    }

    /// The model's mesh. A vertex's `mat` is an index into `self.materials`, its `owner` the part.
    pub fn mesh(&self) -> Mesh {
        let mut mesh = Mesh::default();
        for s in &self.shapes {
            mesh.shape(s, crate::tex::tile(self.materials[s.mat as usize].texture as usize));
        }
        mesh
    }
}
