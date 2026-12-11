//! Input recorder for tests, autopilots and players: records every step's
//! [`LiveInput`] and camera moves and emits playtest `[[input]]` TOML that
//! replays to the exact same state hash and camera.

use rwgpuengine_data::{Action, CameraMove};
use rwgpuengine_sim::ActionSet;

use crate::session::{LiveInput, Session};

#[derive(Clone, Debug)]
struct RecordedStep {
    frame: u64,
    pressed: ActionSet,
    down: ActionSet,
    taps: Vec<(f32, f32)>,
    held_taps: Vec<(f32, f32)>,
}

/// Records inputs played against a [`Session`] (by keys, taps, camera moves,
/// a player's `Input`, or a game's own test autopilot) and emits valid playtest
/// `[[input]]` TOML that replays to the exact same state hash and camera.
#[derive(Clone, Debug, Default)]
pub struct Recorder {
    frames: Vec<RecordedStep>,
    cameras: Vec<(u64, CameraMove)>,
    prev_down: ActionSet,
    prev_frame: Option<u64>,
}

impl Recorder {
    /// Start a fresh recording.
    pub fn new() -> Recorder {
        Recorder::default()
    }

    /// Step `session` with `live` and record this step's input.
    pub fn step(&mut self, session: &mut Session, live: &LiveInput) {
        let frame = session.frame();
        let down = live.down.union(live.pressed);
        self.frames.push(RecordedStep {
            frame,
            pressed: live.pressed,
            down,
            taps: live.taps.clone(),
            held_taps: live.held_taps.clone(),
        });
        self.prev_down = down;
        self.prev_frame = Some(frame);
        session.step(live);
    }

    /// Convenience for key-driven loops and autopilots: hold `down` (pressing
    /// any key that was not down on the immediately preceding recorded step)
    /// plus any explicit one-step `extra_press` actions.
    pub fn step_down(&mut self, session: &mut Session, down: &[Action], extra_press: &[Action]) {
        let frame = session.frame();
        let contiguous = self.prev_frame.is_some_and(|pf| pf + 1 == frame);
        let mut d = ActionSet::EMPTY;
        let mut p = ActionSet::EMPTY;
        for &a in down {
            d.insert(a);
            if !contiguous || !self.prev_down.contains(a) {
                p.insert(a);
            }
        }
        for &a in extra_press {
            d.insert(a);
            p.insert(a);
        }
        self.step(session, &LiveInput { pressed: p, down: d, ..LiveInput::default() });
    }

    /// Record one step with `keys` pressed (and down).
    pub fn press(&mut self, session: &mut Session, keys: &[Action]) {
        let mut set = ActionSet::EMPTY;
        for &k in keys {
            set.insert(k);
        }
        self.step(session, &LiveInput { pressed: set, down: set, ..LiveInput::default() });
    }

    /// Record `n` steps holding `keys` (pressed on the first step).
    pub fn hold(&mut self, session: &mut Session, keys: &[Action], n: u64) {
        let mut down = ActionSet::EMPTY;
        for &k in keys {
            down.insert(k);
        }
        for i in 0..n {
            let pressed = if i == 0 { down } else { ActionSet::EMPTY };
            self.step(session, &LiveInput { pressed, down, ..LiveInput::default() });
        }
    }

    /// Record `n` idle steps with no input.
    pub fn idle(&mut self, session: &mut Session, n: u64) {
        let empty = LiveInput::default();
        for _ in 0..n {
            self.step(session, &empty);
        }
    }

    /// Record one step with a tap at frame pixel `(x, y)`.
    pub fn tap(&mut self, session: &mut Session, x: f32, y: f32) {
        self.step(session, &LiveInput { taps: vec![(x, y)], ..LiveInput::default() });
    }

    /// Record holding a touch at frame pixel `(x, y)` for `n` steps (`held_taps`)
    /// and releasing on the next step (firing `taps` on release, matching the
    /// players and playtest `tap = [x, y], for = n`). Takes `n + 1` steps for
    /// `n >= 1`.
    pub fn hold_tap(&mut self, session: &mut Session, x: f32, y: f32, n: u64) {
        if n == 0 {
            return;
        }
        for _ in 0..n {
            self.step(session, &LiveInput { held_taps: vec![(x, y)], ..LiveInput::default() });
        }
        self.step(session, &LiveInput { taps: vec![(x, y)], ..LiveInput::default() });
    }

    /// Apply and record a camera move at `session.frame()`.
    pub fn camera(&mut self, session: &mut Session, m: &CameraMove) {
        self.cameras.push((session.frame(), *m));
        session.move_camera(m);
    }

