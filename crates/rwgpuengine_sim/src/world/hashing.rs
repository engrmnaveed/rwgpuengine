//! The state hash: every field of the simulation's state, one by one.

use rwgpuengine_core::hash::Hasher64;
use rwgpuengine_data::PropValue;

use super::World;

impl World {
    /// Hash of the full simulation state. Equal hashes mean equal worlds:
    /// the cheap way to compare runs across machines and builds.
    pub fn state_hash(&self) -> u64 {
        let mut h = Hasher64::new();
        h.u64(self.frame).u64(self.seed);
        let (s, inc) = self.rng.state();
        h.u64(s).u64(inc);
        // A terrain map is part of the world (plain ground is not, so older
        // scenes keep their hashes).
        if let Some(g) = self.ground.as_ref().filter(|g| g.has_map) {
            h.u8(0xA0).i64(g.size[0] as i64).i64(g.size[1] as i64).bytes(&g.cells);
            for t in &g.terrains {
                h.str(&t.name).bool(t.build);
            }
        }
        // Metres a cell, where it is not 1 (older scenes keep their hashes).
        if self.cell != 1.0 {
            h.u8(0xA2).f64(self.cell);
        }
        // Active background music track (only when set; older scenes keep their hashes).
        if let Some(m) = &self.music {
            h.u8(0xA7).str(m);
        }
        // The district plan and derived counts (only in scenes with `[district]`).
        #[cfg(feature = "district")]
        if let Some(d) = &self.district {
            h.u8(0xA5).u64(d.hash).u64(d.lots.len() as u64).u64(d.posts.len() as u64).u64(d.lanes.len() as u64);
        }
        // Street traffic state (only in scenes with `[traffic]`).
        #[cfg(feature = "district")]
        if let Some(t) = &self.traffic {
            let (ts, tinc) = t.rng.state();
            h.u8(0xA6)
                .u64(ts)
                .u64(tinc)
                .u64(t.stats.crossed)
                .u64(t.stats.people_crossed)
                .u64(t.stats.handovers)
                .u64(t.cars.len() as u64)
                .u64(t.people.len() as u64);
            for c in &t.cars {
                h.u32(c.lane).f64(c.s).f64(c.v).u32(c.next).u32(c.handed_over.unwrap_or(u32::MAX));
                if c.handed_over.is_some() {
                    h.u32(u32::from(c.still_steps));
                }
            }
            for p in &t.people {
                h.u32(p.lane).f64(p.s).f64(p.v).u32(p.next).u32(p.handed_over.unwrap_or(u32::MAX));
                if p.handed_over.is_some() {
                    h.u32(u32::from(p.still_steps));
                }
            }
            if t.return_in_people || t.return_cursor != 0 {
                h.u8(0xA8).bool(t.return_in_people).u64(t.return_cursor as u64);
            }
        }
        // City route queue state (only when active/non-default; ADR 0047).
        #[cfg(feature = "city")]
        if !self.route_queue.is_pristine() {
            let rq = &self.route_queue;
            h.u8(0xA9)
                .u64(rq.budget_per_step as u64)
                .u64(rq.next_ticket)
                .u64(rq.solved_total)
                .u64(rq.pending.len() as u64);
            for req in &rq.pending {
                h.u64(req.ticket.0)
                    .i64(i64::from(req.from[0]))
                    .i64(i64::from(req.from[1]))
                    .i64(i64::from(req.to[0]))
                    .i64(i64::from(req.to[1]));
            }
            h.u64(rq.ready.len() as u64);
            for (ticket, outcome) in &rq.ready {
                h.u64(ticket.0);
                match outcome {
                    super::routes::RouteOutcome::Found(r) => {
                        h.u8(1).i64(r.cost).u32(r.cells).u64(r.keys.len() as u64);
                        for k in &r.keys {
                            h.i64(i64::from(k.start[0])).i64(i64::from(k.start[1])).u8(k.dir);
                        }
                    }
                    super::routes::RouteOutcome::NoRoute => {
                        h.u8(2);
                    }
                    super::routes::RouteOutcome::Cut => {
                        h.u8(3);
                    }
                }
            }
        }
        // Routed city traffic state (only when active/non-default; ADR 0048).
        #[cfg(feature = "city")]
        if !self.city_traffic.is_pristine() {
            h.u8(0xAA);
            self.city_traffic.hash_into(&mut h);
        }
        #[cfg(feature = "city")]
        {
            if !self.city_lots.is_pristine() {
                h.u8(0xAB);
                self.city_lots.hash_into(&mut h);
            }
            self.population.hash_into(&mut h);
            if let Some(hour) = self.city_hour {
                h.u8(0xAD).f64(hour);
            }
        }
        // The shape lists, each once (none in a scene without shapes, so
        // older scenes keep their hashes); an entity then says which is its.
        if !self.shapes.is_empty() {
            h.u8(0xA1).u64(self.shapes.len() as u64);
            for list in &self.shapes {
                h.u64(list.len() as u64);
                for s in list.iter() {
                    h.u8(s.kind as u8).u8(s.turn).bytes(&[s.color.r, s.color.g, s.color.b, s.color.a]);
                    for v in s.at.iter().chain(&s.size) {
                        h.f32(*v);
                    }
                    // What ADR 0036 added, only on a shape that has it.
                    if let Some(m) = &s.more {
                        h.u8(0xA3).f32(m.angle).u8(m.axis as u8).f32(m.top).u8(m.mirror).bool(m.glass);
                        h.u64(m.outline.len() as u64);
                        for c in &m.outline {
                            h.f32(c[0]).f32(c[1]);
                        }
                        h.u64(m.sections.len() as u64);
                        for (x, ring) in &m.sections {
                            h.f32(*x).u64(ring.len() as u64);
                            for c in ring {
                                h.f32(c[0]).f32(c[1]);
                            }
                        }
                        h.u64(m.parts.len() as u64);
                        for p in &m.parts {
                            h.bytes(p.name.as_bytes()).u8(0).u8(p.axis as u8);
                            for v in p.pivot {
                                h.f32(v);
                            }
                        }
                        // The look's (ADR 0037), only on a shape that has it.
                        if m.texture != 0 || m.glow != 0.0 {
                            h.u8(0xA4).u8(m.texture).f32(m.glow);
                        }
                    }
                }
            }
        }
        for e in &self.entities {
            h.u32(e.id).bool(e.enabled).bool(e.solid);
            if e.pushable {
                h.u8(10);
            }
            if e.footprint != [1, 1] {
                h.u8(11).i64(e.footprint[0] as i64).i64(e.footprint[1] as i64);
            }
            h.f32(e.pos[0]).f32(e.pos[1]).f32(e.pos[2]);
            if let Some(t) = &e.tile {
                h.u8(1).bytes(&[t.color.r, t.color.g, t.color.b, t.color.a]);
            }
            if let Some(b) = &e.block {
                h.u8(2).bytes(&[b.color.r, b.color.g, b.color.b, b.color.a]).f32(b.height);
                if b.top != b.color {
                    h.u8(12).bytes(&[b.top.r, b.top.g, b.top.b, b.top.a]);
                }
            }
            if let Some(s) = &e.sprite {
                h.u8(3).bytes(&[s.color.r, s.color.g, s.color.b, s.color.a]).f32(s.size[0]).f32(s.size[1]);
            }
            if let Some(m) = &e.mover {
                h.u8(4).u32(m.cooldown);
            }
            if let Some(p) = &e.patrol {
                h.u8(5).u64(p.target as u64).i64(p.dir as i64).u32(p.timer);
            }
            if let Some(w) = &e.wander {
                h.u8(6).u32(w.timer);
            }
            if let Some(t) = &e.trigger {
                h.u8(7).u64(t.occupants.len() as u64);
                for o in &t.occupants {
                    h.u32(*o);
                }
            }
            if let Some(l) = &e.label {
                h.u8(8).str(&l.text).bytes(&[l.color.r, l.color.g, l.color.b, l.color.a]).u32(l.scale);
            }
            if let Some([x, y]) = e.screen_pos {
                h.u8(9).f32(x).f32(y);
            }
            if let Some(list) = e.shapes {
                h.u8(13).u32(list);
            }
            if e.turn != 0 {
                h.u8(14).u8(e.turn);
            }
            // A free thing's place, heading and body (ADR 0035), only where there is one.
            if let Some(f) = &e.free {
                h.u8(15).f64(f.at[0]).f64(f.at[1]).f64(f.at[2]).f64(f.heading).f64(f.radius);
            }
            // A body the physics moves (ADR 0038), only where there is one.
            if let Some(b) = &e.body {
                let [length, width] = b.def.size().unwrap_or([0.0, 0.0]);
                h.u8(16).f64(length).f64(width).f64(b.def.mass).f64(b.def.bounce);
                h.f64(b.velocity[0])
                    .f64(b.velocity[1])
                    .f64(b.moved_velocity[0])
                    .f64(b.moved_velocity[1])
                    .f64(b.wish[0])
                    .f64(b.wish[1]);
                if let Some(d) = &b.drive {
                    h.u8(17).f64(d.power).f64(d.brake).f64(d.top).f64(d.reverse).f64(d.steer).f64(d.grip).f64(d.drag);
                }
            }
            // City road prefab properties (ADR 0046), only where present.
            #[cfg(feature = "city")]
            if let Some(r) = e.road {
                h.u8(18).u32(u32::from(r.speed));
            }
            for (k, v) in &e.props {
                h.str(k);
                match v {
                    PropValue::Bool(b) => h.u8(0).bool(*b),
                    PropValue::Int(i) => h.u8(1).i64(*i),
                    PropValue::Float(f) => h.u8(2).f64(*f),
                    PropValue::Str(s) => h.u8(3).str(s),
                };
            }
        }
        h.finish()
    }
}
