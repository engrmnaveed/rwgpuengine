//! A save replays the inputs that crossed the Session boundary. Scripts,
//! automatic camera following and construction outcomes run again in the
//! fresh session. The journal never changes whether a live step runs.

use std::fmt::Write;

use rwgpuengine_core::codes::{self, CodeInfo};
use rwgpuengine_core::diag::Diagnostic;
use rwgpuengine_core::hash::Hasher64;
use rwgpuengine_core::limits::{SAVE_BYTES, SAVE_FRAMES, TAPS_PER_STEP};
use rwgpuengine_data::save::{Save, fingerprint};
use rwgpuengine_data::{CameraMove, CameraView, Vfs};
use rwgpuengine_sim::{ActionSet, EventKind, Game};

use super::{LiveInput, Session, SessionConfig};

/// (zero-based step, index in the combined scripted and live taps).
type Edit = (u64, usize);

#[derive(Default)]
pub(super) struct Journal {
    project: u64,
    inputs: String,
    undo: Vec<Edit>,
    // A new successful edit makes the old redo branch permanent. Its taps
    // still have to be suppressed when the journal is replayed.
    suppressed: Vec<Edit>,
    redo: Vec<Edit>,
    failed: Option<&'static CodeInfo>,
}

fn problem(code: &'static CodeInfo, message: &str) -> Diagnostic {
    Diagnostic::new(code, message).in_file("save").hint("use a save from the same engine and project")
}

fn invalid() -> Diagnostic {
    problem(&codes::SAVE_INVALID, "invalid input or construction record in save")
}

fn limit() -> Diagnostic {
    problem(&codes::SAVE_LIMIT, "the play session exceeds the save limits")
}

fn diverged() -> Diagnostic {
    problem(&codes::SAVE_DIVERGED, "the replay did not reproduce the saved session")
}

fn view(v: Option<CameraView>) -> u32 {
    match v {
        None => 0,
        Some(CameraView::Iso) => 1,
        Some(CameraView::Perspective) => 2,
    }
}

impl Journal {
    pub(super) fn new(vfs: &Vfs, scene: &str, script: Option<&str>) -> Self {
        Self { project: fingerprint(vfs, scene, script), ..Self::default() }
    }

    fn check_bounds(&mut self) {
        // Even a script-only game must not grow a construction stack forever.
        // The shortest marker is six bytes ("0 s 0\n") on every architecture.
        if self.inputs.len() > SAVE_BYTES.get()
            || (self.undo.len() + self.suppressed.len() + self.redo.len()) > SAVE_BYTES.get() / 6
        {
            self.failed = Some(&codes::SAVE_LIMIT);
        }
    }

    pub(super) fn camera(&mut self, frame: u64, m: &CameraMove) {
        if self.failed.is_some() || frame > SAVE_FRAMES.value {
            return;
        }
        if ![m.turn, m.zoom, m.pan[0], m.pan[1]].iter().all(|f| f.is_finite()) {
            self.failed = Some(&codes::SAVE_INVALID);
            return;
        }
        let _ = writeln!(
            self.inputs,
            "{frame} c {} {} {} {} {}",
            view(m.view),
            m.turn.to_bits(),
            m.zoom.to_bits(),
            m.pan[0].to_bits(),
            m.pan[1].to_bits()
        );
        self.check_bounds();
    }

    pub(super) fn step(&mut self, frame: u64, live: &LiveInput, built: &[usize]) {
        if self.failed.is_some() || frame >= SAVE_FRAMES.value {
            return;
        }
        if !built.is_empty() {
            self.suppressed.append(&mut self.redo);
            self.undo.extend(built.iter().map(|&i| (frame, i)));
            self.check_bounds();
        }
        if live.pressed.is_empty() && live.down.is_empty() && live.taps.is_empty() && live.held_taps.is_empty() {
            return;
        }
        if live.taps.len() > TAPS_PER_STEP.get() || live.held_taps.len() > TAPS_PER_STEP.get() {
            self.failed = Some(&codes::SAVE_LIMIT);
            return;
        }
        let _ = write!(
            self.inputs,
            "{frame} i {} {} {} {}",
            live.pressed.bits(),
            live.down.bits(),
            live.taps.len(),
            live.held_taps.len()
        );
        for &(x, y) in live.taps.iter().chain(&live.held_taps) {
            if !x.is_finite() || !y.is_finite() {
                self.failed = Some(&codes::SAVE_INVALID);
                return;
            }
            let _ = write!(self.inputs, " {} {}", x.to_bits(), y.to_bits());
        }
        self.inputs.push('\n');
        self.check_bounds();
    }
}

