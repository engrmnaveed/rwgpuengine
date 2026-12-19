//! JSON views of the world and its events (what `rwgpu inspect` prints).

use rwgpuengine_core::hash;
use rwgpuengine_core::json::Json;
use rwgpuengine_data::PropValue;

use crate::events::Event;
use crate::world::{Entity, World};

/// Whole numbers print as integers (`[3, 4, 0]`), others as floats.
pub fn num(v: f32) -> Json {
    if v.fract() == 0.0 && v.abs() < 1e9 { Json::Int(v as i64) } else { Json::from(v) }
}

pub fn vec_json(v: &[f32]) -> Json {
    Json::Arr(v.iter().map(|x| num(*x)).collect())
}

pub fn prop_json(v: &PropValue) -> Json {
    match v {
        PropValue::Bool(b) => Json::Bool(*b),
        PropValue::Int(i) => Json::Int(*i),
        PropValue::Float(f) => Json::Float(*f),
        PropValue::Str(s) => Json::Str(s.clone()),
    }
}

/// One entity with every component it has. Absent components are omitted.
#[cold]
#[inline(never)]
pub fn entity_json(world: &World, e: &Entity) -> Json {
    let mut j = Json::object()
        .with("id", e.id)
        .with("name", e.name.clone())
        .with("prefab", e.prefab.clone())
        .with("enabled", e.enabled)
        .with("pos", vec_json(&e.pos))
        .with("cell", e.cell())
        .with("solid", e.solid);
    if e.footprint != [1, 1] {
        j.set("footprint", e.footprint);
        j.set("cells", Json::Arr(e.cells().into_iter().map(Json::from).collect()));
    }
    if e.turn != 0 {
        j.set("turn", e.turn as u32 * 90);
    }
    // A free thing (ADR 0035): its point in metres, printed as the shortest
    // text that reads back as the same number, its heading and its body.
    if let Some(f) = &e.free {
        j.set("at", Json::Arr(f.at.iter().map(|v| Json::from(*v)).collect()));
        j.set("heading", f.heading);
        j.set("radius", f.radius);
    }
    // A body (ADR 0038): how it moves, and what it is.
    if let Some(b) = &e.body {
        let pair = |v: [f64; 2]| Json::Arr(v.iter().map(|x| Json::from(*x)).collect());
        let mut body = Json::object()
            .with("velocity", pair(b.moved_velocity))
            .with("speed", b.speed())
            .with("mass", b.def.mass)
            .with("bounce", b.def.bounce);
        if let Some(size) = b.def.size() {
            body.set("length", size[0]);
            body.set("width", size[1]);
        }
        match &b.drive {
            Some(d) => {
                body.set("throttle", b.wish[0]);
                body.set("steering", b.wish[1]);
                body.set(
                    "drive",
                    Json::object()
                        .with("power", d.power)
                        .with("brake", d.brake)
                        .with("top", d.top)
                        .with("reverse", d.reverse)
                        .with("steer", d.steer)
                        .with("grip", d.grip)
                        .with("drag", d.drag),
                );
            }
            None => body.set("wants", pair(b.wish)),
        }
        j.set("body", body);
    }
    if e.pushable {
        j.set("pushable", true);
    }
    if let Some(t) = &e.tile {
        j.set("tile", Json::object().with("color", t.color.to_hex()));
    }
    if let Some(b) = &e.block {
        let mut bj = Json::object().with("color", b.color.to_hex());
        if b.top != b.color {
            bj.set("top", b.top.to_hex());
        }
        j.set("block", bj.with("height", num(b.height)));
    }
    if let Some(list) = e.shapes.and_then(|n| world.shapes.get(n as usize)) {
        let shapes: Vec<Json> = list
            .iter()
            .map(|s| {
                let mut j = Json::object()
                    .with("kind", s.kind.name())
                    .with("at", vec_json(&s.at))
                    .with("size", vec_json(&s.size))
                    .with("color", s.color.to_hex())
                    .with("turn", s.turn as u32 * 90);
                // What ADR 0036 added, only where a shape has it: as counted out, a solid each.
                let m = s.more();
                if m.angle != 0.0 {
                    j.set("angle", num(m.angle));
                    j.set("axis", rwgpuengine_data::schema::AXES[m.axis as usize]);
                }
                if m.top != 0.0 {
                    j.set("top", num(m.top));
                }
                if m.mirror != 0 {
                    j.set("mirror", rwgpuengine_data::schema::MIRRORS[usize::from(m.mirror) - 1]);
                }
                if m.glass {
                    j.set("glass", true);
                }
                if let Some(part) = m.parts.first() {
                    j.set("part", &*part.name);
                }
                j
            })
            .collect();
        j.set("shape", shapes);
    }
    if let Some(s) = &e.sprite {
        j.set(
            "sprite",
            Json::object()
                .with("shape", s.shape.name())
                .with("color", s.color.to_hex())
                .with("size", vec_json(&s.size))
                .with("offset", vec_json(&s.offset)),
        );
    }
    if let Some(m) = &e.mover {
        j.set("mover", Json::object().with("step_frames", m.step_frames).with("cooldown", m.cooldown));
    }
    if let Some(p) = &e.patrol {
        let path: Vec<Json> = p.def.path.iter().map(|c| Json::from(*c)).collect();
        j.set(
            "patrol",
            Json::object()
                .with("path", path)
                .with("step_frames", p.def.step_frames)
                .with("mode", p.def.mode.name())
                .with("next", p.def.path.get(p.target).copied())
                .with("timer", p.timer),
        );
    }
    if let Some(w) = &e.wander {
        let area = w.def.area.map(|[a, b]| Json::Arr(vec![Json::from(a), Json::from(b)]));
        j.set(
            "wander",
            Json::object().with("step_frames", w.def.step_frames).with("area", area).with("timer", w.timer),
        );
    }
    if let Some(t) = &e.trigger {
        let occ: Vec<Json> = t.occupants.iter().map(|id| Json::from(label(world, *id))).collect();
        j.set(
            "trigger",
            Json::object()
                .with("on_enter", t.def.on_enter.as_str())
                .with("on_exit", t.def.on_exit.as_str())
                .with("only", t.def.only.clone())
                .with("occupied_by", occ),
        );
    }
    if let Some(l) = &e.label {
        j.set(
            "label",
            Json::object()
                .with("text", l.text.as_str())
                .with("shown", e.label_text())
                .with("color", l.color.to_hex())
                .with("scale", l.scale)
                .with("offset", vec_json(&l.offset)),
        );
    }
    if let Some(p) = &e.screen_pos {
        j.set("screen_pos", vec_json(p));
    }
    #[cfg(feature = "city")]
    if let Some(r) = e.road {
        j.set("road", Json::object().with("speed", u32::from(r.speed)));
    }
    let mut props = Json::object();
    for (k, v) in &e.props {
        props.set(k, prop_json(v));
    }
    j.set("props", props);
    if !e.counts.is_empty() {
        let mut counts = Json::object();
        for (k, p) in &e.counts {
            counts.set(k, p.as_str());
        }
        j.set("counts", counts);
    }
    if !e.allow.is_empty() {
        j.set("allow", Json::Arr(e.allow.iter().map(Json::from).collect()));
    }
    j
}

