//! Coin Vault CPU update comparison. Run from this package with
//! cargo run --release --bin vault
//!
//! Both sides see exactly the same predecoded InputFrames. The direct
//! version specializes the game's logic for one immutable map. World::tick
//! also maintains a general spatial index, dispatches configurable rules,
//! enforces limits and writes structured events. This measures the two
//! workloads together with those differences, not the cost of any one feature.

use std::hint::black_box;
use std::path::Path;
use std::time::{Duration, Instant};

use rwgpuengine_data::{Action, InputKind, PropValue, Vfs};
use rwgpuengine_runtime::{Game, Script, Session, SessionConfig};
use rwgpuengine_sim::{InputFrame, NoSystems, World};

const SCRIPTS: [&str; 4] = ["solve", "step_off", "two_coins", "crate_not_pushed"];
const COINS: [[i32; 2]; 3] = [[2, 0], [1, 3], [3, 5]];
const PLATES: [[i32; 2]; 2] = [[6, 0], [7, 4]];
const BATCHES: usize = 8;
const REPEATS: usize = 32;
const PAIRS: usize = 12;

struct Case {
    initial: World,
    inputs: Vec<InputFrame>,
}

#[derive(Debug)]
struct Board {
    frame: u64,
    player: [i32; 2],
    cooldown: u32,
    crate_pos: [i32; 2],
    coin_present: [bool; 3],
    hud_coins: i64,
    door_closed: bool,
    // Per plate: empty (0), player (1), or crate (2).
    plates: [u8; 2],
    chest_open: bool,
    banner: &'static str,
}

impl Board {
    fn new() -> Self {
        Self {
            frame: 0,
            player: [0, 0],
            cooldown: 0,
            crate_pos: [6, 1],
            coin_present: [true; 3],
            hud_coins: 0,
            door_closed: true,
            plates: [0, 0],
            chest_open: false,
            banner: "Collect 3 coins",
        }
    }

    fn blocked(&self, [x, y]: [i32; 2]) -> bool {
        !(0..8).contains(&x) || !(0..6).contains(&y) || (x == 5 && (y != 2 || self.door_closed))
    }

    fn tick(&mut self, input: &InputFrame) {
        self.frame += 1;
        self.cooldown = self.cooldown.saturating_sub(1);
        if self.cooldown != 0 {
            return;
        }
        let Some(dir) = Action::DIRECTIONS.into_iter().find(|&a| input.down.contains(a)) else {
            return;
        };
        let (dx, dy) = dir.delta().unwrap();
        self.cooldown = 8; // Even a blocked move uses this turn.
        let next = [self.player[0] + dx, self.player[1] + dy];
        if self.blocked(next) {
            return;
        }
        if self.crate_pos == next {
            let pushed = [next[0] + dx, next[1] + dy];
            if self.blocked(pushed) {
                return;
            }
            self.crate_pos = pushed;
        }
        self.player = next;
        for (present, cell) in self.coin_present.iter_mut().zip(COINS) {
            if *present && next == cell {
                *present = false;
                self.hud_coins += 1;
                if self.hud_coins == 3 {
                    self.door_closed = false;
                    self.banner = "The vault is open!";
                }
            }
        }
        let was_b_held = self.plates[1] != 0;
        self.plates = PLATES.map(|p| {
            if self.player == p {
                1
            } else if self.crate_pos == p {
                2
            } else {
                0
            }
        });
        self.chest_open = self.plates[0] != 0 && self.plates[1] != 0;
        // The banner changes on entering B. Stepping off it closes the
        // chest but leaves the last message on screen.
        if !was_b_held && self.plates[1] != 0 {
            self.banner = if self.chest_open { "Treasure found!" } else { "Push the crate onto the other plate" };
        }
    }

    fn check(&self, w: &World, name: &str) {
        let entity = |key| w.by_name(key).unwrap();
        let player = entity("player");
        let crate_entity = entity("crate");
        let plates =
            ["plate_a", "plate_b"].map(|key| match entity(key).trigger.as_ref().unwrap().occupants.as_slice() {
                [] => 0,
                [id] if *id == player.id => 1,
                [id] if *id == crate_entity.id => 2,
                other => panic!("{name}, frame {}: unexpected plate occupants {other:?}", w.frame),
            });
        macro_rules! compare {
            ($board:expr, $world:expr) => {
                assert_eq!($board, $world, "{name}, frame {}, {}", w.frame, stringify!($board));
            };
        }
        compare!(self.frame, w.frame);
        compare!(self.player, player.cell());
        compare!(self.cooldown, player.mover.as_ref().unwrap().cooldown);
        compare!(self.crate_pos, crate_entity.cell());
        compare!(self.coin_present, ["coin1", "coin2", "coin3"].map(|key| entity(key).enabled));
        compare!(PropValue::Int(self.hud_coins), entity("hud").props["coins"]);
        compare!(format!("Coins: {}/3", self.hud_coins), entity("hud").label_text().unwrap());
        compare!(self.door_closed, entity("door").enabled);
        compare!(self.plates, plates);
        compare!(self.chest_open, entity("chest").enabled);
        compare!(self.banner, entity("banner").label_text().unwrap());
    }
}

