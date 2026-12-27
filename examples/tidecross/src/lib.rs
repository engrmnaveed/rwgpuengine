//! Tidecross. Each dispatch adds one load to each queue. The shortest
//! routes compete for one slot per crossing, then settle on arrival.
mod hud;
#[cfg(test)]
mod tests;

use rwgpuengine::{Action, EntityId, Game, Phase, Step, System};

pub fn game() -> Game {
    Game::new("tidecross").with_version(env!("CARGO_PKG_VERSION")).system(Dispatch)
}

rwgpuengine::web_module!(game);

const FRAMES: i64 = 90;
const INTERVALS: i64 = FRAMES - 1;
const TURNS: i64 = 10;
const QUOTA: i64 = 8;
const PRICE: i64 = 8;
const START: i32 = 3;
const END: i32 = 21;
const CHANNEL: i32 = 12;
// The far bridge requires 18 cells across and 8 up and back.
const LONGEST_ROUTE: usize = 18 + 2 * 8;
const READY: &str = "Deliver 8 of each. One truck per bridge per turn.";

#[derive(Clone, Copy)]
struct Cargo {
    name: &'static str,
    queue: &'static str,
    delivered: &'static str,
    truck: &'static str,
    arrival: &'static str,
    row: i32,
    pay: i64,
}

const GRAIN: Cargo = Cargo {
    name: "Grain",
    queue: "grain_queue",
    delivered: "grain",
    truck: "grain_truck",
    arrival: "grain_arrived",
    row: 4,
    pay: 2,
};
const TIMBER: Cargo = Cargo {
    name: "Timber",
    queue: "timber_queue",
    delivered: "timber",
    truck: "timber_truck",
    arrival: "timber_arrived",
    row: 12,
    pay: 3,
};

fn add(step: &mut Step, ledger: EntityId, key: &str, delta: i64) {
    step.set(ledger, key, step.int(ledger, key).unwrap_or_default() + delta);
}

fn link(step: &mut Step, ledger: EntityId, name: &str, prefab: &str, open: bool) {
    step.set(ledger, name, open);
    for id in step.copies(prefab) {
        if step.enabled(id) != open {
            step.enable(id, open);
        }
    }
}

fn build(step: &mut Step, ledger: EntityId, tap: usize, north: bool) {
    if !step.construction_enabled(tap) {
        return;
    }
    let (name, prefab) = if north { ("north", "north_link") } else { ("south", "south_link") };
    if step.flag(ledger, name) == Some(true) {
        step.set(ledger, "hint", "That bridge is already open.");
    } else if step.int(ledger, "credits").unwrap_or_default() < PRICE {
        step.set(ledger, "hint", "Need 8 credits to open a bridge.");
    } else {
        link(step, ledger, name, prefab, true);
        add(step, ledger, "credits", -PRICE);
        step.built(tap);
        step.say(ledger, "bridge_built");
        step.play_sound("bridge", 0.3, 0.65, None);
        step.set(ledger, "hint", if north { "North bridge open." } else { "South bridge open." });
        return;
    }
    step.say(ledger, "bridge_refused");
}

fn dock(step: &mut Step, cargo: Cargo) {
    if let Some(truck) = step.find(cargo.truck) {
        let cell = step.cell_size();
        step.put_at(truck, [f64::from(START) * cell, f64::from(cargo.row) * cell]);
        step.face(truck, 0.);
        step.set(truck, "bridge", 0);
        step.set(truck, "via", "");
    }
}

fn reset(step: &mut Step, ledger: EntityId) {
    link(step, ledger, "north", "north_link", false);
    link(step, ledger, "south", "south_link", false);
    link(step, ledger, "old", "old_link", true);
    for cargo in [GRAIN, TIMBER] {
        dock(step, cargo);
        step.set(ledger, cargo.delivered, 0);
        step.set(ledger, cargo.queue, 0);
    }
    step.set(ledger, "turn", 1);
    step.set(ledger, "credits", 0);
    step.set(ledger, "moving", 0);
    step.set(ledger, "done", false);
    step.set(ledger, "won", false);
    step.set(ledger, "hint", READY);
    step.set(ledger, "priority", "");
    step.say(ledger, "restarted");
}

fn launch(step: &mut Step, ledger: EntityId, priority: Cargo) {
    for cargo in [GRAIN, TIMBER] {
        dock(step, cargo);
        add(step, ledger, cargo.queue, 1);
    }
    step.set(ledger, "moving", INTERVALS);
    step.set(ledger, "priority", priority.name);
    step.set(ledger, "hint", "Checking the crossings...");
    step.say(ledger, "dispatched");
}

// Store the solved path in the truck's props, one compass point per cell.
struct Journey {
    bridge: i32,
    via: String,
}

fn route(step: &mut Step, cargo: Cargo) -> Option<Journey> {
    let from = [START, cargo.row];
    let to = [END, cargo.row];
    let path = step.route(from, to).into_route()?;
    if path.from_cell != from || path.to_cell != to || path.cells as usize > LONGEST_ROUTE {
        return None;
    }
    let mut via = String::with_capacity(path.cells as usize);
    let mut bridge = None;
    for id in path.lanes {
        let lane = &step.network().lanes[id as usize];
        let [x, y] = lane.key.start;
        if lane.key.dir == 0 && x <= CHANNEL && x + lane.cells as i32 > CHANNEL {
            bridge = Some(y);
        }
        let dir = char::from(b"ESWN"[lane.key.dir as usize]);
        via.extend(std::iter::repeat_n(dir, lane.cells as usize));
    }
    Some(Journey { bridge: bridge?, via })
}