fn label(world: &World, id: u32) -> String {
    world.get(id).map_or_else(|| format!("#{id}"), Entity::label)
}

pub fn event_json(world: &World, e: &Event) -> Json {
    let mut j = Json::object().with("frame", e.frame).with("kind", e.kind.name());
    j.set("entity", e.entity.map(|id| label(world, id)));
    if let Some(o) = e.other {
        j.set("other", label(world, o));
    }
    j.set("message", e.message.as_str());
    if let Json::Obj(entries) = &e.data {
        for (k, v) in entries {
            if k != "signal" || e.signal.is_some() {
                j.set(k, v.clone());
            }
        }
    }
    j
}

/// The ground for `inspect`: size, and for terrain maps the map rows and the
/// terrain legend. `None` without a ground.
pub fn ground_json(world: &World) -> Json {
    let Some(g) = &world.ground else { return Json::Null };
    let mut j = Json::object().with("size", g.size);
    if g.has_map {
        let terrains: Vec<Json> = g
            .terrains
            .iter()
            .map(|t| {
                Json::object()
                    .with("char", t.ch.to_string())
                    .with("name", t.name.as_str())
                    .with("build", t.build)
                    .with("color", t.color.to_hex())
            })
            .collect();
        j.set("map", Json::Arr(g.rows().into_iter().map(Json::from).collect()));
        j.set("terrain", terrains);
    }
    j
}

