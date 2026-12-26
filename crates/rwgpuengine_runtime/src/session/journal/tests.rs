use super::*;
use crate::{Phase, Step, System};
use rwgpuengine_data::PropValue;

// Treat a tap's integer x as a plot. A second tap on an occupied plot
// is refused; down, pressed and held points independently affect state.
struct Build;
impl System for Build {
    const NAME: &'static str = "build";
    const RUNS: Phase = Phase::AfterInput;
    fn step(&self, w: &mut Step) {
        let id = w.find("town").unwrap();
        let keys = w.input().down.bits() + 64 * w.input().pressed.bits();
        let points =
            w.input().held_taps.iter().map(|t| i64::from(t.x.to_bits()) + i64::from(t.y.to_bits())).sum::<i64>();
        let value = w.int(id, "score").unwrap() + i64::from(keys) + points;
        w.set(id, "score", value);
        for tap in 0..w.input().taps.len() {
            let x = w.input().taps[tap].x as i32;
            if !(0..16).contains(&x) || !w.construction_enabled(tap) {
                continue;
            }
            let mask = 1i64 << x;
            let previous = w.int(id, "plots").unwrap();
            if previous & mask == 0 {
                w.set(id, "plots", previous | mask);
                w.built(tap);
            }
        }
        #[cfg(feature = "city")]
        if w.frame() == 0 {
            w.city_zoom(1.25);
        }
    }
}

fn game() -> Game {
    Game::new("journal").system(Build)
}

fn project() -> Vfs {
    let mut vfs = Vfs::new();
    vfs.insert("rwgpu.toml", "[project]\nname=\"journal\"\n");
    vfs.insert(
        "scenes/main.toml",
        r#"
[scene]
systems=["build"]
[ground]
size=[10,10]
[[entity]]
name="town"
pos=[2,3]
props={plots=0,score=0}
"#,
    );
    vfs.insert(
        "tests/sample.toml",
        r#"
[test]
frames=3
[[input]]
frame=0
camera={turn=34,zoom=1.25,pan=[1,-1]}
[[input]]
frame=0
tap=[1,2]
[[input]]
frame=1
hold="down"
for=2
"#,
    );
    vfs
}

fn start(vfs: &Vfs, script: bool) -> Session {
    let cfg =
        SessionConfig { scene: None, script: script.then(|| "tests/sample.toml".to_owned()), seed: Some(u64::MAX) };
    Session::load(vfs, &cfg, game()).unwrap()
}

fn roundtrip(vfs: &Vfs, s: &Session) -> Session {
    let text = s.save().unwrap();
    let out = Session::restore(vfs, &text, game()).unwrap();
    assert_eq!(out.state_hash(), s.state_hash());
    assert_eq!(out.camera_hash(), s.camera_hash());
    assert_eq!(out.save().unwrap(), text);
    out
}

fn taps(xs: &[u8]) -> LiveInput {
    LiveInput { taps: xs.iter().map(|&x| (f32::from(x), 1.0)).collect(), ..Default::default() }
}

fn plots(s: &Session) -> i64 {
    match s.world.get(s.lookup("town").unwrap()).unwrap().props.get("plots") {
        Some(PropValue::Int(value)) => *value,
        _ => panic!("missing plots"),
    }
}

#[test]
fn live_and_scripted_inputs_and_trailing_camera_replay_exactly_once() {
    let mut vfs = project();
    let mut s = start(&vfs, true);
    let movement = CameraMove {
        view: Some(CameraView::Perspective),
        zoom: f32::from_bits(0x3f800001),
        pan: [-0.0, -1.0],
        turn: 12.345,
    };
    s.move_camera(&movement);
    s.step(&LiveInput {
        pressed: ActionSet::from_bits(16),
        down: ActionSet::from_bits(9),
        held_taps: vec![(0.125, -0.0), (4.0, 3.0)],
        ..taps(&[2, 3])
    });
    s.step(&taps(&[4]));
    s.run_to(21);
    s.move_camera(&movement);
    s.move_camera(&CameraMove { view: Some(CameraView::Iso), ..movement });
    let data = Save::decode(&s.save().unwrap()).unwrap();
    assert_eq!(data.journal.lines().count(), 5);
    assert_eq!(data.seed, u64::MAX);
    assert!(data.journal.contains("2147483648"));
    assert_eq!(plots(&s), 30);
    vfs.insert("Cargo.toml", "irrelevant native tool");
    let mut restored = roundtrip(&vfs, &s);
    assert_eq!(restored.journal.undo, [Edit::new(0, 0), Edit::new(0, 1), Edit::new(0, 2), Edit::new(1, 0)]);
    s.step(&taps(&[6]));
    restored.step(&taps(&[6]));
    assert_eq!(s.save().unwrap(), restored.save().unwrap());
}