    /// Format all recorded inputs as `[[input]]` TOML tables in frame order,
    /// coalescing consecutive held frames into `hold` / `for` tables.
    pub fn to_inputs_toml(&self) -> String {
        // (frame, order_within_frame, text)
        let mut entries: Vec<(u64, u8, String)> = Vec::new();
        for &(frame, m) in &self.cameras {
            let mut fields = Vec::new();
            if let Some(v) = m.view {
                fields.push(format!("view = \"{}\"", v.name()));
            }
            if m.pan != [0.0, 0.0] {
                fields.push(format!("pan = [{}, {}]", m.pan[0], m.pan[1]));
            }
            if m.turn != 0.0 {
                fields.push(format!("turn = {}", m.turn));
            }
            if m.zoom != 1.0 {
                fields.push(format!("zoom = {}", m.zoom));
            }
            if !fields.is_empty() {
                entries.push((frame, 0, format!("[[input]]\nframe = {frame}\ncamera = {{ {} }}\n", fields.join(", "))));
            }
        }
        for (ai, action) in Action::ALL.into_iter().enumerate() {
            let name = action.name();
            let mut run: Option<(u64, u64)> = None; // (start_frame, len)
            let flush = |run: &mut Option<(u64, u64)>, out: &mut Vec<(u64, u8, String)>| {
                if let Some((start, len)) = run.take() {
                    let text = if len == 1 {
                        format!("[[input]]\nframe = {start}\npress = \"{name}\"\n")
                    } else {
                        format!("[[input]]\nframe = {start}\nhold = \"{name}\"\nfor = {len}\n")
                    };
                    out.push((start, 1 + ai as u8, text));
                }
            };
            for step in &self.frames {
                if step.down.contains(action) {
                    match run {
                        Some((start, len)) if start + len == step.frame && !step.pressed.contains(action) => {
                            run = Some((start, len + 1));
                        }
                        _ => {
                            flush(&mut run, &mut entries);
                            run = Some((step.frame, 1));
                        }
                    }
                } else {
                    flush(&mut run, &mut entries);
                }
            }
            flush(&mut run, &mut entries);
        }
        // Coalesce consecutive held_taps into `(start_frame, len, x, y)` runs.
        // If a release tap occurs at `(x, y)` on `frame`, start a fresh run on
        // `frame` rather than merging across the release boundary.
        let mut held_runs: Vec<(u64, u64, f32, f32)> = Vec::new();
        for step in &self.frames {
            let frame = step.frame;
            for &(x, y) in &step.held_taps {
                let released_here =
                    step.taps.iter().any(|&(tx, ty)| tx.to_bits() == x.to_bits() && ty.to_bits() == y.to_bits());
                if !released_here
                    && let Some(run) = held_runs
                        .iter_mut()
                        .rev()
                        .find(|r| r.0 + r.1 == frame && r.2.to_bits() == x.to_bits() && r.3.to_bits() == y.to_bits())
                {
                    run.1 += 1;
                } else {
                    held_runs.push((frame, 1, x, y));
                }
            }
        }
        // A playtest's `[[input]] frame = start, tap = [x, y], for = len` fires
        // its release tap on `start + len`, so suppress any matching release tap
        // recorded on that frame.
        let mut release_claimed = vec![false; held_runs.len()];
        for step in &self.frames {
            let frame = step.frame;
            for &(x, y) in &step.taps {
                let covered = held_runs.iter().enumerate().find(|(i, r)| {
                    !release_claimed[*i]
                        && r.0 + r.1 == frame
                        && r.2.to_bits() == x.to_bits()
                        && r.3.to_bits() == y.to_bits()
                });
                if let Some((idx, _)) = covered {
                    release_claimed[idx] = true;
                } else {
                    entries.push((frame, 10, format!("[[input]]\nframe = {frame}\ntap = [{x}, {y}]\n")));
                }
            }
        }
        for (start, len, x, y) in held_runs {
            entries.push((start, 10, format!("[[input]]\nframe = {start}\ntap = [{x}, {y}]\nfor = {len}\n")));
        }
        entries.sort_by_key(|(f, ord, _)| (*f, *ord));
        let mut out = String::new();
        for (i, (_, _, block)) in entries.into_iter().enumerate() {
            if i > 0 {
                out.push('\n');
            }
            out.push_str(&block);
        }
        out
    }

    /// Format a complete playtest TOML file (`[test]` header plus all recorded
    /// `[[input]]` tables).
    pub fn to_playtest_toml(&self, scene: &str, doc: &str, frames: u64) -> String {
        let mut out = format!("[test]\ndoc = {doc:?}\nscene = {scene:?}\nframes = {frames}\n");
        let inputs = self.to_inputs_toml();
        if !inputs.is_empty() {
            out.push('\n');
            out.push_str(&inputs);
        }
        out
    }
}