/// The `[district]` layout for `inspect`: streets (grid E-W north-to-south,
/// grid N-S west-to-east, plus bent `[[road]]`s), lots (doors, zones, facing),
/// kerbside posts, traffic lanes and crossings. `Json::Null` without a district.
#[cold]
#[inline(never)]
pub fn district_json(world: &World) -> Json {
    #[cfg(not(feature = "district"))]
    {
        let _ = world;
        Json::Null
    }
    #[cfg(feature = "district")]
    {
        let Some(d) = &world.district else { return Json::Null };
        let def = &d.def;
        let pitch = def.pitch();
        let size = d.size();
        let pair_f = |v: [f64; 2]| Json::Arr(vec![Json::from(v[0]), Json::from(v[1])]);
        let pair_u = |v: [u32; 2]| Json::Arr(vec![Json::from(v[0]), Json::from(v[1])]);
        let mut streets = Vec::with_capacity((def.blocks[1] + 1 + def.blocks[0] + 1) as usize);
        for iy in 0..=def.blocks[1] {
            streets.push(
                Json::object()
                    .with("axis", "ew")
                    .with("index", iy)
                    .with("at", f64::from(iy) * pitch[1])
                    .with("name", def.ew_street_name(iy).map(str::to_string)),
            );
        }
        for ix in 0..=def.blocks[0] {
            streets.push(
                Json::object()
                    .with("axis", "ns")
                    .with("index", ix)
                    .with("at", f64::from(ix) * pitch[0])
                    .with("name", def.ns_street_name(ix).map(str::to_string)),
            );
        }
        let roads: Vec<Json> = def
            .roads
            .iter()
            .map(|r| {
                let pts: Vec<Json> =
                    r.points.iter().filter_map(|&pi| def.points.get(pi)).map(|p| pair_f(p.at)).collect();
                Json::object()
                    .with("name", r.name.as_str())
                    .with("width", r.width)
                    .with("pavement", r.pavement)
                    .with("points", pts)
            })
            .collect();
        let lots: Vec<Json> = d
            .lots
            .iter()
            .enumerate()
            .map(|(i, l)| {
                Json::object()
                    .with("id", i as u32)
                    .with("block", pair_u(l.block))
                    .with("index", l.index)
                    .with("zone", l.zone.name())
                    .with("floors", u32::from(l.floors))
                    .with("facing", u32::from(l.facing))
                    .with("door", pair_f(l.door))
                    .with("lo", pair_f(l.lo))
                    .with("hi", pair_f(l.hi))
            })
            .collect();
        let posts: Vec<Json> = d
            .posts
            .iter()
            .map(|p| {
                let kind = match p.kind {
                    rwgpuengine_data::district::PostKind::Lamp => "lamp",
                    rwgpuengine_data::district::PostKind::Tree => "tree",
                };
                Json::object()
                    .with("block", pair_u(p.block))
                    .with("index", p.index)
                    .with("kind", kind)
                    .with("at", pair_f(p.at))
                    .with("radius", p.radius)
            })
            .collect();
        let lanes: Vec<Json> = d
            .lanes
            .iter()
            .map(|l| {
                Json::object()
                    .with("id", l.id)
                    .with("from", pair_f(l.from))
                    .with("to", pair_f(l.to))
                    .with("heading", l.heading)
                    .with("length", l.length)
                    .with("phase", u32::from(l.phase))
                    .with("bent", l.bent)
                    .with("end_crossing", if l.end_crossing == u32::MAX { None } else { Some(l.end_crossing) })
                    .with("back", if l.back == u32::MAX { None } else { Some(l.back) })
            })
            .collect();
        let crossings: Vec<Json> = d
            .crossings
            .iter()
            .map(|c| {
                Json::object()
                    .with("id", c.id)
                    .with("at", pair_f(c.at))
                    .with("out", Json::Arr(c.out.iter().map(|&id| Json::from(id)).collect()))
            })
            .collect();
        let mut out = Json::object()
            .with("name", def.name.as_str())
            .with("seed", def.seed)
            .with("blocks", pair_u(def.blocks))
            .with("block", pair_f(def.block))
            .with("street", def.street)
            .with("pavement", def.pavement)
            .with("pitch", pair_f(pitch))
            .with("size", pair_f(size))
            .with("streets", streets)
            .with("roads", roads)
            .with("lots", lots);
        if !d.empty_lots.is_empty() {
            let empty: Vec<Json> = d
                .empty_lots
                .iter()
                .map(|l| {
                    Json::object()
                        .with("name", l.name.as_str())
                        .with("block", pair_u(l.block))
                        .with("index", l.index)
                        .with("facing", u32::from(l.facing))
                        .with("door", pair_f(l.door))
                        .with("lo", pair_f(l.lo))
                        .with("hi", pair_f(l.hi))
                })
                .collect();
            out.set("empty_lots", empty);
        }
        out.with("posts", posts).with("lanes", lanes).with("crossings", crossings)
    }
}