#[cfg(feature = "city-builder")]
#[test]
fn game_zoom_runs_after_input_and_is_not_a_recorded_gesture() {
    let mut vfs = project();
    vfs.insert("rwgpu.toml", "[project]\nname=\"journal\"\ntemplate=\"city-builder\"\n");
    let mut s = start(&vfs, false);
    let z = s.camera.zoom;
    s.step(&LiveInput::default());
    assert_eq!(s.camera.zoom, 1.25 * z);
    assert!(s.journal.inputs.is_empty());
    roundtrip(&vfs, &s);
}

#[test]
fn undo_redo_use_combined_tap_indices_and_branch_only_on_success() {
    let vfs = project();
    let mut s = start(&vfs, true);
    s.step(&taps(&[2, 3, 25]));
    s.run_to(4);
    assert!(s.can_undo() && !s.can_redo());
    let original = s.save().unwrap();
    let once = s.undo(&vfs, game()).unwrap();
    assert_eq!(once.frame(), 4);
    assert_eq!(plots(&once), 6);
    let twice = roundtrip(&vfs, &once.undo(&vfs, game()).unwrap());
    assert_eq!(plots(&twice), 2);
    let empty = twice.undo(&vfs, game()).unwrap();
    assert_eq!(plots(&empty), 0);
    assert!(!empty.can_undo() && empty.can_redo());
    assert_eq!(empty.undo(&vfs, game()).unwrap_err()[0].code, "E0320");
    let again = twice.redo(&vfs, game()).unwrap().redo(&vfs, game()).unwrap();
    assert_eq!(again.save().unwrap(), original);
    let mut branch = twice;
    branch.step(&taps(&[25])); // refused, redo stays open
    assert_eq!(plots(&branch.redo(&vfs, game()).unwrap()), 6);
    branch.step(&taps(&[4]));
    let branch = roundtrip(&vfs, &branch);
    assert!(branch.can_undo() && !branch.can_redo());
    assert_eq!(branch.redo(&vfs, game()).unwrap_err()[0].code, "E0320");
    assert_eq!(plots(&branch), 18);
    assert_eq!(plots(&branch.undo(&vfs, game()).unwrap()), 2);
    assert_eq!(s.save().unwrap(), original);
}

#[test]
fn undo_fails_closed_if_it_would_commit_a_later_refusal() {
    let vfs = project();
    let mut s = start(&vfs, false);
    s.step(&taps(&[2]));
    s.step(&taps(&[2]));
    let prior = s.save().unwrap();
    assert_eq!(s.undo(&vfs, game()).unwrap_err()[0].code, "E0319");
    assert_eq!(s.save().unwrap(), prior);
}

#[test]
fn game_version_is_checked_before_a_future_code_change_can_affect_play() {
    let vfs = project();
    let first = || game().with_version("1.0.0");
    let s = Session::load(&vfs, &SessionConfig::default(), first()).unwrap();
    let text = s.save().unwrap();
    assert_eq!(Save::decode(&text).unwrap().game_version.as_deref(), Some("1.0.0"));
    Session::restore(&vfs, &text, first()).unwrap();
    for other in [game(), game().with_version("1.1.0")] {
        let error = Session::restore(&vfs, &text, other).unwrap_err();
        assert_eq!(error[0].code, "E0317");
        assert!(error[0].message.contains("1.0.0"));
    }
}

#[test]
fn rejects_other_projects_scripts_games_and_replay_divergence() {
    let mut vfs = project();
    let s = start(&vfs, true);
    let text = s.save().unwrap();
    assert_eq!(Session::restore(&vfs, &text, Game::data_only()).unwrap_err()[0].code, "E0317");
    let mut data = Save::decode(&text).unwrap();
    data.state ^= 1;
    assert_eq!(Session::restore(&vfs, &data.encode().unwrap(), game()).unwrap_err()[0].code, "E0319");
    data.state ^= 1;
    data.camera ^= 1;
    assert_eq!(Session::restore(&vfs, &data.encode().unwrap(), game()).unwrap_err()[0].code, "E0319");
    vfs.insert("tests/sample.toml", "[test]\nframes=3\n");
    assert_eq!(Session::restore(&vfs, &text, game()).unwrap_err()[0].code, "E0317");
}

