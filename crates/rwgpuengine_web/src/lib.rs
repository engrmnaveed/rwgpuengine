//! `rwgpuengine_web` — rwgpu in the browser.
//!
//! Compiled to `wasm32-unknown-unknown` (`cargo xtask web`) and driven by
//! `web/player.js` through the small C ABI below. No wasm-bindgen: the
//! boundary is a handful of functions passing integers, floats and
//! (pointer, length) pairs into linear memory (ADR 0008).
//!
//! The same runtime runs natively and here, so a scripted run in the
//! browser reaches the same state hash and the same pixels as
//! `rwgpu run` / `rwgpu shot`.
//!
//! Text results (errors, JSON, hashes) are written to an output buffer read
//! with `rwgpu_out_ptr` / `rwgpu_out_len`.

// The C ABI boundary needs raw pointers into linear memory.
#![allow(unsafe_code)]

use std::cell::RefCell;

use rwgpuengine_core::codes;
use rwgpuengine_core::diag::Diagnostic;
use rwgpuengine_core::json::Json;
use rwgpuengine_data::Vfs;
use rwgpuengine_runtime::{Game, InspectOptions, LiveInput, Presenter, Session, SessionConfig};
use rwgpuengine_sim::{ActionSet, dump};

#[derive(Default)]
struct State {
    /// The game's code ([`use_game`]); data only when none was given.
    game: Option<fn() -> Game>,
    vfs: Option<Vfs>,
    session: Option<Session>,
    out: Vec<u8>,
    /// The picture the page shows (`rwgpu_present`, `rwgpu_render`).
    presenter: Presenter,
}

thread_local! {
    static STATE: RefCell<State> = RefCell::new(State::default());
}

fn with<R>(f: impl FnOnce(&mut State) -> R) -> R {
    STATE.with(|s| f(&mut s.borrow_mut()))
}

/// Run every session with this game's code (ADR 0034). A game's own web
/// module calls it from `rwgpu_use_game`, which the page calls first when
/// the module has it (`rwgpuengine::web_module!` writes that function).
pub fn use_game(game: fn() -> Game) {
    with(|s| s.game = Some(game));
}

fn set_out(s: &mut State, text: String) -> u32 {
    s.out = text.into_bytes();
    s.out.len() as u32
}

fn diags_json(diags: &[Diagnostic]) -> String {
    Json::object()
        .with("ok", false)
        .with("diagnostics", diags.iter().map(Diagnostic::to_json).collect::<Vec<_>>())
        .to_compact()
}

/// Read a UTF-8 string the caller placed in linear memory.
///
/// # Safety
/// `ptr..ptr+len` must be a valid, initialized region (allocated with
/// [`rwgpu_alloc`] and filled by the caller).
unsafe fn read_str(ptr: *const u8, len: usize) -> String {
    if ptr.is_null() || len == 0 {
        return String::new();
    }
    // SAFETY: guaranteed by the caller (see above).
    let bytes = unsafe { std::slice::from_raw_parts(ptr, len) };
    String::from_utf8_lossy(bytes).into_owned()
}

/// Allocate `len` bytes for the caller to fill (e.g. with a bundle).
#[unsafe(no_mangle)]
pub extern "C" fn rwgpu_alloc(len: usize) -> *mut u8 {
    let mut v = Vec::<u8>::with_capacity(len.max(1));
    let ptr = v.as_mut_ptr();
    std::mem::forget(v);
    ptr
}

