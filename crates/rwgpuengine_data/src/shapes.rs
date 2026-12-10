//! A model's shape list as it is written (ADR 0029, ADR 0036): its
//! `[[shape]]` tables with the model's `[[group]]`, `[[part]]` and `palettes`,
//! counted out into one list of solids for each palette.
//!
//! Groups, repeats and mirrors become shapes here, so a renderer only ever
//! sees solids. A prism's outline and a loft's sections become fractions of
//! their box, as every other kind's corners are. Problems the schema cannot
//! see (a missing `kind`, an outline whose edges cross, a group or a part that
//! is not there) are reported here, where the list is decoded.

use std::sync::Arc;

use rwgpuengine_core::codes;
use rwgpuengine_core::color::Rgba;
use rwgpuengine_core::diag::{Diagnostic, SourceFile, Span};
use rwgpuengine_core::limits;

use crate::defs::{Axis, PartLink, ShapeDef, ShapeKind, ShapeMore};
use crate::node::{Node, Table};
use crate::schema::{self, Fields};

/// A model's lists: one for each palette, or one when it has none.
pub type ShapeLists = Arc<[Arc<[ShapeDef]>]>;

/// The list a copy is painted with: `palette`, or the copy's turn among the
/// copies of its model (`nth`).
pub fn painted(lists: &ShapeLists, palette: Option<i64>, nth: usize) -> Arc<[ShapeDef]> {
    let k = palette.map_or(nth, |p| p as usize);
    lists[k % lists.len()].clone()
}

/// One `[[part]]`, as written.
struct Part<'a> {
    name: &'a str,
    pivot: [f32; 3],
    axis: Axis,
    parent: Option<(&'a str, Span)>,
}

struct Ctx<'a, 'o> {
    src: &'a SourceFile,
    out: &'o mut dyn FnMut(Diagnostic),
    groups: Vec<(&'a str, &'a Node)>,
    parts: Vec<Part<'a>>,
    /// The middle of the footprint along x and y, where mirrors reflect.
    middle: [f32; 2],
    /// The solids so far, each with the palette place its color comes from.
    shapes: Vec<(ShapeDef, Option<u8>)>,
    palette_len: usize,
    used_parts: u32,
    has_parent: bool,
    failed: bool,
}

/// What a group's placement hands down to the shapes it places.
#[derive(Clone, Copy)]
struct From {
    at: [f32; 3],
    /// Reflections: each a mask, 1 along x and 2 along y.
    mirrors: [u8; 4],
    mirrored: usize,
    part: Option<usize>,
    /// The written table of the top list the shapes come from.
    source: Option<u16>,
    depth: u64,
}

impl Ctx<'_, '_> {
    fn error(&mut self, d: Diagnostic) {
        self.failed = true;
        (self.out)(d);
    }

    fn part(&mut self, name: &str, span: Span) -> Option<usize> {
        let at = self.parts.iter().position(|p| p.name == name);
        if at.is_none() {
            let names: Vec<&str> = self.parts.iter().map(|p| p.name).collect();
            self.error(
                Diagnostic::new(&codes::UNKNOWN_PART, format!("this model has no [[part]] named `{name}`"))
                    .at(self.src, span)
                    .hint(if names.is_empty() {
                        "add a [[part]] with this `name` and its `pivot` beside the shape list".into()
                    } else {
                        format!("its parts are {}", names.join(", "))
                    }),
            );
        }
        at
    }

    /// The part and every part it hangs from, as a shape holds them.
    fn chain(&self, part: usize) -> Vec<PartLink> {
        let mut out = Vec::new();
        let mut at = Some(part);
        while let Some(k) = at {
            let p = &self.parts[k];
            out.push(PartLink { name: p.name.into(), pivot: p.pivot, axis: p.axis });
            at = p.parent.and_then(|(n, _)| self.parts.iter().position(|q| q.name == n));
            if out.len() > self.parts.len() {
                break;
            }
        }
        out
    }