/// The derived city road graph for `inspect --network` (ADR 0046).
/// Returns `Json::Null` when no enabled `road` prefabs exist in the world.
#[cold]
#[inline(never)]
pub fn network_json(world: &World) -> Json {
    #[cfg(not(feature = "city"))]
    {
        let _ = world;
        Json::Null
    }
    #[cfg(feature = "city")]
    {
        let net = world.network();
        if net.is_empty()
            && world.city_lots().is_empty()
            && world.population().stats() == crate::PopulationStats::default()
        {
            return Json::Null;
        }
        let nodes: Vec<Json> = net
            .nodes
            .iter()
            .enumerate()
            .map(|(id, n)| {
                Json::object()
                    .with("id", id as u32)
                    .with("cell", n.cell)
                    .with("edges", n.edges().iter().copied().map(Json::from).collect::<Vec<_>>())
                    .with("out_lanes", n.out_lanes().iter().copied().map(Json::from).collect::<Vec<_>>())
                    .with("signal", n.signal)
                    .with("component", n.component)
            })
            .collect();
        let edges: Vec<Json> = net
            .edges
            .iter()
            .enumerate()
            .map(|(id, e)| {
                Json::object()
                    .with("id", id as u32)
                    .with("a", e.a)
                    .with("b", e.b)
                    .with("cells", e.cells)
                    .with("length_m", f64::from(e.cells) * net.cell_m)
                    .with("speed_kmh", u32::from(e.speed_kmh))
                    .with("horizontal", e.horizontal)
                    .with("lanes", vec![Json::from(e.lane_ab), Json::from(e.lane_ba)])
            })
            .collect();
        let lanes: Vec<Json> = net
            .lanes
            .iter()
            .enumerate()
            .map(|(id, l)| {
                Json::object()
                    .with("id", id as u32)
                    .with("start", l.key.start)
                    .with("dir", l.key.dir_name())
                    .with("edge", l.edge)
                    .with("from", l.from)
                    .with("to", l.to)
                    .with("cells", l.cells)
                    .with("length_m", l.length_m)
                    .with("speed_kmh", u32::from(l.speed_kmh))
            })
            .collect();
        let components: Vec<Json> = net
            .components_summary()
            .into_iter()
            .map(|c| Json::object().with("id", c.id).with("nodes", c.nodes).with("edges", c.edges))
            .collect();
        let mut out = Json::object()
            .with("cell_m", net.cell_m)
            .with("road_cells", net.road_cells)
            .with("version", net.version)
            .with("node_count", net.nodes.len())
            .with("signal_count", net.signal_count())
            .with("edge_count", net.edges.len())
            .with("lane_count", net.lanes.len())
            .with("component_count", net.component_count)
            .with("components", components)
            .with("nodes", nodes)
            .with("edges", edges)
            .with("lanes", lanes);
        let lots = world.city_lots();
        let people = world.population().stats();
        if !lots.is_empty() || people != crate::PopulationStats::default() {
            let mut zones = Json::object();
            use crate::CityZone::*;
            for (key, zone) in [("homes", Homes), ("shops", Shops), ("works", Works), ("parks", Park)] {
                zones.set(key, Json::Arr((0..=3).map(|level| Json::from(lots.count(zone, level))).collect()));
            }
            out.set("lots_by_level", zones);
            out.set(
                "population",
                Json::object()
                    .with("residents", people.residents)
                    .with("jobs", people.jobs)
                    .with("workers", people.workers)
                    .with("employed", people.employed)
                    .with("at_work", people.at_work)
                    .with("waiting", people.waiting)
                    .with("walking", people.walking)
                    .with("driving", people.driving)
                    .with("timed", people.timed)
                    .with("trucks", people.trucks)
                    .with("deliveries", people.deliveries),
            );
        }
        let ct = world.city_traffic();
        if !ct.is_pristine() {
            let s = ct.stats;
            let audit = ct.audit(net);
            out.set(
                "traffic",
                Json::object()
                    .with("driving", ct.driving())
                    .with("timed", ct.timed_count())
                    .with("drawn_cap", ct.drawn_cap)
                    .with("arrived", s.arrived)
                    .with("timed_arrived", s.timed_arrived)
                    .with("turns", s.turns)
                    .with("rerouted", s.rerouted)
                    .with("evicted", s.evicted)
                    .with("stranded", s.stranded)
                    .with("red_light_entries", audit.red_light_entries)
                    .with("overlapping", audit.overlapping)
                    .with("out_of_lane", audit.out_of_lane)
                    .with("on_removed_segment", audit.on_removed_segment),
            );
        }
        out
    }
}