/// Free memory from [`rwgpu_alloc`].
///
/// # Safety
/// `ptr` and `len` must come from one `rwgpu_alloc(len)` call.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn rwgpu_free(ptr: *mut u8, len: usize) {
    if !ptr.is_null() {
        // SAFETY: allocated by rwgpu_alloc with capacity len.max(1).
        drop(unsafe { Vec::from_raw_parts(ptr, 0, len.max(1)) });
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn rwgpu_out_ptr() -> *const u8 {
    with(|s| s.out.as_ptr())
}

#[unsafe(no_mangle)]
pub extern "C" fn rwgpu_out_len() -> u32 {
    with(|s| s.out.len() as u32)
}

/// Writes the engine version to the output buffer.
#[unsafe(no_mangle)]
pub extern "C" fn rwgpu_version() -> u32 {
    with(|s| set_out(s, rwgpuengine_core::ENGINE_VERSION.to_string()))
}

/// Load a project bundle (see `Vfs::to_bundle`). Returns 0 on success, 1 on
/// error (message in the output buffer).
///
/// # Safety
/// See [`read_str`].
#[unsafe(no_mangle)]
pub unsafe extern "C" fn rwgpu_set_bundle(ptr: *const u8, len: usize) -> u32 {
    // SAFETY: forwarded caller contract.
    let text = unsafe { read_str(ptr, len) };
    with(|s| match Vfs::from_bundle(&text) {
        Ok(vfs) => {
            s.vfs = Some(vfs);
            s.session = None;
            s.presenter.reset();
            0
        }
        Err(e) => {
            set_out(s, Json::object().with("ok", false).with("error", e).to_compact());
            1
        }
    })
}

/// Start a session. Empty strings mean "default" (main scene, no script).
/// Returns 0 on success; on failure the output buffer holds
/// `{"ok": false, "diagnostics": [...]}`.
///
/// # Safety
/// See [`read_str`].
#[unsafe(no_mangle)]
pub unsafe extern "C" fn rwgpu_start(
    scene_ptr: *const u8,
    scene_len: usize,
    input_ptr: *const u8,
    input_len: usize,
) -> u32 {
    // SAFETY: forwarded caller contract.
    let (scene, input) = unsafe { (read_str(scene_ptr, scene_len), read_str(input_ptr, input_len)) };
    start(scene, input, None)
}

/// Validate a replacement project and its selected scene as one change.
/// Failure leaves both the old session and the files needed to resume it.
///
/// # Safety
/// Each string follows [`read_str`]'s caller contract.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn rwgpu_reload(
    ptr: *const u8,
    len: usize,
    scene_ptr: *const u8,
    scene_len: usize,
    input_ptr: *const u8,
    input_len: usize,
) -> u32 {
    // SAFETY: forwarded caller contract for all three strings.
    let (text, scene, input) =
        unsafe { (read_str(ptr, len), read_str(scene_ptr, scene_len), read_str(input_ptr, input_len)) };
    match Vfs::from_bundle(&text) {
        Ok(vfs) => start(scene, input, Some(vfs)),
        Err(e) => with(|s| {
            set_out(s, Json::object().with("ok", false).with("error", e).to_compact());
            1
        }),
    }
}

fn start(scene: String, input: String, candidate: Option<Vfs>) -> u32 {
    with(|s| {
        let Some(vfs) = candidate.as_ref().or(s.vfs.as_ref()) else {
            set_out(s, Json::object().with("ok", false).with("error", "no bundle loaded").to_compact());
            return 1;
        };
        let cfg = SessionConfig {
            scene: Some(scene).filter(|x| !x.is_empty()),
            script: Some(input).filter(|x| !x.is_empty()),
            seed: None,
        };
        let game = s.game.map_or_else(Game::data_only, |f| f());
        match Session::load(vfs, &cfg, game) {
            Ok(session) => {
                let warnings = diags_json(&session.warnings);
                if let Some(vfs) = candidate {
                    s.vfs = Some(vfs);
                }
                s.presenter.reset();
                s.session = Some(session);
                set_out(s, warnings);
                0
            }
            Err(diags) => {
                let text = diags_json(&diags);
                set_out(s, text);
                1
            }
        }
    })
}

/// Last frame that can be saved. Live play can continue beyond it.
#[unsafe(no_mangle)]
pub extern "C" fn rwgpu_save_frame_limit() -> u32 {
    rwgpuengine_core::limits::SAVE_FRAMES.get() as u32
}

/// Maximum UTF-8 bytes in a portable save, for the page's file picker.
#[unsafe(no_mangle)]
pub extern "C" fn rwgpu_save_limit() -> u32 {
    rwgpuengine_core::limits::SAVE_BYTES.get() as u32
}

fn save_error(s: &mut State, error: Diagnostic) -> u32 {
    set_out(s, diags_json(&[error]));
    1
}

/// Write the portable save text to the output buffer. Zero means success.
#[unsafe(no_mangle)]
pub extern "C" fn rwgpu_save() -> u32 {
    with(|s| {
        let Some(session) = &s.session else {
            return save_error(s, Diagnostic::new(&codes::SAVE_INVALID, "no session to save"));
        };
        match session.save() {
            Ok(text) => {
                set_out(s, text);
                0
            }
            Err(d) => save_error(s, d),
        }
    })
}