enum Input {
    Camera(CameraMove),
    Live(LiveInput),
}

struct Replay {
    actions: Vec<(u64, Input)>,
    suppressed: Vec<Edit>,
    redo: Vec<Edit>,
}

/// Unsigned decimal integers with no sign, extra spaces or leading zeroes.
/// Coordinates and camera components are raw IEEE-754 bits, never rounded.
fn number(s: &str) -> Option<u32> {
    if !s.as_bytes().first()?.is_ascii_digit() || (s.len() > 1 && s.starts_with('0')) {
        return None;
    }
    s.parse().ok()
}

fn component(s: &str) -> Option<f32> {
    let value = f32::from_bits(number(s)?);
    value.is_finite().then_some(value)
}

fn actions(s: &str) -> Option<ActionSet> {
    let bits = number(s)?;
    let set = ActionSet::from_bits(bits);
    (set.bits() == bits).then_some(set)
}

impl Replay {
    /// Camera and input rows in time order, then permanently suppressed
    /// edits and the redo stack in push order. Parse the entire bounded
    /// journal before taking even one simulation step.
    fn parse(text: &str, end: u64) -> Option<Self> {
        if !text.is_empty() && !text.ends_with('\n') {
            return None;
        }
        let mut out = Replay { actions: Vec::new(), suppressed: Vec::new(), redo: Vec::new() };
        let mut next = 0;
        for row in text.split_terminator('\n') {
            let mut words = row.split(' ');
            let frame = u64::from(number(words.next()?)?);
            let kind = words.next()?;
            if matches!(kind, "s" | "r") {
                let tap = number(words.next()?)? as usize;
                if frame >= end || tap >= TAPS_PER_STEP.get() || words.next().is_some() {
                    return None;
                }
                if kind == "r" {
                    // Undo pops the latest successful edit. Multiple taps
                    // in one frame can commit in the game's own order.
                    if out.redo.last().is_some_and(|&(f, _)| f < frame) {
                        return None;
                    }
                    out.redo.push((frame, tap));
                } else if out.redo.is_empty() {
                    out.suppressed.push((frame, tap));
                } else {
                    return None;
                }
                continue;
            }
            if frame < next || frame > end || !out.suppressed.is_empty() || !out.redo.is_empty() {
                return None;
            }
            next = frame;
            let action = match kind {
                "c" => {
                    let view = match words.next()? {
                        "0" => None,
                        "1" => Some(CameraView::Iso),
                        "2" => Some(CameraView::Perspective),
                        _ => return None,
                    };
                    Input::Camera(CameraMove {
                        view,
                        turn: component(words.next()?)?,
                        zoom: component(words.next()?)?,
                        pan: [component(words.next()?)?, component(words.next()?)?],
                    })
                }
                "i" if frame < end => {
                    let pressed = actions(words.next()?)?;
                    let down = actions(words.next()?)?;
                    let taps = number(words.next()?)? as usize;
                    let held = number(words.next()?)? as usize;
                    if taps > TAPS_PER_STEP.get()
                        || held > TAPS_PER_STEP.get()
                        || (taps == 0 && held == 0 && pressed.is_empty() && down.is_empty())
                    {
                        return None;
                    }
                    let mut points = |count| {
                        (0..count)
                            .map(|_| Some((component(words.next()?)?, component(words.next()?)?)))
                            .collect::<Option<Vec<_>>>()
                    };
                    next = frame + 1;
                    Input::Live(LiveInput { pressed, down, taps: points(taps)?, held_taps: points(held)? })
                }
                _ => return None,
            };
            if words.next().is_some() {
                return None;
            }
            out.actions.push((frame, action));
        }
        Some(out)
    }
}