fn load_and_check(files: &Vfs, name: &str) -> Case {
    let cfg = SessionConfig { script: Some(format!("tests/{name}.toml")), ..Default::default() };
    let mut session = Session::load(files, &cfg, Game::data_only()).unwrap();
    let test = session.playtest.as_ref().unwrap();
    assert!(test.inputs.iter().all(|i| matches!(i.kind, InputKind::Press(_) | InputKind::Hold(_, _))));
    let script = Script::new(test.inputs.clone());
    let inputs: Vec<_> = (0..test.frames)
        .map(|frame| {
            let live = script.at(frame);
            InputFrame { pressed: live.pressed, down: live.down, ..Default::default() }
        })
        .collect();
    let mut world = session.world.clone();
    let mut board = Board::new();
    board.check(&world, name);
    let (mut attempts, mut moved) = (0, 0);
    for input in &inputs {
        let before = board.player;
        world.tick(input, &mut NoSystems);
        board.tick(input);
        board.check(&world, name);
        attempts += usize::from(board.cooldown == 8);
        moved += usize::from(board.player != before);
    }
    let initial = session.world.clone();
    session.run_to(world.frame);
    assert_eq!(world.state_hash(), session.state_hash(), "{name}: predecoded and scripted runs differ");
    assert!(session.limit_diagnostics().is_empty());
    println!(
        "verified {name} | initial + {} frames | {attempts} movement attempts, {moved} moves | engine hash {}, {} recorded events",
        inputs.len(),
        session.hash_hex(),
        world.events.len()
    );
    Case { initial, inputs }
}

// Short batches amortize clock reads. Each timed playthrough has fresh
// state. Creating and dropping the states, decoding, verification, drawing,
// label formatting and hashing are outside both timers.
#[inline(never)]
// Only this standalone driver measures elapsed time. Neither game reads a clock.
#[allow(clippy::disallowed_methods)]
fn measure<S>(cases: &[Case], init: impl Fn(&World) -> S, tick: impl Fn(&mut S, &InputFrame)) -> Duration {
    let mut elapsed = Duration::ZERO;
    for _ in 0..BATCHES {
        let mut runs = Vec::with_capacity(REPEATS * cases.len());
        for _ in 0..REPEATS {
            for case in cases {
                runs.push((init(&case.initial), case.inputs.as_slice()));
            }
        }
        let start = Instant::now();
        for (state, inputs) in &mut runs {
            for input in *inputs {
                tick(state, black_box(input));
                black_box(&*state);
            }
        }
        elapsed += start.elapsed();
        black_box(&runs);
    }
    elapsed
}

fn pair(cases: &[Case], engine_first: bool) -> (Duration, Duration) {
    let engine = || measure(cases, World::clone, |w, input| w.tick(input, &mut NoSystems));
    let direct = || measure(cases, |_| Board::new(), Board::tick);
    if engine_first {
        (engine(), direct())
    } else {
        let time = direct();
        (engine(), time)
    }
}

fn median<const N: usize>(mut values: [f64; N]) -> f64 {
    values.sort_unstable_by(f64::total_cmp);
    (values[(N - 1) / 2] + values[N / 2]) / 2.0
}

fn main() {
    const { assert!(!cfg!(debug_assertions), "run the benchmark with --release") };
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../examples/coin_vault");
    let files = Vfs::from_dir(&root).unwrap();
    let cases = SCRIPTS.map(|name| load_and_check(&files, name));
    let steps = cases.iter().map(|case| case.inputs.len()).sum::<usize>();
    let repeats = REPEATS * BATCHES;
    println!("Coin Vault | {steps} steps per four-script suite | {repeats} suites per timed side per pair");
    println!(
        "Both consume predecoded inputs. Only World::tick maintains general indexes, wiring and a diagnostic event log."
    );
    println!("Excluded: setup, teardown, parsing, scripting, checks, hashes, rendering and file I/O.");
    println!("Two unreported warm-up pairs, followed by {PAIRS} pairs with alternating order.");
    black_box(pair(&cases, true));
    black_box(pair(&cases, false));
    let mut results = [(0., 0.); PAIRS];
    for (i, row) in results.iter_mut().enumerate() {
        let engine_first = i % 2 == 0;
        let (engine, direct) = pair(&cases, engine_first);
        let per_step = |t: Duration| t.as_secs_f64() * 1e9 / (steps * repeats) as f64;
        *row = (per_step(engine), per_step(direct));
        let first = if engine_first { "engine" } else { "direct" };
        println!(
            "pair {:02} {first} first | engine {:.2} ns/step | direct {:.2} ns/step | ratio {:.2}x",
            i + 1,
            row.0,
            row.1,
            row.0 / row.1
        );
    }
    for (label, time) in [("engine", median(results.map(|x| x.0))), ("direct", median(results.map(|x| x.1)))] {
        println!(
            "{label} median: {time:.2} ns/step, {:.6} us/step, {:.2} us/four-script suite",
            time / 1000.,
            time * steps as f64 / 1000.
        );
    }
    println!("Median paired engine/direct ratio: {:.2}x", median(results.map(|(a, b)| a / b)));
}