/// Replace the session only after the complete replay has been verified.
/// The page synchronizes its selectors from the validated session.
fn replace(s: &mut State, text: Option<&str>, redo: bool) -> u32 {
    let Some(vfs) = &s.vfs else {
        return save_error(s, Diagnostic::new(&codes::SAVE_INVALID, "no project loaded"));
    };
    let game = s.game.unwrap_or(Game::data_only)();
    let result = match (text, &s.session) {
        (Some(save), _) => Session::restore(vfs, save, game),
        (None, Some(session)) if redo => session.redo(vfs, game),
        (None, Some(session)) => session.undo(vfs, game),
        _ => return save_error(s, Diagnostic::new(&codes::SAVE_INVALID, "no session to edit")),
    };
    match result {
        Ok(session) => {
            let info = Json::object()
                .with("scene", session.scene.path.as_str())
                .with("input", session.playtest.as_ref().map_or("", |t| t.path.as_str()));
            s.presenter.reset();
            s.session = Some(session);
            set_out(s, info.to_compact());
            0
        }
        Err(diags) => {
            set_out(s, diags_json(&diags));
            1
        }
    }
}

/// Restore a portable save. Zero means success and the output buffer has
/// the scene and input file. Otherwise it has diagnostics.
///
/// # Safety
/// See [`read_str`].
#[unsafe(no_mangle)]
pub unsafe extern "C" fn rwgpu_restore(ptr: *const u8, len: usize) -> u32 {
    with(|s| {
        if len > rwgpu_save_limit() as usize {
            return save_error(s, Diagnostic::new(&codes::SAVE_LIMIT, "save file exceeds the size limit"));
        }
        if ptr.is_null() {
            return save_error(s, Diagnostic::new(&codes::SAVE_INVALID, "missing save data"));
        }
        // SAFETY: the caller provides len initialized bytes in linear memory.
        let bytes = unsafe { std::slice::from_raw_parts(ptr, len) };
        let Ok(text) = std::str::from_utf8(bytes) else {
            return save_error(s, Diagnostic::new(&codes::SAVE_INVALID, "save file is not UTF-8"));
        };
        replace(s, Some(text), false)
    })
}

/// Available construction operations (bit 0 undo, bit 1 redo).
#[unsafe(no_mangle)]
pub extern "C" fn rwgpu_history() -> u32 {
    with(|s| s.session.as_ref().map_or(0, |p| u32::from(p.can_undo()) | (u32::from(p.can_redo()) << 1)))
}

/// Undo the last construction. Same return convention as [`rwgpu_restore`].
#[unsafe(no_mangle)]
pub extern "C" fn rwgpu_undo() -> u32 {
    with(|s| replace(s, None, false))
}

/// Redo a construction. Same return convention as [`rwgpu_restore`].
#[unsafe(no_mangle)]
pub extern "C" fn rwgpu_redo() -> u32 {
    with(|s| replace(s, None, true))
}

/// One fixed step. `pressed`/`down` are action bit masks (up=1, down=2,
/// left=4, right=8, confirm=16, cancel=32); `tap` bit 0 adds a tap at
/// (tap_x, tap_y), and `tap` bit 1 adds a held touch at (tap_x, tap_y) in frame pixels.
#[unsafe(no_mangle)]
pub extern "C" fn rwgpu_step(pressed: u32, down: u32, tap: u32, tap_x: f32, tap_y: f32) {
    with(|s| {
        if let Some(session) = s.session.as_mut() {
            let live = LiveInput {
                pressed: ActionSet::from_bits(pressed),
                down: ActionSet::from_bits(down),
                taps: if tap & 1 != 0 { vec![(tap_x, tap_y)] } else { vec![] },
                held_taps: if tap & 2 != 0 { vec![(tap_x, tap_y)] } else { vec![] },
            };
            session.step(&live);
        }
    })
}

/// A two-finger city camera move in frame pixels. The window, WebGPU
/// player and CPU fallback all use the same ground projection.
#[cfg(feature = "city-builder")]
#[unsafe(no_mangle)]
pub extern "C" fn rwgpu_city_camera(x: f32, y: f32, u: f32, v: f32, zoom: f32, turn: f32) {
    with(|s| {
        if let Some(session) = s.session.as_mut()
            && let Some(m) = session.grab_move([x, y], [u, v], zoom, turn)
        {
            session.move_camera(&m);
        }
    });
}