impl Session {
    fn camera_hash(&self) -> u64 {
        let c = &self.camera;
        let mut h = Hasher64::new();
        h.u32(view(Some(c.view)))
            .f32(c.center[0])
            .f32(c.center[1])
            .f32(c.turn)
            .f32(c.zoom)
            .f32(c.tilt)
            .bool(c.distance.is_some())
            .f32(c.distance.unwrap_or_default())
            .f32(self.camera_look_offset);
        h.finish()
    }

    fn valid_history(&self) -> Result<(), Diagnostic> {
        if let Some(d) = self.limit_diagnostics().into_iter().next() {
            return Err(d);
        }
        if self.world.events.counts().iter().any(|&(kind, _)| kind == EventKind::Error) {
            return Err(problem(&codes::SAVE_INVALID, "the session contains simulation errors"));
        }
        if self.frame() > SAVE_FRAMES.value {
            return Err(limit());
        }
        if let Some(code) = self.journal.failed {
            return Err(problem(code, "this session's input cannot be saved"));
        }
        Ok(())
    }

    fn snapshot(&self) -> Result<Save, Diagnostic> {
        self.valid_history()?;
        let mut journal = self.journal.inputs.clone();
        for (tag, items) in [("s", &self.journal.suppressed), ("r", &self.journal.redo)] {
            for (frame, tap) in items {
                let _ = writeln!(journal, "{frame} {tag} {tap}");
                if journal.len() > SAVE_BYTES.get() {
                    return Err(limit());
                }
            }
        }
        Ok(Save {
            game: self.game.name().to_owned(),
            game_version: self.game.version().map(str::to_owned),
            project: self.journal.project,
            scene: self.scene.path.clone(),
            script: self.playtest.as_ref().map(|p| p.path.clone()),
            seed: self.world.seed,
            frame: self.frame(),
            state: self.state_hash(),
            camera: self.camera_hash(),
            journal,
        })
    }

    /// Save the script selection, external inputs and expected end state.
    pub fn save(&self) -> Result<String, Diagnostic> {
        self.snapshot()?.encode()
    }

    /// Rebuild a fresh session, verifying the project, state and camera.
    pub fn restore(vfs: &Vfs, text: &str, game: Game) -> Result<Self, Vec<Diagnostic>> {
        let save = Save::decode(text).map_err(|e| vec![e])?;
        Self::replay(vfs, save, game, None)
    }

    fn history_available(&self) -> bool {
        self.journal.failed.is_none()
            && self.frame() <= SAVE_FRAMES.value
            && self.input_error.is_none()
            && self.world.limits_hit().is_empty()
    }

    /// An undo candidate exists. Its replay is checked when requested.
    pub fn can_undo(&self) -> bool {
        !self.journal.undo.is_empty() && self.history_available()
    }

    /// A redo candidate exists. Its replay is checked when requested.
    pub fn can_redo(&self) -> bool {
        !self.journal.redo.is_empty() && self.history_available()
    }

    /// Repeat to the current frame, omitting the last successful construction.
    pub fn undo(&self, vfs: &Vfs, game: Game) -> Result<Self, Vec<Diagnostic>> {
        self.edit(vfs, game, false)
    }

    /// Reinstate the latest undo unless a new successful edit replaced it.
    pub fn redo(&self, vfs: &Vfs, game: Game) -> Result<Self, Vec<Diagnostic>> {
        self.edit(vfs, game, true)
    }