#[test]
fn rejects_invalid_rows_even_with_a_recomputed_checksum() {
    let vfs = project();
    let mut s = start(&vfs, false);
    s.run_to(3);
    let mut data = Save::decode(&s.save().unwrap()).unwrap();
    for row in [
        "0 b 4\n",
        "0 i 64 0 0 0\n",
        "0 i 0 0 257 0\n",
        "0 i 0 0 0 0\n",
        "0 i 0 0 1 0 1\n",
        "0 i 0 1 0 0 0\n",
        "0 i 0 0 1 0 2143289344 0\n",
        "0 c 1 2139095040 1 1 1\n",
        "0 c 3 0 1 0 0\n",
        "0 i 1 0 0 0\n0 c 1 1 1 1 1\n",
        "0 r 0\n",
        "2 s 0\n2 r 0\n",
        "0 s 256\n",
        "1 i 1 0 0 0\n0 i 1 0 0 0\n",
        "3 i 1 1 0 0\n",
        "4 c 0 1 1 1 1\n",
        "0 c 0 0 0 0 0",
        "00 c 0 1 1 1 1\n",
        "\n",
    ] {
        data.journal = row.to_owned();
        assert_eq!(Session::restore(&vfs, &data.encode().unwrap(), game()).unwrap_err()[0].code, "E0316", "{row:?}");
    }
}

/// Captured by running this test game in a clean archive of ca8dc35.
/// The save contains a scripted tap, two subsequent branches, held input,
/// the maximum seed and two camera gestures after the final step.
#[test]
fn format_one_from_ca8dc35_resumes_and_redoes_the_same_game() {
    use rwgpuengine_core::{ENGINE_VERSION, hash::hex};
    let saved = include_str!("ca8dc35.rwsave");
    let vfs = project();
    let make = || game().with_version("1.0.0");
    let original = Session::restore(&vfs, saved, make());
    // New minor series must reject these original bytes, but the same
    // journal can still test the replay rules under a test-only envelope.
    let (header, rest) = saved.split_once("checksum ").unwrap();
    let (checksum, body) = rest.split_once('\n').unwrap();
    let digest = |h: &str| hex(Hasher64::new().bytes(h.as_bytes()).bytes(body.as_bytes()).finish());
    assert_eq!(digest(header), checksum);
    let header = header.replacen("engine 0.3.0\n", &format!("engine {ENGINE_VERSION}\n"), 1);
    let wrapped = format!("{header}checksum {}\n{body}", digest(&header));
    let loaded = if ENGINE_VERSION.starts_with("0.3.") {
        original.unwrap()
    } else {
        assert_eq!(original.unwrap_err()[0].code, "E0317");
        Session::restore(&vfs, &wrapped, make()).unwrap()
    };
    assert_eq!(loaded.frame(), 22);
    assert_eq!(loaded.hash_hex(), "5256875c4c60217a");
    assert_eq!(loaded.camera_hash(), 0xcafa30d3bff607d6);
    assert_eq!(plots(&loaded), 46);
    // A compatible patch migrates only the engine and checksum.
    assert_eq!(loaded.save().unwrap(), wrapped);
    let mut resumed = loaded.redo(&vfs, make()).unwrap();
    assert_eq!(resumed.hash_hex(), "b413ac84b0eaebba");
    assert_eq!(plots(&resumed), 110);
    resumed.step(&taps(&[7]));
    assert_eq!(resumed.hash_hex(), "b3fe06d7a3c8a337");
    assert_eq!(plots(&resumed), 238);
}

#[test]
fn final_frame_includes_trailing_camera_and_play_continues_past_it() {
    let mut vfs = project();
    vfs.insert("scenes/main.toml", "[scene]\nname=\"idle\"\n");
    let mut s = start(&vfs, false);
    s.run_to(SAVE_FRAMES.value);
    s.move_camera(&CameraMove { view: None, zoom: 1.5, turn: 35., pan: [0., 0.] });
    let mut loaded = roundtrip(&vfs, &s);
    assert_eq!(loaded.camera.turn, 35.);
    loaded.step(&LiveInput::default());
    assert_eq!(loaded.frame(), SAVE_FRAMES.value + 1);
    assert_eq!(loaded.save().unwrap_err().code, "E0318");
}