    fn list(&mut self, items: &[Node], from: From) {
        for (i, node) in items.iter().enumerate() {
            let Some(t) = node.as_table() else { continue };
            // A table the schema refused has been reported: nothing is made of it.
            let mut quiet = Vec::new();
            let accepted = schema::Checker { src: self.src, diags: &mut quiet }.table(t, &schema::SHAPE, node.span);
            if !accepted {
                self.failed = true;
                continue;
            }
            let f = Fields::new(t, &schema::SHAPE);
            // Each table is reported once, however many copies it makes.
            let failed_before = std::mem::replace(&mut self.failed, false);
            let source = from.source.unwrap_or(i as u16);
            let at = f.opt_pos("at").unwrap_or([0.0; 3]);
            let step = f.opt_pos("step").unwrap_or([0.0; 3]);
            let repeat = f.int("repeat").max(1) as usize;
            let own = match f.opt_str("mirror").as_deref() {
                Some("x") => &[0u8, 1][..],
                Some("y") => &[0, 2],
                Some("xy") => &[0, 1, 2, 3],
                _ => &[0],
            };
            let part = match t.str("part") {
                Some(name) => self.part(name, t.value_span("part", node.span)),
                None => from.part,
            };
            for k in 0..repeat {
                let k = k as f32;
                let at: [f32; 3] = std::array::from_fn(|a| from.at[a] + at[a] + k * step[a]);
                if let Some(name) = t.str("group") {
                    let Some(group) = self.groups.iter().find(|g| g.0 == name).map(|g| g.1) else {
                        let names: Vec<&str> = self.groups.iter().map(|g| g.0).collect();
                        self.error(
                            Diagnostic::new(
                                &codes::UNKNOWN_GROUP,
                                format!("this model has no [[group]] named `{name}`"),
                            )
                            .at(self.src, t.value_span("group", node.span))
                            .hint(if names.is_empty() {
                                "add a [[group]] with this `name` and its shapes beside the shape list".into()
                            } else {
                                format!("its groups are {}", names.join(", "))
                            }),
                        );
                        break;
                    };
                    if from.depth >= limits::GROUP_DEPTH.value {
                        self.error(
                            Diagnostic::new(
                                &codes::TOO_LARGE,
                                format!(
                                    "groups are placed inside one another more than {} deep here",
                                    limits::GROUP_DEPTH.value
                                ),
                            )
                            .at(self.src, t.value_span("group", node.span))
                            .hint("a group that places itself, directly or through others, never ends"),
                        );
                        break;
                    }
                    let (mirrors, mirrored) = combined(&from, own);
                    let shapes = group.as_table().and_then(|g| g.get("shape")).and_then(Node::as_array).unwrap_or(&[]);
                    let inner = From { at, mirrors, mirrored, part, source: Some(source), depth: from.depth + 1 };
                    self.list(shapes, inner);
                } else if let Some((shape, whole)) = self.solid(t, node.span, at, own, &f) {
                    // A loft made whole by its own mirror along y is not drawn again along y.
                    let own: Vec<u8> = own.iter().copied().filter(|b| !(whole && b & 2 == 2)).collect();
                    let (masks, n) = combined(&from, &own);
                    for mask in &masks[..n] {
                        self.push(&shape, *mask, part, source, f.opt_int("paint").map(|p| p as u8), node, t);
                    }
                }
                if self.failed {
                    break;
                }
            }
            self.failed |= failed_before;
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn push(
        &mut self,
        shape: &ShapeDef,
        mask: u8,
        part: Option<usize>,
        source: u16,
        paint: Option<u8>,
        node: &Node,
        t: &Table,
    ) {
        if self.shapes.len() >= limits::SHAPES_IN_A_MODEL.get() {
            self.error(
                Diagnostic::new(
                    &codes::TOO_LARGE,
                    format!(
                        "this model has more than {} shapes once its groups, repeats and mirrors are counted",
                        limits::SHAPES_IN_A_MODEL.value
                    ),
                )
                .at(self.src, node.span)
                .hint("repeat fewer, or give some of the shapes to a second entity"),
            );
            return;
        }
        if let Some(p) = paint
            && usize::from(p) >= self.palette_len
        {
            let why = if self.palette_len == 0 {
                "the model has no `palettes`".to_string()
            } else {
                format!("its palettes have {} colors", self.palette_len)
            };
            self.error(
                Diagnostic::new(&codes::INVALID_VALUE, format!("`paint = {p}` names no color: {why}"))
                    .at(self.src, t.value_span("paint", node.span))
                    .hint("add `palettes = [[\"#rrggbb\", ...], ...]` beside the list, or use `color`"),
            );
            return;
        }
        let mut s = shape.clone();
        s.source = source;
        let chain = part
            .map(|p| {
                let c = self.chain(p);
                if c.len() >= 2 {
                    self.has_parent = true;
                }
                for link in &c {
                    if &*link.name != "body"
                        && let Some(k) = self.parts.iter().position(|q| q.name == &*link.name)
                        && k < 32
                    {
                        self.used_parts |= 1u32 << k;
                    }
                }
                c
            })
            .unwrap_or_default();
        if mask != 0 || !chain.is_empty() {
            let mut more = s.more.as_deref().cloned().unwrap_or_default();
            more.mirror = mask;
            more.parts = chain;
            s.more = Some(Arc::new(more));
        }
        self.shapes.push((s, paint));
    }

    /// One solid as its table writes it, before repeats and mirrors; and
    /// whether its `mirror` along y made a loft whole.
    fn solid(&mut self, t: &Table, span: Span, at: [f32; 3], own: &[u8], f: &Fields) -> Option<(ShapeDef, bool)> {
        // `kind`, and `size` for every kind with a box, are required, in the schema's words.
        let kind = t.str("kind").and_then(ShapeKind::parse);
        let boxed = kind.is_none_or(|k| !matches!(k, ShapeKind::Prism | ShapeKind::Loft));
        for (key, missing) in [("kind", kind.is_none()), ("size", boxed && !t.has("size"))] {
            if missing {
                let field = schema::SHAPE.fields.iter().find(|x| x.name == key).expect("a key of [[shape]]");
                self.error(
                    Diagnostic::new(&codes::MISSING_KEY, format!("[[shape]] is missing required key `{key}`"))
                        .at(self.src, span)
                        .hint(format!("add `{key} = ...` ({}): {}", field.ty.describe(), field.doc)),
                );
            }
        }
        let kind = kind?;
        if boxed && !t.has("size") {
            return None;
        }
        let mut more = ShapeMore {
            angle: f.num("angle") as f32,
            axis: Axis::parse(&f.str("axis")).unwrap_or_default(),
            glass: f.bool("glass"),
            texture: crate::defs::texture_of(f.opt_str("texture")),
            glow: f.num("glow") as f32,
            ..ShapeMore::default()
        };
        let only = |key: &'static str, which: ShapeKind| (t.has(key) && kind != which).then_some((key, which));
        if let Some((key, which)) = only("outline", ShapeKind::Prism)
            .or(only("depth", ShapeKind::Prism))
            .or(only("sections", ShapeKind::Loft))
            .or(only("top", ShapeKind::Cone))
        {
            self.error(
                Diagnostic::new(
                    &codes::INVALID_VALUE,
                    format!("only a {} has `{key}`, not a {}", which.name(), kind.name()),
                )
                .at(self.src, t.key_span(key, span))
                .hint(format!("remove `{key}`, or make the shape a `{}`", which.name())),
            );
            return None;
        }
        let mut whole = false;
        let (lo, size) = match kind {
            ShapeKind::Prism => {
                let Some(outline) = t.get("outline") else { return self.needs(kind, "outline", span) };
                let corners = pairs(outline);
                let depth = f.num("depth") as f32;
                let (lo, hi) = bounds(&corners);
                let (corners, _) = self.simple(corners, outline.span, "outline")?;
                more.outline = corners
                    .iter()
                    .map(|c| [(c[0] - lo[0]) / (hi[0] - lo[0]), (c[1] - lo[1]) / (hi[1] - lo[1])])
                    .collect();
                ([at[0] + lo[0], at[1], at[2] + lo[1]], [hi[0] - lo[0], depth, hi[1] - lo[1]])
            }
            ShapeKind::Loft => {
                let Some(node) = t.get("sections") else { return self.needs(kind, "sections", span) };
                let mut sections: Vec<(f32, Vec<[f32; 2]>)> = node
                    .as_array()
                    .unwrap_or(&[])
                    .iter()
                    .filter_map(|s| {
                        let items = s.as_array()?;
                        Some((items.first()?.as_num()? as f32, items[1..].iter().map(pair).collect()))
                    })
                    .collect();
                // A mirror along y on the middle line makes each section whole: its half, then
                // that half reflected back, the corners on the line once.
                let mid = self.middle[1] - at[1];
                let on =
                    |r: &Vec<[f32; 2]>| r.first().is_some_and(|p| p[0] == mid) && r.last().is_some_and(|p| p[0] == mid);
                if own.contains(&2) && sections.iter().all(|(_, r)| on(r)) {
                    for (_, ring) in &mut sections {
                        let back: Vec<[f32; 2]> =
                            ring.iter().rev().filter(|p| p[0] != mid).map(|p| [2.0 * mid - p[0], p[1]]).collect();
                        ring.extend(back);
                    }
                    whole = true;
                }
                if sections.windows(2).any(|w| w[1].0 <= w[0].0) {
                    self.error(
                        Diagnostic::new(
                            &codes::INVALID_VALUE,
                            "a loft's sections go along +x, each further than the last",
                        )
                        .at(self.src, node.span)
                        .hint("order the sections by their first number, with no two at one x"),
                    );
                    return None;
                }
                let all: Vec<[f32; 2]> = sections.iter().flat_map(|(_, r)| r.iter().copied()).collect();
                let (lo, hi) = bounds(&all);
                let (x0, x1) = (sections[0].0, sections[sections.len() - 1].0);
                // Each section simple, and all the same way round as the first.
                let mut rings = Vec::new();
                let mut first_way = None;
                for (x, ring) in sections {
                    let (ring, other_way) = self.simple(ring, node.span, "section")?;
                    if *first_way.get_or_insert(other_way) != other_way {
                        self.error(
                            Diagnostic::new(&codes::INVALID_VALUE, "a loft's sections go round different ways")
                                .at(self.src, node.span)
                                .hint("list every section's corners the same way round, starting at the same place"),
                        );
                        return None;
                    }
                    rings.push(((x - x0) / (x1 - x0), ring));
                }
                more.sections = rings
                    .into_iter()
                    .map(|(x, r)| {
                        (
                            x,
                            r.iter()
                                .map(|p| [(p[0] - lo[0]) / (hi[0] - lo[0]), (p[1] - lo[1]) / (hi[1] - lo[1])])
                                .collect(),
                        )
                    })
                    .collect();
                ([at[0] + x0, at[1] + lo[0], at[2] + lo[1]], [x1 - x0, hi[0] - lo[0], hi[1] - lo[1]])
            }
            _ => {
                let size = f.opt_pos("size")?;
                if kind == ShapeKind::Cone {
                    more.top = f.num("top") as f32;
                }
                (at, size)
            }
        };
        if size.iter().any(|v| !(*v > 0.0 && *v <= 64.0)) {
            self.error(
                Diagnostic::new(
                    &codes::INVALID_VALUE,
                    format!("this {} has nothing to fill, or more than 64 cells, along x, y or z", kind.name()),
                )
                .at(self.src, span)
                .hint("a flat outline or section has nothing to fill: give it some width, height and depth"),
            );
            return None;
        }
        let turn = (f.int("turn") / 90) as u8;
        let color = f.opt_color("color").unwrap_or(Rgba::rgb(0x9a, 0xa0, 0xa6));
        let plain = more == ShapeMore { axis: more.axis, ..ShapeMore::default() } && more.angle == 0.0;
        let more = (!plain).then(|| Arc::new(more));
        Some((ShapeDef { kind, at: lo, size, color, turn, more, source: 0 }, whole))
    }

    fn needs<T>(&mut self, kind: ShapeKind, key: &str, span: Span) -> Option<T> {
        self.error(
            Diagnostic::new(&codes::MISSING_KEY, format!("a {} needs `{key}`", kind.name())).at(self.src, span).hint(
                if key == "outline" {
                    "add `outline = [[x, z], ...]`: its corners in cells from `at`"
                } else {
                    "add `sections = [[x, [y, z], ...], ...]`: two sections or more"
                },
            ),
        );
        None
    }

    /// The corners of an outline or a section, counter-clockwise (as written,
    /// or turned round), if no two of its edges cross.
    /// The corners counter-clockwise, and whether they were written the other way.
    fn simple(&mut self, mut ring: Vec<[f32; 2]>, span: Span, what: &str) -> Option<(Vec<[f32; 2]>, bool)> {
        let n = ring.len();
        let edge = |k: usize| (ring[k], ring[(k + 1) % n]);
        let mut bad = None;
        for a in 0..n {
            for b in a + 1..n {
                if b == a + 1 || (a == 0 && b == n - 1) {
                    // Neighbors meet at a corner; they may not double back onto each other.
                    if ring[a] == ring[(a + 1) % n] {
                        bad = Some("two corners in a row are the same point");
                    }
                    continue;
                }
                if crosses(edge(a), edge(b)) {
                    bad = Some("two of its edges cross");
                }
            }
        }
        let area: f64 = (0..n).map(|k| cross(ring[k], ring[(k + 1) % n])).sum();
        if area == 0.0 && bad.is_none() {
            bad = Some("its corners are on one line");
        }
        if let Some(why) = bad {
            self.error(
                Diagnostic::new(&codes::INVALID_VALUE, format!("this {what} is not one simple outline: {why}"))
                    .at(self.src, span)
                    .hint("list the corners in order round the outline, each once, with no edge crossing another"),
            );
            return None;
        }
        if area < 0.0 {
            ring.reverse();
        }
        Some((ring, area < 0.0))
    }
}

/// The reflections a placement hands down, each of `from`'s with each of
/// `own`'s, every mask once.
fn combined(from: &From, own: &[u8]) -> ([u8; 4], usize) {
    let mut masks = [0u8; 4];
    let mut n = 0;
    for a in &from.mirrors[..from.mirrored] {
        for b in own {
            if n < 4 && !masks[..n].contains(&(a ^ b)) {
                masks[n] = a ^ b;
                n += 1;
            }
        }
    }
    (masks, n)
}

fn pair(n: &Node) -> [f32; 2] {
    let v = |k: usize| n.as_array().and_then(|a| a.get(k)).and_then(Node::as_num).unwrap_or(0.0) as f32;
    [v(0), v(1)]
}

fn pairs(n: &Node) -> Vec<[f32; 2]> {
    n.as_array().unwrap_or(&[]).iter().map(pair).collect()
}

fn bounds(points: &[[f32; 2]]) -> ([f32; 2], [f32; 2]) {
    let mut lo = [f32::INFINITY; 2];
    let mut hi = [f32::NEG_INFINITY; 2];
    for p in points {
        for k in 0..2 {
            lo[k] = lo[k].min(p[k]);
            hi[k] = hi[k].max(p[k]);
        }
    }
    (lo, hi)
}

fn cross(a: [f32; 2], b: [f32; 2]) -> f64 {
    f64::from(a[0]) * f64::from(b[1]) - f64::from(b[0]) * f64::from(a[1])
}

/// Do two edges that share no corner touch?
fn crosses((a, b): ([f32; 2], [f32; 2]), (c, d): ([f32; 2], [f32; 2])) -> bool {
    let side = |p: [f32; 2], q: [f32; 2], r: [f32; 2]| {
        let v = (f64::from(q[0]) - f64::from(p[0])) * (f64::from(r[1]) - f64::from(p[1]))
            - (f64::from(q[1]) - f64::from(p[1])) * (f64::from(r[0]) - f64::from(p[0]));
        v.partial_cmp(&0.0).map_or(0, |o| o as i8)
    };
    let within = |p: [f32; 2], q: [f32; 2], r: [f32; 2]| {
        r[0] >= p[0].min(q[0]) && r[0] <= p[0].max(q[0]) && r[1] >= p[1].min(q[1]) && r[1] <= p[1].max(q[1])
    };
    let (d1, d2, d3, d4) = (side(c, d, a), side(c, d, b), side(a, b, c), side(a, b, d));
    if d1 * d2 < 0 && d3 * d4 < 0 {
        return true;
    }
    (d1 == 0 && within(c, d, a))
        || (d2 == 0 && within(c, d, b))
        || (d3 == 0 && within(a, b, c))
        || (d4 == 0 && within(a, b, d))
}

/// A model's lists, from the table that holds its `shape` list (a prefab
/// file, or an entity that writes its own): `None` when the list is empty, or
/// when the schema refused the table or a problem was reported here.
pub(crate) fn decode(t: &Table, src: &SourceFile, out: &mut dyn FnMut(Diagnostic)) -> Option<ShapeLists> {
    let items = t.get("shape")?.as_array()?;
    if items.is_empty() {
        return None;
    }
    let tables = |key: &str| t.get(key).and_then(Node::as_array).unwrap_or(&[]);
    // What the schema refused has been reported: no list is made of a model with it.
    let mut quiet = Vec::new();
    let mut checker = schema::Checker { src, diags: &mut quiet };
    let palettes_ok =
        t.get("palettes").is_none_or(|n| checker.value(n, &schema::Ty::Palettes(&limits::MODEL_TABLES), "palettes"));
    let parts_ok = tables("part").iter().all(|n| n.as_table().is_some_and(|p| checker.table(p, &schema::PART, n.span)));
    let groups_ok = tables("group").iter().all(|n| n.as_table().is_some_and(|g| g.str("name").is_some()));
    if !(palettes_ok && parts_ok && groups_ok) {
        return None;
    }
    let groups: Vec<(&str, &Node)> =
        tables("group").iter().filter_map(|g| Some((g.as_table()?.str("name")?, g))).collect();
    let mut parts = Vec::new();
    for node in tables("part") {
        let Some(p) = node.as_table() else { continue };
        let f = Fields::new(p, &schema::PART);
        parts.push(Part {
            name: p.str("name")?,
            pivot: f.opt_pos("pivot").unwrap_or([0.0; 3]),
            axis: Axis::parse(&f.str("axis")).unwrap_or(Axis::Y),
            parent: p.str("parent").map(|n| (n, p.value_span("parent", node.span))),
        });
    }
    let palettes: Vec<Vec<Rgba>> = tables("palettes")
        .iter()
        .map(|p| p.as_array().unwrap_or(&[]).iter().filter_map(|c| c.as_str().and_then(Rgba::parse_hex)).collect())
        .collect();
    let [fw, fh] = Fields::new(t, &schema::ENTITY).cell("footprint");
    let mut ctx = Ctx {
        src,
        out,
        groups,
        parts,
        middle: [fw.max(1) as f32 / 2.0, fh.max(1) as f32 / 2.0],
        shapes: Vec::new(),
        palette_len: palettes.first().map_or(0, Vec::len),
        used_parts: 0,
        has_parent: false,
        failed: false,
    };
    // Every parent is a part, and no part hangs from itself through others.
    for k in 0..ctx.parts.len() {
        if let Some((name, span)) = ctx.parts[k].parent {
            if ctx.part(name, span).is_none() {
                continue;
            }
            if ctx.chain(k).len() > ctx.parts.len() {
                ctx.error(
                    Diagnostic::new(
                        &codes::INVALID_VALUE,
                        format!("the part `{}` hangs from itself", ctx.parts[k].name),
                    )
                    .at(src, span)
                    .hint("each part hangs from one nearer the body; the first hangs from none"),
                );
            }
        }
    }
    let parents_failed = std::mem::replace(&mut ctx.failed, false);
    let top = From { at: [0.0; 3], mirrors: [0; 4], mirrored: 1, part: None, source: None, depth: 1 };
    ctx.list(items, top);
    if !parents_failed
        && !ctx.failed
        && ctx.has_parent
        && ctx.used_parts.count_ones() >= limits::SKELETON_BONES.value as u32
    {
        let mut seen = 0u32;
        let mut span = Span::default();
        for (i, node) in tables("part").iter().enumerate() {
            if i < 32 && (ctx.used_parts & (1u32 << i)) != 0 {
                seen += 1;
                if seen == limits::SKELETON_BONES.value as u32 {
                    span = node.span;
                    break;
                }
            }
        }
        ctx.error(
            Diagnostic::new(
                &codes::TOO_LARGE,
                format!("this skeleton has more than {} bones (`body` plus 15 parts)", limits::SKELETON_BONES.value),
            )
            .at(src, span)
            .hint("keep a model with `parent` parts to at most 15 parts (16 bones with `body`), or drop `parent`"),
        );
    }
    if parents_failed || ctx.failed || ctx.shapes.is_empty() {
        return None;
    }
    let painted = |colors: Option<&Vec<Rgba>>| -> Arc<[ShapeDef]> {
        ctx.shapes
            .iter()
            .map(|(s, paint)| match (paint, colors) {
                (Some(p), Some(c)) => ShapeDef { color: c[usize::from(*p)], ..s.clone() },
                _ => s.clone(),
            })
            .collect()
    };
    let lists: Vec<Arc<[ShapeDef]>> =
        if palettes.is_empty() { vec![painted(None)] } else { palettes.iter().map(|p| painted(Some(p))).collect() };
    Some(lists.into())
}
