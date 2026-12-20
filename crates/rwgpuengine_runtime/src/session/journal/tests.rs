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
    assert_eq!(restored.journal.undo, [(0, 0), (0, 1), (0, 2), (1, 0)]);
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

#[test]
fn exceeding_limits_disables_saving_but_never_stops_gameplay() {
    let vfs = project();
    let mut s = start(&vfs, false);
    s.journal.inputs = " ".repeat(SAVE_BYTES.get());
    s.step(&taps(&[1]));
    assert_eq!(s.save().unwrap_err().code, "E0318");
    assert!(!s.can_undo());
    let capped = s.journal.inputs.len();
    s.step(&taps(&[2]));
    assert_eq!(plots(&s), 6);
    assert_eq!(s.journal.inputs.len(), capped);
    let mut s = start(&vfs, false);
    s.world.frame = SAVE_FRAMES.value;
    s.step(&taps(&[3]));
    assert_eq!(plots(&s), 8);
    assert_eq!(s.save().unwrap_err().code, "E0318");
    let mut s = start(&vfs, false);
    s.step(&LiveInput { taps: vec![(99., 0.); TAPS_PER_STEP.get() + 1], ..Default::default() });
    assert_eq!(s.save().unwrap_err().code, "E0305");
}