/// A single A* route query for `inspect --route FROM:TO` (ADR 0047).
#[cold]
#[inline(never)]
#[cfg(feature = "city")]
pub fn route_json(world: &World, from: [i32; 2], to: [i32; 2]) -> Json {
    let net = world.network();
    if net.is_empty() {
        return Json::object()
            .with("found", false)
            .with("from", from)
            .with("to", to)
            .with("reason", "no enabled road prefabs in this scene");
    }
    let Some(from_node) = net.resolve_cell(from) else {
        return Json::object()
            .with("found", false)
            .with("from", from)
            .with("to", to)
            .with("reason", format!("start cell {:?} is not on or beside a road", from));
    };
    let Some(to_node) = net.resolve_cell(to) else {
        return Json::object()
            .with("found", false)
            .with("from", from)
            .with("to", to)
            .with("reason", format!("goal cell {:?} is not on or beside a road", to));
    };
    let mut router = crate::Router::new();
    let (outcome, _) = router.route_nodes(net, from_node, to_node, usize::MAX);
    match outcome {
        crate::RouteOutcome::Found(r) => {
            let mut path = Vec::with_capacity(r.lanes.len() + 1);
            path.push(Json::from(r.from_cell));
            let lanes: Vec<Json> = r
                .lanes
                .iter()
                .map(|&lid| {
                    let l = &net.lanes[lid as usize];
                    path.push(Json::from(net.nodes[l.to as usize].cell));
                    Json::object()
                        .with("id", lid)
                        .with("start", l.key.start)
                        .with("dir", l.key.dir_name())
                        .with("edge", l.edge)
                        .with("from", l.from)
                        .with("to", l.to)
                        .with("cells", l.cells)
                        .with("length_m", l.length_m)
                        .with("speed_kmh", u32::from(l.speed_kmh))
                        .with("travel_cost", l.travel_cost)
                })
                .collect();
            Json::object()
                .with("found", true)
                .with("from", from)
                .with("to", to)
                .with("from_node", r.from_node)
                .with("to_node", r.to_node)
                .with("from_cell", r.from_cell)
                .with("to_cell", r.to_cell)
                .with("cost", r.cost)
                .with("cells", r.cells)
                .with("distance_m", r.distance_m)
                .with("travel_seconds", r.travel_seconds)
                .with("nodes_expanded", r.nodes_expanded)
                .with("lanes", lanes)
                .with("path", path)
        }
        crate::RouteOutcome::NoRoute => Json::object()
            .with("found", false)
            .with("from", from)
            .with("to", to)
            .with("from_node", from_node)
            .with("to_node", to_node)
            .with("from_cell", net.nodes[from_node as usize].cell)
            .with("to_cell", net.nodes[to_node as usize].cell)
            .with("reason", "no connected road path between these cells"),
        crate::RouteOutcome::Cut => Json::object()
            .with("found", false)
            .with("from", from)
            .with("to", to)
            .with("reason", "route search cut by node limit"),
    }
}

/// Summary fields shared by `run` and `inspect`. `event_counts` is every
/// event that happened, written or not; `events_omitted` (counted, not
/// written: over a step's budget, ADR 0027) and `events_dropped` (written,
/// then dropped from a full log) are there only when they are not zero.
pub fn world_summary(world: &World) -> Json {
    let by_kind = |counts: Vec<(crate::EventKind, u64)>| {
        let mut j = Json::object();
        for (k, n) in counts {
            j.set(k.name(), n);
        }
        j
    };
    let mut out = Json::object()
        .with("frame", world.frame)
        .with("seed", world.seed)
        .with("state_hash", hash::hex(world.state_hash()))
        .with("entities", world.entities.len())
        .with("enabled", world.entities.iter().filter(|e| e.enabled).count())
        .with("event_counts", by_kind(world.events.counts()));
    let omitted = world.events.omitted();
    if !omitted.is_empty() {
        out.set("events_omitted", by_kind(omitted));
    }
    if world.events.dropped() > 0 {
        out.set("events_dropped", world.events.dropped());
    }
    out
}