/// Step (with scripted input only) until `frame`.
#[unsafe(no_mangle)]
pub extern "C" fn rwgpu_run_to(frame: u32) {
    with(|s| {
        if let Some(session) = s.session.as_mut() {
            session.run_to(frame as u64);
        }
    })
}

/// Paint the current frame; returns a pointer to width*height*4 RGBA bytes,
/// valid until the next `rwgpu_render`, `rwgpu_present` or `rwgpu_start`.
/// It always paints. A page that draws every frame calls `rwgpu_present`.
#[unsafe(no_mangle)]
pub extern "C" fn rwgpu_render() -> *const u8 {
    with(|s| {
        s.presenter.reset();
        if let Some(session) = &s.session {
            s.presenter.present(session);
        }
        s.presenter.pixels().as_ptr()
    })
}

/// Bring the pixel buffer up to date, repainting only if the picture
/// changed. Returns 1 when the pixels at `rwgpu_pixels` are new and the
/// page should show them, 0 when they are the ones it already has. The first
/// call after `rwgpu_start` returns 1.
#[unsafe(no_mangle)]
pub extern "C" fn rwgpu_present() -> u32 {
    with(|s| match &s.session {
        Some(session) => s.presenter.present(session) as u32,
        None => 0,
    })
}

/// Pointer to the pixel buffer `rwgpu_present` keeps: width*height*4 RGBA
/// bytes, valid until the next `rwgpu_render`, `rwgpu_present` or `rwgpu_start`.
#[unsafe(no_mangle)]
pub extern "C" fn rwgpu_pixels() -> *const u8 {
    with(|s| s.presenter.pixels().as_ptr())
}

#[unsafe(no_mangle)]
pub extern "C" fn rwgpu_width() -> u32 {
    with(|s| s.session.as_ref().map_or(0, |x| x.view.width))
}

#[unsafe(no_mangle)]
pub extern "C" fn rwgpu_height() -> u32 {
    with(|s| s.session.as_ref().map_or(0, |x| x.view.height))
}

#[unsafe(no_mangle)]
pub extern "C" fn rwgpu_frame() -> u32 {
    with(|s| s.session.as_ref().map_or(0, |x| x.frame() as u32))
}

#[unsafe(no_mangle)]
pub extern "C" fn rwgpu_tick_rate() -> u32 {
    with(|s| s.session.as_ref().map_or(60, |x| x.project.sim.tick_rate))
}

/// Frames the loaded input script asks for (0 if none).
#[unsafe(no_mangle)]
pub extern "C" fn rwgpu_script_frames() -> u32 {
    with(|s| s.session.as_ref().and_then(|x| x.script_frames()).unwrap_or(0) as u32)
}

/// Writes the state hash (16 hex digits) to the output buffer.
#[unsafe(no_mangle)]
pub extern "C" fn rwgpu_hash() -> u32 {
    with(|s| {
        let h = s.session.as_ref().map(Session::hash_hex).unwrap_or_default();
        set_out(s, h)
    })
}

/// Writes the current step's sound list JSON (`{"sounds":[...],"music":...}`)
/// to the output buffer (ADR 0043).
#[unsafe(no_mangle)]
pub extern "C" fn rwgpu_sounds() -> u32 {
    with(|s| {
        let json = s
            .session
            .as_ref()
            .map(|x| x.sound_list().to_json().to_compact())
            .unwrap_or_else(|| "{\"sounds\":[]}".to_string());
        set_out(s, json)
    })
}

/// Writes the image hash of the current frame to the output buffer. It is
/// the hash of the painted pixels, which equal the reference renderer's
/// (`rwgpu shot`); painting keeps the frame report out of the web module.
#[unsafe(no_mangle)]
pub extern "C" fn rwgpu_image_hash() -> u32 {
    with(|s| {
        let h = match &s.session {
            Some(x) => {
                let mut rgba = Vec::new();
                x.paint(&mut rgba);
                rwgpuengine_core::hash::hex(rwgpuengine_core::hash::fnv1a64(&rgba))
            }
            None => String::new(),
        };
        set_out(s, h)
    })
}

/// Writes the world JSON (like `rwgpu inspect --json`) to the output buffer.
#[unsafe(no_mangle)]
pub extern "C" fn rwgpu_inspect() -> u32 {
    with(|s| {
        let j = s.session.as_ref().map(|x| x.inspect(&InspectOptions::default())).unwrap_or(Json::Null);
        set_out(s, j.to_compact())
    })
}