    fn edit(&self, vfs: &Vfs, game: Game, redo: bool) -> Result<Self, Vec<Diagnostic>> {
        let save = self.snapshot().map_err(|e| vec![e])?;
        let stack = if redo { &self.journal.redo } else { &self.journal.undo };
        let Some(&target) = stack.last() else {
            return Err(vec![
                Diagnostic::new(&codes::NO_CONSTRUCTION, if redo { "no edit to redo" } else { "no edit to undo" })
                    .in_file(&self.scene.path)
                    .hint("only successful construction actions enter the history"),
            ]);
        };
        // Removing a building may turn a later refusal into a successful
        // build. Never accept a replacement history with extra or missing edits.
        let out = Self::replay(vfs, save, game, Some((target, redo)))?;
        let expected = if redo {
            out.journal.undo.split_last() == Some((&target, self.journal.undo.as_slice()))
        } else {
            out.journal.undo == self.journal.undo[..self.journal.undo.len() - 1]
        };
        if !expected {
            return Err(vec![diverged()]);
        }
        Ok(out)
    }

    fn replay(vfs: &Vfs, save: Save, game: Game, edit: Option<(Edit, bool)>) -> Result<Self, Vec<Diagnostic>> {
        let mut replay = Replay::parse(&save.journal, save.frame).ok_or_else(|| vec![invalid()])?;
        if game.version() != save.game_version.as_deref() {
            return Err(vec![
                Diagnostic::new(
                    &codes::SAVE_INCOMPATIBLE,
                    format!(
                        "checkpoint needs game version {}, running {}",
                        save.game_version.as_deref().unwrap_or("unversioned"),
                        game.version().unwrap_or("unversioned")
                    ),
                )
                .in_file("save")
                .hint("open the checkpoint with the matching version of the game"),
            ]);
        }
        if game.name() != save.game || fingerprint(vfs, &save.scene, save.script.as_deref()) != save.project {
            return Err(vec![problem(&codes::SAVE_INCOMPATIBLE, "the game's code or project files differ")]);
        }
        match edit {
            Some((_, true)) => {
                replay.redo.pop();
            }
            Some((target, false)) => replay.redo.push(target),
            None => {}
        }
        let mut skip: Vec<_> = replay.suppressed.iter().chain(&replay.redo).copied().collect();
        skip.sort_unstable();
        if skip.windows(2).any(|pair| pair[0] == pair[1]) {
            return Err(vec![invalid()]);
        }
        let mut skip = skip.into_iter().peekable();
        let mut inputs = replay.actions.into_iter().peekable();
        let cfg = SessionConfig { scene: Some(save.scene), script: save.script, seed: Some(save.seed) };
        let mut out = Self::load(vfs, &cfg, game)?;
        let mut omitted = Vec::new();
        for frame in 0..=save.frame {
            let mut live = LiveInput::default();
            while let Some((_, action)) = inputs.next_if(|(f, _)| *f == frame) {
                match action {
                    Input::Camera(m) => out.move_camera(&m),
                    Input::Live(i) => live = i,
                }
            }
            if frame == save.frame {
                break;
            }
            omitted.clear();
            while let Some((_, tap)) = skip.next_if(|(f, _)| *f == frame) {
                omitted.push(tap);
            }
            if !omitted.is_empty() {
                out.world.skip_construction(&omitted);
            }
            let taps = out.step_count(&live);
            if omitted.last().is_some_and(|&i| i >= taps) {
                return Err(vec![invalid()]);
            }
            if out.input_error.is_some() || !out.world.limits_hit().is_empty() {
                break;
            }
        }
        out.journal.suppressed = replay.suppressed;
        out.journal.redo = replay.redo;
        out.journal.check_bounds();
        out.valid_history().map_err(|e| vec![e])?;
        if let (Some(&(active, _)), Some(&(next, _))) = (out.journal.undo.last(), out.journal.redo.last())
            && active > next
        {
            return Err(vec![diverged()]);
        }
        if edit.is_none() && (out.state_hash() != save.state || out.camera_hash() != save.camera) {
            return Err(vec![diverged()]);
        }
        Ok(out)
    }
}

#[cfg(test)]
mod tests;