/// Fill a real recording exactly to a byte target. The pan bit patterns
/// 0 and 10 differ by one digit, so no padding bytes or fabricated header
/// are needed. They leave the camera stationary.
fn filled(vfs: &Vfs, target: usize) -> Session {
    let mut s = start(vfs, false);
    s.step(&taps(&[1]));
    let movement = CameraMove { view: None, zoom: 1., turn: 0., pan: [0., 0.] };
    let before = s.save().unwrap().len();
    s.move_camera(&movement);
    let bytes = s.save().unwrap().len() - before;
    let (rows, extra) = ((target - before) / bytes, (target - before) % bytes);
    for i in 1..rows {
        let x = if i <= extra { f32::from_bits(10) } else { 0. };
        s.move_camera(&CameraMove { pan: [x, 0.], ..movement });
    }
    assert_eq!(s.save().unwrap().len(), target);
    s
}

#[test]
fn exact_byte_limit_round_trips_and_undo_cannot_leave_an_unsaveable_session() {
    let vfs = project();
    let full = filled(&vfs, SAVE_BYTES.get());
    let mut loaded = roundtrip(&vfs, &full);
    assert_eq!(loaded.undo(&vfs, game()).unwrap_err()[0].code, "E0318");
    assert_eq!(loaded.save().unwrap(), full.save().unwrap());
    loaded.step(&taps(&[2]));
    assert_eq!(loaded.save().unwrap_err().code, "E0318");
    assert_eq!(plots(&loaded), 6);

    let just_enough = filled(&vfs, SAVE_BYTES.get() - "0 r 0\n".len());
    let undone = just_enough.undo(&vfs, game()).unwrap();
    assert_eq!(undone.save().unwrap().len(), SAVE_BYTES.get());
    let restored = roundtrip(&vfs, &undone);
    assert_eq!(restored.redo(&vfs, game()).unwrap().save().unwrap(), just_enough.save().unwrap());
}

#[test]
fn many_short_valid_taps_fit_even_when_the_same_number_of_markers_would_not() {
    struct Count;
    impl System for Count {
        const NAME: &'static str = "build";
        const RUNS: Phase = Phase::AfterInput;
        fn step(&self, w: &mut Step) {
            let id = w.find("town").unwrap();
            let mut count = w.int(id, "score").unwrap();
            for tap in 0..w.input().taps.len() {
                if w.construction_enabled(tap) {
                    w.built(tap);
                    count += 1;
                }
            }
            w.set(id, "score", count);
        }
    }
    let vfs = project();
    let make = || Game::new("counter").system(Count);
    let mut s = Session::load(&vfs, &SessionConfig::default(), make()).unwrap();
    let taps = LiveInput { taps: vec![(0., 0.); TAPS_PER_STEP.get()], ..Default::default() };
    let steps = SAVE_BYTES.get() / "0 s 0\n".len() / taps.taps.len() + 1;
    for _ in 0..steps {
        s.step(&taps);
    }
    let text = s.save().unwrap();
    assert!(text.len() < SAVE_BYTES.get());
    drop(s);
    let loaded = Session::restore(&vfs, &text, make()).unwrap();
    assert_eq!(loaded.journal.undo.len(), steps * taps.taps.len());
    assert_eq!(loaded.save().unwrap(), text);
}

#[test]
fn skipped_recording_and_invalid_input_never_produce_a_save() {
    let vfs = project();
    let mut s = start(&vfs, false);
    s.world.tick(&Default::default(), &mut rwgpuengine_sim::NoSystems);
    assert_eq!(s.save().unwrap_err().code, "E0316");
    s.step(&taps(&[1]));
    assert_eq!(s.save().unwrap_err().code, "E0316");
    let mut s = start(&vfs, false);
    s.move_camera(&CameraMove { view: None, zoom: 1., pan: [f32::NAN, 1.], turn: 0. });
    assert_eq!(s.save().unwrap_err().code, "E0316");
    let mut s = start(&vfs, false);
    s.step(&LiveInput { taps: vec![(99., 0.); TAPS_PER_STEP.get() + 1], ..Default::default() });
    assert_eq!(s.save().unwrap_err().code, "E0305");
}