/// Writes events from frame `since` on, as a JSON array.
#[unsafe(no_mangle)]
pub extern "C" fn rwgpu_events(since: u32) -> u32 {
    with(|s| {
        let j = match &s.session {
            Some(x) => Json::Arr(
                x.world
                    .events
                    .all()
                    .iter()
                    .filter(|e| e.frame >= since as u64)
                    .map(|e| dump::event_json(&x.world, e))
                    .collect(),
            ),
            None => Json::array(),
        };
        set_out(s, j.to_compact())
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn out() -> String {
        with(|s| String::from_utf8(s.out.clone()).unwrap())
    }

    #[test]
    fn live_save_round_trips_through_native_and_failed_restore_keeps_the_session() {
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/tiny_town");
        let vfs = Vfs::from_dir(&root).unwrap();
        let bundle = vfs.to_bundle();
        // SAFETY: pointers refer to the live bundle or an empty string.
        unsafe {
            assert_eq!(rwgpu_set_bundle(bundle.as_ptr(), bundle.len()), 0);
            assert_eq!(rwgpu_start(std::ptr::null(), 0, std::ptr::null(), 0), 0);
        }
        rwgpu_step(0, 0, 1, 384., 192.); // Build a house.
        rwgpu_hash();
        let built = out();
        assert_eq!(rwgpu_save(), 0, "{}", out());
        let native = Session::restore(&vfs, &out(), Game::data_only()).unwrap();
        assert_eq!(native.hash_hex(), built);

        // Tiny Town uses data rules and doesn't mark construction edits.
        assert_eq!(rwgpu_history(), 0);
        assert_eq!(rwgpu_undo(), 1);
        assert!(out().contains("E0320"));
        rwgpu_hash();
        assert_eq!(out(), built);
        rwgpu_run_to(4);
        assert_eq!(rwgpu_present(), 1);
        let restore = |bytes: &[u8]| {
            // SAFETY: the slice is valid for the duration of this call.
            unsafe { rwgpu_restore(bytes.as_ptr(), bytes.len()) }
        };
        for bad in [&b"incomplete"[..], &[255], &vec![0; rwgpu_save_limit() as usize + 1]] {
            assert_eq!(restore(bad), 1);
            assert!(out().contains(if bad.len() > rwgpu_save_limit() as usize { "E0318" } else { "E0316" }));
            assert_eq!(rwgpu_frame(), 4);
            assert_eq!(rwgpu_present(), 0);
        }
        assert_eq!(restore(native.save().unwrap().as_bytes()), 0);
        assert!(out().contains("scenes/island.toml"));
        assert_eq!(rwgpu_frame(), 1);
        assert_eq!(rwgpu_present(), 1);
        rwgpu_hash();
        assert_eq!(out(), built);
    }

    #[test]
    fn construction_history_survives_a_save_after_undo() {
        struct Build;
        impl rwgpuengine_sim::System for Build {
            const NAME: &'static str = "build";
            const RUNS: rwgpuengine_sim::Phase = rwgpuengine_sim::Phase::AfterInput;
            fn step(&self, step: &mut rwgpuengine_sim::Step) {
                if step.construction_enabled(0) {
                    step.set(step.find("town").unwrap(), "roads", 1_i64);
                    step.built(0);
                }
            }
        }
        use_game(|| Game::new("builder").system(Build));
        let mut vfs = Vfs::new();
        vfs.insert("rwgpu.toml", "[project]\nname = \"town\"");
        vfs.insert(
            "scenes/main.toml",
            "[scene]\nname = \"meadow\"\nsystems = [\"build\"]\n[[entity]]\nname = \"town\"\nprops = { roads = 0 }",
        );
        let bundle = vfs.to_bundle();
        // SAFETY: pointers refer to the live bundle or an empty string.
        unsafe {
            assert_eq!(rwgpu_set_bundle(bundle.as_ptr(), bundle.len()), 0);
            assert_eq!(rwgpu_start(std::ptr::null(), 0, std::ptr::null(), 0), 0, "{}", out());
        }
        rwgpu_step(0, 0, 1, 10., 10.);
        rwgpu_hash();
        let built = out();
        assert_eq!(rwgpu_history(), 1);
        assert_eq!(rwgpu_undo(), 0, "{}", out());
        assert_eq!(rwgpu_history(), 2);
        rwgpu_hash();
        assert_ne!(out(), built);
        assert_eq!(rwgpu_save(), 0);
        let saved = out();
        // SAFETY: the buffer is owned by saved.
        unsafe {
            assert_eq!(rwgpu_restore(saved.as_ptr(), saved.len()), 0);
        }
        assert_eq!(rwgpu_redo(), 0, "{}", out());
        rwgpu_hash();
        assert_eq!(out(), built);
    }

    #[test]
    fn abi_round_trip_matches_the_native_runtime() {
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/iso_garden");
        let vfs = Vfs::from_dir(&root).unwrap();
        let bundle = vfs.to_bundle();
        let input = "tests/walkthrough.toml";
        // SAFETY: pointers come from live Rust strings.
        unsafe {
            assert_eq!(rwgpu_set_bundle(bundle.as_ptr(), bundle.len()), 0);
            assert_eq!(rwgpu_start(std::ptr::null(), 0, input.as_ptr(), input.len()), 0, "{}", out());
        }
        assert_eq!(rwgpu_script_frames(), 300);
        rwgpu_run_to(300);
        rwgpu_hash();
        let web_hash = out();

        let cfg = SessionConfig { script: Some(input.into()), ..Default::default() };
        let mut native = Session::load(&vfs, &cfg, Game::data_only()).unwrap();
        native.run_to(300);
        assert_eq!(web_hash, native.hash_hex());
        assert_eq!(rwgpu_width(), 640);
        assert!(!rwgpu_render().is_null());
    }

    #[test]
    fn present_repaints_only_when_the_picture_changes() {
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/iso_garden");
        let vfs = Vfs::from_dir(&root).unwrap();
        let bundle = vfs.to_bundle();
        let input = "tests/walkthrough.toml";
        let start = || {
            // SAFETY: pointers come from live Rust strings.
            unsafe {
                assert_eq!(rwgpu_set_bundle(bundle.as_ptr(), bundle.len()), 0);
                assert_eq!(rwgpu_start(std::ptr::null(), 0, input.as_ptr(), input.len()), 0, "{}", out());
            }
        };
        let shown = || with(|s| s.presenter.pixels().to_vec());
        let reference = || with(|s| s.session.as_ref().unwrap().render().0.rgba);
        assert_eq!(rwgpu_present(), 0, "no session yet");

        start();
        assert_eq!((rwgpu_present(), rwgpu_present()), (1, 0), "first frame once");
        assert!(shown() == reference());
        assert_eq!(rwgpu_pixels(), with(|s| s.presenter.pixels().as_ptr()));

        // The walkthrough's first input is at frame 10. Over the first 40
        // frames some change the picture and most do not; a frame may be
        // skipped only if the reference picture is the same.
        let first = shown();
        let (mut repaints, mut skips) = (0, 0);
        for frame in 1..=40 {
            let before = reference();
            rwgpu_run_to(frame);
            if rwgpu_present() == 1 {
                repaints += 1;
                assert!(shown() == reference(), "frame {frame}");
            } else {
                skips += 1;
                assert!(reference() == before, "frame {frame}: a change was skipped");
            }
        }
        assert!(repaints >= 1 && skips > repaints, "{repaints} repaints, {skips} skips");

        // rwgpu_render always paints, into the same buffer.
        let moved = shown();
        assert!(moved != first);
        assert_eq!(rwgpu_render(), rwgpu_pixels());
        assert!(shown() == moved);
        assert_eq!(rwgpu_present(), 0);

        // A restart shows its first frame again.
        start();
        assert_eq!(rwgpu_present(), 1);
        assert!(shown() != moved && shown() == reference());
    }

    #[test]
    fn start_errors_come_back_as_json() {
        let mut vfs = Vfs::new();
        vfs.insert("rwgpu.toml", "[project]\nname = \"x\"\n");
        let bundle = vfs.to_bundle();
        // SAFETY: pointers come from live Rust strings.
        unsafe {
            assert_eq!(rwgpu_set_bundle(bundle.as_ptr(), bundle.len()), 0);
            assert_eq!(rwgpu_start(std::ptr::null(), 0, std::ptr::null(), 0), 1);
        }
        let j = Json::parse(&out()).unwrap();
        assert_eq!(j.pointer("diagnostics/0/code").and_then(Json::as_str), Some("E0204"));
    }
}