fn assign(step: &mut Step, ledger: EntityId) {
    let mut grain = route(step, GRAIN);
    let mut timber = route(step, TIMBER);
    if let (Some(g), Some(t)) = (&grain, &timber)
        && g.bridge == t.bridge
    {
        if step.text(ledger, "priority") == Some(GRAIN.name) {
            timber = None;
        } else {
            grain = None;
        }
    }
    let hint = match (grain.is_some(), timber.is_some()) {
        (true, true) => "Separate crossings. Both loads are on the way.",
        (true, false) => "Grain is on the way. Timber waits.",
        (false, true) => "Timber is on the way. Grain waits.",
        (false, false) => "No crossing this turn. Both loads wait.",
    };
    step.set(ledger, "hint", hint);
    for (cargo, journey) in [(GRAIN, grain), (TIMBER, timber)] {
        if let Some(path) = journey
            && let Some(truck) = step.find(cargo.truck)
        {
            step.set(truck, "bridge", path.bridge);
            step.set(truck, "via", path.via);
        }
    }
}

// The first and last of 90 displayed positions are exactly the two
// terminals. Compute progress anew each tick, so it never accumulates drift.
fn advance(step: &mut Step, ledger: EntityId, cargo: Cargo, remaining: i64) {
    let Some(truck) = step.find(cargo.truck) else { return };
    let Some(path) = step.text(truck, "via").filter(|p| (1..=LONGEST_ROUTE).contains(&p.len())) else { return };
    let mut progress = (FRAMES - remaining) * path.len() as i64;
    let mut point = [f64::from(START), f64::from(cargo.row)];
    for dir in path.bytes() {
        let (axis, sign, heading) = match dir {
            b'E' => (0, 1., 0.),
            b'S' => (1, 1., 90.),
            b'W' => (0, -1., 180.),
            b'N' => (1, -1., -90.),
            _ => return,
        };
        if progress <= INTERVALS {
            point[axis] += sign * progress as f64 / INTERVALS as f64;
            step.face(truck, heading);
            step.put_at(truck, point.map(|v| v * step.cell_size()));
            break;
        }
        point[axis] += sign;
        progress -= INTERVALS;
    }
    if remaining == 1 {
        add(step, ledger, "credits", cargo.pay);
        add(step, ledger, cargo.delivered, 1);
        add(step, ledger, cargo.queue, -1);
        step.set(truck, "via", "");
        step.set(truck, "bridge", 0);
        step.say(ledger, cargo.arrival);
        // A fifth when the two trucks arrive together.
        let pitch = if cargo.row == GRAIN.row { 1.2 } else { 0.8 };
        step.play_sound("delivery", 0.28, pitch, Some(truck));
    }
}

fn old_bridge_open(turn: i64) -> bool {
    !matches!(turn, 5 | 9)
}

fn settle(step: &mut Step, ledger: EntityId) {
    let turn = step.int(ledger, "turn").unwrap_or(1);
    step.set(ledger, "priority", "");
    if turn == TURNS {
        let won = [GRAIN, TIMBER].iter().all(|c| step.int(ledger, c.delivered).unwrap_or(0) >= QUOTA);
        step.set(ledger, "done", true);
        step.set(ledger, "won", won);
        step.set(
            ledger,
            "hint",
            if won { "Both contracts filled! Play again?" } else { "Contract missed. Try another bridge plan." },
        );
        step.say(ledger, if won { "won" } else { "lost" });
    } else {
        step.set(ledger, "turn", turn + 1);
        let open = old_bridge_open(turn + 1);
        if step.flag(ledger, "old") != Some(open) {
            link(step, ledger, "old", "old_link", open);
        }
        step.set(
            ledger,
            "hint",
            if open { READY } else { "Old bridge closed for shipping. Build a bridge or send to wait." },
        );
    }
}

struct Dispatch;
impl System for Dispatch {
    const NAME: &'static str = "dispatch";
    const RUNS: Phase = Phase::AfterInput;

    fn step(&self, step: &mut Step) {
        let Some(ledger) = step.find("ledger") else { return };
        let moving = step.int(ledger, "moving").unwrap_or_default();
        if (1..=INTERVALS).contains(&moving) {
            // The engine rebuilds its graph after AfterInput. A bridge
            // bought immediately before Send is usable on this trip.
            if moving == INTERVALS {
                assign(step, ledger);
            }
            for cargo in [GRAIN, TIMBER] {
                advance(step, ledger, cargo, moving);
            }
            step.set(ledger, "moving", moving - 1);
            if moving == 1 {
                settle(step, ledger);
            }
            if moving == 1 || moving == INTERVALS {
                hud::refresh(step, ledger);
            }
            return;
        }
        let keys = step.input().pressed;
        if step.flag(ledger, "done") == Some(true) {
            let again = step.find("again");
            if keys.contains(Action::Confirm)
                || again.is_some_and(|id| step.input().taps.iter().any(|t| t.hit == Some(id)))
            {
                reset(step, ledger);
                hud::refresh(step, ledger);
            }
            return;
        }
        let mut send = None;
        for i in 0..step.input().taps.len() {
            let Some(id) = step.input().taps[i].hit else { continue };
            match step.entity(id).name.as_deref() {
                Some("build_north") => build(step, ledger, i, true),
                Some("build_south") => build(step, ledger, i, false),
                Some("send_grain") => {
                    send = Some(GRAIN);
                    break;
                }
                Some("send_timber") => {
                    send = Some(TIMBER);
                    break;
                }
                _ => {}
            }
        }
        if send.is_none() {
            send = match (keys.contains(Action::Up), keys.contains(Action::Down)) {
                (true, false) => Some(GRAIN),
                (false, true) => Some(TIMBER),
                _ => None,
            };
        }
        if let Some(cargo) = send {
            launch(step, ledger, cargo);
        }
        if step.frame() == 0 || !step.input().is_empty() {
            hud::refresh(step, ledger);
        }
    }
}
