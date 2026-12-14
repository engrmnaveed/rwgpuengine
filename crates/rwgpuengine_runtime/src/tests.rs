use std::path::PathBuf;

use rwgpuengine_data::{Action, CameraMove, CameraView, InputDef, InputKind, Vfs};

use crate::playtest::run_playtest;
use crate::present::Presenter;
use crate::session::{InspectOptions, LiveInput, Script, Session, SessionConfig};
use rwgpuengine_sim::Game;

fn example(name: &str) -> Vfs {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../examples").join(name);
    Vfs::from_dir(&root).unwrap_or_else(|e| panic!("examples/{name}: {e}"))
}

fn garden() -> Vfs {
    example("iso_garden")
}

#[test]
fn script_press_and_hold() {
    let s = Script::new(vec![
        InputDef { frame: 2, kind: InputKind::Press(Action::Up) },
        InputDef { frame: 5, kind: InputKind::Hold(Action::Left, 3) },
        InputDef { frame: 6, kind: InputKind::Tap(1.0, 2.0) },
        InputDef { frame: 10, kind: InputKind::HoldTap(56.0, 307.0, 4) },
    ]);
    let f2 = s.at(2);
    assert!(
        f2.pressed.contains(Action::Up)
            && f2.down.contains(Action::Up)
            && f2.taps.is_empty()
            && f2.held_taps.is_empty()
    );
    let f5 = s.at(5);
    assert!(f5.pressed.contains(Action::Left) && f5.down.contains(Action::Left));
    let f6 = s.at(6);
    assert!(!f6.pressed.contains(Action::Left) && f6.down.contains(Action::Left) && f6.taps == vec![(1.0, 2.0)]);
    assert!(s.at(8).down.is_empty());
    // Held tap sends `held_taps` across frames 10..14 and fires `taps` on release (frame 14), matching players.
    let f10 = s.at(10);
    assert!(f10.taps.is_empty() && f10.held_taps == vec![(56.0, 307.0)]);
    let f13 = s.at(13);
    assert!(f13.taps.is_empty() && f13.held_taps == vec![(56.0, 307.0)]);
    let f14 = s.at(14);
    assert!(f14.held_taps.is_empty() && f14.taps == vec![(56.0, 307.0)]);
    let f15 = s.at(15);
    assert!(f15.taps.is_empty() && f15.held_taps.is_empty());
}

#[test]
fn example_playtests_pass() {
    let vfs = garden();
    for path in ["tests/walkthrough.toml", "tests/closed_gate.toml"] {
        let run = run_playtest(&vfs, path, Game::data_only()).unwrap_or_else(|d| panic!("{path}: {d:#?}"));
        assert!(run.failures.is_empty(), "{path}: {:#?}", run.failures);
        assert!(run.expects_checked >= 3, "{path}");
    }
}

#[test]
fn coin_vault_playtests_pass_and_check_clean() {
    let vfs = example("coin_vault");
    let report = rwgpuengine_data::check_project(&vfs);
    assert!(report.diagnostics.is_empty(), "{:#?}", report.diagnostics);
    for path in &report.playtests {
        let run = run_playtest(&vfs, path, Game::data_only()).unwrap_or_else(|d| panic!("{path}: {d:#?}"));
        assert!(run.failures.is_empty(), "{path}: {:#?}", run.failures);
    }
    assert_eq!(report.playtests.len(), 4);
}

#[test]
fn sessions_are_deterministic_and_replayable() {
    let vfs = garden();
    let cfg = SessionConfig { script: Some("tests/walkthrough.toml".into()), ..Default::default() };
    let mut a = Session::load(&vfs, &cfg, Game::data_only()).unwrap();
    let mut b = Session::load(&vfs, &cfg, Game::data_only()).unwrap();
    a.run_to(300);
    // Stepping in uneven chunks must not matter.
    for f in [1, 7, 150, 151, 299, 300] {
        b.run_to(f);
    }
    assert_eq!(a.hash_hex(), b.hash_hex());
    assert_eq!(a.render().0.image_hash(), b.render().0.image_hash());

    let other_seed = SessionConfig { seed: Some(99), ..cfg };
    let mut c = Session::load(&vfs, &other_seed, Game::data_only()).unwrap();
    c.run_to(300);
    assert_ne!(a.hash_hex(), c.hash_hex(), "the hen wanders differently");
}

#[test]
fn failing_expectations_explain_themselves() {
    let mut vfs = garden();
    vfs.insert(
        "tests/wrong.toml",
        "[test]\nframes = 20\n[[input]]\nframe = 1\npress = \"right\"\n[[expect]]\nentity = \"player\"\npos = [5, 5]\n",
    );
    let run = run_playtest(&vfs, "tests/wrong.toml", Game::data_only()).unwrap();
    let d = &run.failures[0];
    assert_eq!(d.code, "E0401");
    assert_eq!(d.message, "expected `player` pos = [5, 5, 0] (found [2, 1, 0]) at frame 20");
    assert_eq!(d.line, Some(7), "points at the entity being checked");
    assert!(d.notes[0].contains("moved right from (1, 1) to (2, 1)"), "{:?}", d.notes);
    assert!(d.hint.as_deref().unwrap().contains("rwgpu inspect --input tests/wrong.toml --frame 20"));
}

#[test]
fn live_taps_resolve_against_the_drawn_frame() {
    let mut vfs = garden();
    vfs.insert("scenes/garden.toml", vfs.get("scenes/garden.toml").unwrap().replace("enabled = false", ""));
    let mut s = Session::load(&vfs, &SessionConfig::default(), Game::data_only()).unwrap();
    let player = s.world.find("player").unwrap();
    let [x, y] = s.screen_point([1.0, 1.0, 0.0]).unwrap();
    s.step(&LiveInput { taps: vec![(x, y - 10.0)], ..Default::default() });
    let tap = &s.world.events.all()[0];
    assert_eq!(tap.entity, Some(player), "{}", tap.message);
    let j = s.inspect(&InspectOptions { entity: Some("player".into()), events: true, ..Default::default() });
    assert_eq!(j.pointer("entities/0/name").and_then(|v| v.as_str()), Some("player"));
    assert_eq!(j.pointer("events/0/kind").and_then(|v| v.as_str()), Some("tap"));
}

#[test]
fn event_expects_match_the_subject_and_filter_by_reason() {
    let mut vfs = garden();
    let base = vfs.get("tests/closed_gate.toml").unwrap().split("[[expect]]").next().unwrap().to_string();
    let with = |expect: &str| format!("{base}[[expect]]\n{expect}\n");
    // The gate is only ever the *other* party of the player's blocked event.
    vfs.insert("tests/a.toml", with("event = \"blocked\"\nentity = \"gate\""));
    // The player was blocked by a solid at least once...
    vfs.insert("tests/b.toml", with("event = \"blocked\"\nentity = \"player\"\nreason = \"solid\""));
    // ...but never by the ground's edge.
    vfs.insert("tests/c.toml", with("event = \"blocked\"\nentity = \"player\"\nreason = \"edge\""));
    let failures = |p: &str| run_playtest(&vfs, p, Game::data_only()).unwrap().failures.len();
    assert_eq!(failures("tests/a.toml"), 1);
    assert_eq!(failures("tests/b.toml"), 0);
    assert_eq!(failures("tests/c.toml"), 1);
}

#[test]
fn event_expects_filter_by_other_party_and_bound_counts() {
    let mut vfs = garden();
    let base = vfs.get("tests/closed_gate.toml").unwrap().split("[[expect]]").next().unwrap().to_string();
    let with = |expect: &str| format!("{base}[[expect]]\n{expect}\n");
    vfs.insert("tests/by_gate.toml", with("event = \"blocked\"\nentity = \"player\"\nother = \"gate\""));
    vfs.insert("tests/by_hen.toml", with("event = \"blocked\"\nentity = \"player\"\nother = \"hen\""));
    vfs.insert("tests/never.toml", with("event = \"signal\"\nentity = \"goal\"\nsignal = \"reached\"\nat_most = 0"));
    vfs.insert("tests/not_never.toml", with("event = \"blocked\"\nentity = \"player\"\nat_most = 0"));
    let run = |p: &str| run_playtest(&vfs, p, Game::data_only()).unwrap();
    assert!(run("tests/by_gate.toml").failures.is_empty());
    assert_eq!(run("tests/by_hen.toml").failures.len(), 1);
    assert!(run("tests/never.toml").failures.is_empty());
    let d = &run("tests/not_never.toml").failures[0];
    assert!(d.message.starts_with("expected no `blocked` event(s) whose subject is `player`"), "{}", d.message);
    assert!(d.notes[0].contains("blocked by solid 'gate'"), "{:?}", d.notes);
}

#[test]
fn inspect_gives_tap_points_that_really_hit() {
    let mut vfs = garden();
    vfs.insert("scenes/garden.toml", vfs.get("scenes/garden.toml").unwrap().replace("enabled = false", ""));
    let mut s = Session::load(&vfs, &SessionConfig::default(), Game::data_only()).unwrap();
    let j = s.inspect(&InspectOptions { entity: Some("guard".into()), ..Default::default() });
    let tap = j.pointer("entities/0/tap").and_then(|t| t.as_array()).expect("tap point").to_vec();
    let (x, y) = (tap[0].as_i64().unwrap() as f32, tap[1].as_i64().unwrap() as f32);
    s.step(&LiveInput { taps: vec![(x, y)], ..Default::default() });
    assert_eq!(s.world.events.all()[0].entity, s.world.find("guard"));
}

#[test]
fn a_presenter_shows_the_reference_pixels_and_repaints_only_on_change() {
    // Every frame of every example playtest: whenever the presenter repaints,
    // its pixels are the reference rasterizer's; whenever it does not, the
    // reference picture has not changed either.
    // A playtest of a scene that runs game code is left to its game's own
    // tests (River Town's streets: examples/river_town/src/tests.rs).
    let (mut frames, mut repaints) = (0, 0);
    for name in ["iso_garden", "coin_vault", "tiny_town", "river_town"] {
        let vfs = example(name);
        for path in rwgpuengine_data::check_project(&vfs).playtests {
            let cfg = SessionConfig { script: Some(path.clone()), ..Default::default() };
            let mut session = match Session::load(&vfs, &cfg, Game::data_only()) {
                Ok(s) => s,
                Err(d) if d.iter().all(|d| d.code == "E0210") => continue,
                Err(d) => panic!("{name}/{path}: {d:#?}"),
            };
            let mut presenter = Presenter::new();
            assert!(presenter.pixels().is_empty());
            let mut last = Vec::new();
            for frame in 0..=session.script_frames().unwrap() {
                session.run_to(frame);
                frames += 1;
                if presenter.present(&session) {
                    repaints += 1;
                    last = session.render().0.rgba;
                    assert!(presenter.pixels() == last, "{name}/{path} frame {frame}: repainted pixels differ");
                } else if frame % 64 == 0 {
                    // Sampled, because the reference rasterizer is slow.
                    assert!(session.render().0.rgba == last, "{name}/{path} frame {frame}: a change was skipped");
                }
                assert!(!presenter.present(&session), "{name}/{path} frame {frame}: presenting twice repaints once");
            }
            // One-off painting gives the same picture, and a reset forces a repaint.
            let mut once = vec![1, 2, 3];
            session.paint(&mut once);
            assert!(once == last, "{name}/{path}");
            presenter.reset();
            assert!(presenter.present(&session) && presenter.pixels() == once);
        }
    }
    // 18 playtests, 3,524 frames (River Town's catalog has 3, `needs` 171, `hamlet` 72, `village`
    // 179, `turn_and_clear` 227, `town` 350 and `charter` 801). A frame in six changes the picture
    // (598): River Town's playtests tap every fourth frame, and nearly every tap changes what is
    // shown; a presenter that repainted every frame would repaint 3,524 times.
    assert_eq!(frames, 3524);
    assert!(repaints >= 9 && repaints * 5 < frames, "{repaints} repaints in {frames} frames");
}

/// A 6 x 6 floor where a tap on the ground builds a post on that cell.
fn builder(playtest: &str) -> Vfs {
    let mut vfs = Vfs::new();
    vfs.insert(
        "rwgpu.toml",
        "[project]\nname = \"t\"\nmain_scene = \"scenes/main.toml\"\n[display]\nwidth = 320\nheight = 240\n",
    );
    vfs.insert(
        "scenes/main.toml",
        "[ground]\nsize = [6, 6]\n\n[[connect]]\nfrom = \"ground\"\nsignal = \"tapped\"\nactions = [{ action = \"spawn\", prefab = \"post\" }]\n",
    );
    vfs.insert("prefabs/post.toml", "block = { color = \"#c08040\", height = 1 }\nsolid = true\n");
    vfs.insert("tests/t.toml", playtest);
    vfs
}

fn posts(s: &Session) -> Vec<[i32; 2]> {
    s.world.entities.iter().filter(|e| e.prefab.as_deref() == Some("post")).map(|e| e.cell()).collect()
}

#[test]
fn the_camera_is_replayed_and_decides_what_a_tap_hits() {
    // The same pixel is tapped three times: before a quarter turn, after it,
    // and after switching to perspective. Each time it shows another cell.
    let script = "[test]\nframes = 30\n\n[[input]]\nframe = 2\ntap = [224, 136]\n\n[[input]]\nframe = 10\ncamera = { turn = 90 }\n\n[[input]]\nframe = 10\ntap = [224, 136]\n\n[[input]]\nframe = 20\ncamera = { view = \"perspective\", zoom = 0.5, pan = [1, 0] }\n\n[[input]]\nframe = 21\ntap = [224, 136]\n";
    let vfs = builder(script);
    let check = rwgpuengine_data::check_project(&vfs);
    assert!(check.diagnostics.is_empty(), "{:#?}", check.diagnostics);
    let cfg = SessionConfig { script: Some("tests/t.toml".into()), ..Default::default() };
    let run = || {
        let mut s = Session::load(&vfs, &cfg, Game::data_only()).unwrap();
        let mut seen = Vec::new();
        for frame in [2, 3, 10, 11, 22, 30] {
            s.run_to(frame);
            seen.push((s.camera, posts(&s), s.state_hash(), s.render().0.image_hash()));
        }
        (seen, s)
    };
    let (seen, s) = run();
    // The pixel is 64 right of and 16 below the middle of the frame, where
    // (2.5, 2.5) is drawn: two cells across and half a cell toward the
    // viewer, which is cell (4, 2). The camera move of frame 10 happens
    // before that frame's tap; after a quarter turn the same offset is
    // (2.5 - 0.5, 2.5 - 1.5): cell (2, 1).
    assert_eq!(seen[0].1, Vec::<[i32; 2]>::new());
    assert_eq!(seen[1].1, vec![[4, 2]]);
    assert_eq!(seen[2].0.turn, 0.0, "frame 10 has not been stepped yet");
    assert_eq!((seen[3].0.turn, seen[3].1.clone()), (90.0, vec![[4, 2], [2, 1]]));
    let last = &seen[5];
    assert_eq!(
        (last.0.view, last.0.turn, last.0.zoom, last.0.center),
        (CameraView::Perspective, 90.0, 0.5, [3.5, 2.5])
    );
    assert_eq!(last.1.len(), 3, "the third tap found a third cell: {:?}", last.1);
    // Replaying gives the same cameras, worlds and pictures.
    assert_eq!(seen, run().0);
    // The camera is reported next to the world's state.
    let j = s.inspect(&InspectOptions::default());
    assert_eq!(j.pointer("camera/view").and_then(|v| v.as_str()), Some("perspective"));
    assert_eq!(j.pointer("camera/turn").and_then(|v| v.as_f64()), Some(90.0));
    assert_eq!(s.summary().pointer("camera/zoom").and_then(|v| v.as_f64()), Some(0.5));
}

#[test]
fn moving_the_camera_changes_the_picture_and_not_the_world() {
    let vfs = builder("[test]\nframes = 5\n");
    let mut s = Session::load(&vfs, &SessionConfig::default(), Game::data_only()).unwrap();
    s.run_to(3);
    let (state, picture) = (s.state_hash(), s.render().0.image_hash());
    let mut presenter = Presenter::new();
    assert!(presenter.present(&s) && !presenter.present(&s));
    // A player's gesture.
    s.move_camera(&CameraMove { view: None, turn: 30.0, zoom: 1.5, pan: [0.0, 0.0] });
    assert_eq!(s.state_hash(), state, "the camera is not part of the world");
    assert_ne!(s.render().0.image_hash(), picture);
    assert!(presenter.present(&s), "a moved camera is a new picture");
    assert!(presenter.pixels() == s.render().0.rgba);
    // A tap is resolved against the moved picture: where the middle of cell
    // (1, 4) is drawn now, that cell is hit.
    let [x, y] = s.screen_point([1.0, 4.0, 0.0]).unwrap();
    s.step(&LiveInput { taps: vec![(x, y)], ..Default::default() });
    assert_eq!(posts(&s), vec![[1, 4]]);
    // Moving back gives the first camera again, bit for bit.
    let before = s.camera;
    s.move_camera(&CameraMove { view: None, turn: 90.0, zoom: 1.0, pan: [2.0, -1.0] });
    s.move_camera(&CameraMove { view: None, turn: -90.0, zoom: 1.0, pan: [-2.0, 1.0] });
    assert_eq!(s.camera, before);
}

#[test]
fn a_scene_can_start_turned_zoomed_and_in_perspective() {
    let mut vfs = builder("[test]\nframes = 5\n");
    let scene = vfs.get("scenes/main.toml").unwrap().to_string();
    vfs.insert(
        "scenes/main.toml",
        format!("[camera]\nview = \"perspective\"\nturn = -90\nzoom = 2\ncenter = [1, 2]\n\n{scene}"),
    );
    assert!(rwgpuengine_data::check_project(&vfs).diagnostics.is_empty());
    let s = Session::load(&vfs, &SessionConfig::default(), Game::data_only()).unwrap();
    assert_eq!(
        (s.camera.view, s.camera.turn, s.camera.zoom, s.camera.center),
        (CameraView::Perspective, 270.0, 2.0, [1.0, 2.0])
    );
    // The center is drawn at the middle of the frame.
    assert_eq!(s.screen_point([1.0, 2.0, 0.0]).map(|p| p.map(|v| v.round())), Some([160.0, 120.0]));
    // Bad values are refused by `check`, with the key's location.
    vfs.insert("scenes/main.toml", format!("[camera]\nview = \"fisheye\"\nzoom = 100\n\n{scene}"));
    let d = rwgpuengine_data::check_project(&vfs).diagnostics;
    assert_eq!(d.len(), 2, "{d:#?}");
    assert!(d.iter().all(|d| d.file.as_deref() == Some("scenes/main.toml") && d.line.is_some()), "{d:#?}");
    // An input is one thing: a camera move and a tap need two tables.
    vfs.insert("scenes/main.toml", scene);
    vfs.insert("tests/t.toml", "[test]\nframes = 5\n\n[[input]]\nframe = 1\ncamera = { turn = 90 }\ntap = [1, 1]\n");
    let d = rwgpuengine_data::check_project(&vfs).diagnostics;
    assert!(d.len() == 1 && d[0].message.contains("exactly one of `press`, `hold`, `tap` or `camera`"), "{d:#?}");
}

/// However a pan arrives, the camera's center stays over the ground (ADR
/// 0030): a gesture's move and a playtest's `[[input]] camera` stop at the
/// edge of its cells, and a tap after it hits what the clamped picture shows.
#[test]
fn a_pan_past_the_edge_stops_at_the_edge_of_the_ground() {
    let mut s = Session::load(&builder("[test]\nframes = 5\n"), &SessionConfig::default(), Game::data_only()).unwrap();
    let b = s.camera_bound;
    assert_eq!((b.min, b.max, s.camera.center), ([-0.5, -0.5], [5.5, 5.5], [2.5, 2.5]));
    s.move_camera(&CameraMove { view: None, turn: 0.0, zoom: 1.0, pan: [100.0, -100.0] });
    assert_eq!(s.camera.center, [5.5, -0.5]);
    // Along one axis it stops; along the other it still goes.
    s.move_camera(&CameraMove { view: None, turn: 90.0, zoom: 1.0, pan: [3.0, 2.0] });
    assert_eq!(s.camera.center, [5.5, 1.5]);
    s.move_camera(&CameraMove { view: None, turn: 0.0, zoom: 1.0, pan: [-7.25, 0.0] });
    assert_eq!(s.camera.center, [-0.5, 1.5]);
    let json = s.camera_json().to_compact();
    assert!(json.contains("\"center\":[-0.5,1.5]") && json.contains("\"bound\":[-0.5,-0.5,5.5,5.5]"), "{json}");

    // A playtest replays the same: the pan of 40 cells ends at the edge, so the
    // tap at the pixel where cell (5, 2) is drawn there builds on that cell.
    let mut edge =
        Session::load(&builder("[test]\nframes = 5\n"), &SessionConfig::default(), Game::data_only()).unwrap();
    edge.move_camera(&CameraMove { view: None, turn: 0.0, zoom: 1.0, pan: [3.0, 0.0] });
    let [x, y] = edge.screen_point([5.0, 2.0, 0.0]).unwrap();
    let script = format!(
        "[test]\nframes = 3\n\n[[input]]\nframe = 1\ncamera = {{ pan = [40, 0] }}\n\n[[input]]\nframe = 1\ntap = [{x}, {y}]\n"
    );
    let cfg = SessionConfig { script: Some("tests/t.toml".into()), ..SessionConfig::default() };
    let mut s = Session::load(&builder(&script), &cfg, Game::data_only()).unwrap();
    s.run_to(3);
    assert_eq!((s.camera.center, posts(&s)), ([5.5, 2.5], vec![[5, 2]]));
}

/// A scene with no ground bounds the center by the cells of what is in the
/// world when it starts; a scene's own camera may start outside the ground,
/// and the bound then reaches to it, so the way back is never cut off.
#[test]
fn without_a_ground_the_bound_is_what_the_world_holds_and_it_holds_the_start() {
    let scene = "[[entity]]\npos = [2, 3]\nfootprint = [2, 2]\nblock = { height = 1 }\n\n[[entity]]\npos = [-4, 1]\nsprite = {}\n\n\
                 [[entity]]\nname = \"hud\"\nscreen_pos = [0, 0]\nsprite = {}\n\n[[entity]]\nname = \"data\"\npos = [50, 50]\nprops = { n = 1 }\n";
    let vfs = project(scene, &[]);
    let s = Session::load(&vfs, &SessionConfig::default(), Game::data_only()).unwrap();
    // The block covers x 1.5..3.5, y 2.5..4.5; the sprite x -4.5..-3.5, y 0.5..1.5; the start is (0, 0).
    // The HUD and the entity with only props take up no cell.
    assert_eq!((s.camera_bound.min, s.camera_bound.max), ([-4.5, 0.0], [3.5, 4.5]));

    // A turned entity counts with the cells it covers: 1 x 4 cells of shapes, turned a quarter, cover
    // x 5.5..9.5 and y -2.5..-1.5 (as written they would reach y 1.5 and stop at x 6.5).
    let scene =
        "[[entity]]\npos = [6, -2]\nfootprint = [1, 4]\nturn = 90\nshape = [{ kind = \"box\", size = [1, 4, 1] }]\n";
    let s = Session::load(&project(scene, &[]), &SessionConfig::default(), Game::data_only()).unwrap();
    assert_eq!((s.camera_bound.min, s.camera_bound.max), ([0.0, -2.5], [9.5, 0.0]));

    let mut vfs = builder("[test]\nframes = 5\n");
    let ground = vfs.get("scenes/main.toml").unwrap().to_string();
    vfs.insert("scenes/main.toml", format!("[camera]\ncenter = [20, 1]\n\n{ground}"));
    let mut s = Session::load(&vfs, &SessionConfig::default(), Game::data_only()).unwrap();
    assert_eq!((s.camera.center, s.camera_bound.min, s.camera_bound.max), ([20.0, 1.0], [-0.5, -0.5], [20.0, 5.5]));
    s.move_camera(&CameraMove { view: None, turn: 0.0, zoom: 1.0, pan: [-30.0, 0.0] });
    assert_eq!(s.camera.center, [-0.5, 1.0]);
    s.move_camera(&CameraMove { view: None, turn: 0.0, zoom: 1.0, pan: [20.5, 0.0] });
    assert_eq!(s.camera.center, [20.0, 1.0]);
}

/// A project in memory: rwgpu.toml, one scene, prefabs and playtests.
fn project(scene: &str, files: &[(&str, &str)]) -> Vfs {
    let mut vfs = Vfs::new();
    vfs.insert(
        "rwgpu.toml",
        "[project]\nname = \"t\"\nengine = \"0.1\"\nmain_scene = \"scenes/main.toml\"\n\n[sim]\ntick_rate = 60\nseed = 1\n",
    );
    vfs.insert("scenes/main.toml", scene);
    for (path, text) in files {
        vfs.insert(*path, *text);
    }
    vfs
}

/// `n` wanderers on every other cell, each named `w<i>`.
fn town(n: usize) -> String {
    let mut side = 2;
    while (side / 2) * (side / 2) < n {
        side += 2;
    }
    let mut s = format!("[ground]\nsize = [{side}, {side}]\n");
    for i in 0..n {
        let (x, y) = (2 * (i % (side / 2)), 2 * (i / (side / 2)));
        s.push_str(&format!("\n[[entity]]\nname = \"w{i}\"\npos = [{x}, {y}]\nwander = {{ step_frames = 1 }}\n"));
    }
    s
}

#[test]
fn a_playtest_counts_every_event_its_expectations_ask_about_at_any_scale() {
    // The last of 2,000 wanderers: past the step's budget, its moves are not
    // written by default. The playtest watches what it names.
    let scene = town(2_000);
    let vfs = project(&scene, &[]);
    let mut all = Session::load(&vfs, &SessionConfig::default(), Game::data_only()).unwrap();
    all.watch(&["all"]).unwrap();
    all.run_to(30);
    let id = all.world.find("w1999").unwrap();
    let moves = all.world.events.about(id).filter(|e| e.kind == rwgpuengine_sim::EventKind::Moved).count();
    let mut plain = Session::load(&vfs, &SessionConfig::default(), Game::data_only()).unwrap();
    plain.run_to(30);
    assert_eq!(plain.world.events.about(id).count(), 0, "not written by default");
    assert!(moves > 5);
    let test = format!(
        "[test]\nframes = 30\n\n[[expect]]\nevent = \"moved\"\nentity = \"w1999\"\nat_least = {moves}\nat_most = {moves}\n\n[[expect]]\nevent = \"blocked\"\nat_least = 1\n"
    );
    let vfs = project(&scene, &[("tests/t.toml", &test)]);
    let run = run_playtest(&vfs, "tests/t.toml", Game::data_only()).unwrap();
    assert!(run.failures.is_empty(), "{:#?}", run.failures);
    assert_eq!(run.expects_checked, 2);
}

#[test]
fn watch_takes_names_ids_kinds_and_all() {
    let vfs = project(&town(4), &[]);
    let mut s = Session::load(&vfs, &SessionConfig::default(), Game::data_only()).unwrap();
    s.watch(&["w1", "#3", "blocked"]).unwrap();
    assert_eq!(s.watched(), ["w1", "w3", "blocked"]);
    s.watch(&["all"]).unwrap();
    assert!(s.world.events.watch().all);
    let e = s.watch(&["w9"]).unwrap_err();
    assert_eq!(e.code, "E0202");
    assert_eq!(e.hint.as_deref(), Some("did you mean `w0`?"));
    assert_eq!(s.watch(&["#40"]).unwrap_err().code, "E0202");
}

#[test]
fn a_game_that_reaches_a_limit_fails_its_playtest_with_the_limit_code() {
    // A plate entered in step 0 starts a loop that runs 100 adds a signal.
    let mut scene = String::from(
        "[ground]\nsize = [4, 4]\n\n[[entity]]\nname = \"walker\"\npos = [0, 0]\npatrol = { path = [[0, 0], [1, 0]], step_frames = 1 }\n\n[[entity]]\nname = \"plate\"\npos = [1, 0]\ntile = {}\ntrigger = {}\n\n[[entity]]\nname = \"hud\"\nprops = { n = 0, p = 0 }\n\n[[connect]]\nfrom = \"plate\"\nsignal = \"pressed\"\nto = \"hud\"\naction = \"add\"\nprop = \"n\"\n",
    );
    let acts = vec!["{ action = \"add\", to = \"hud\", prop = \"p\" }"; 100].join(", ");
    scene.push_str(&format!("\n[[connect]]\nfrom = \"hud\"\nsignal = \"changed\"\nactions = [{acts}]\n"));
    let vfs = project(&scene, &[("tests/t.toml", "[test]\nframes = 4\n")]);
    let run = run_playtest(&vfs, "tests/t.toml", Game::data_only()).unwrap();
    let codes: Vec<&str> = run.failures.iter().map(|d| d.code).collect();
    assert_eq!(codes, ["E0302"]);
    let d = &run.failures[0];
    assert!(d.message.starts_with("step 0: more than 10000 actions in one frame"), "{}", d.message);
    assert!(d.hint.as_deref().unwrap().contains("rwgpu inspect --input tests/t.toml --frame 1 --since 0 --events"));
    assert!(d.notes.iter().any(|n| n.contains("2 steps reached it, the last one step 2")), "{:?}", d.notes);
}

#[test]
fn more_taps_in_a_frame_than_the_limit_are_not_picked_and_say_so() {
    let mut test = String::from("[test]\nframes = 2\n");
    for i in 0..300 {
        test.push_str(&format!("\n[[input]]\nframe = 1\ntap = [{}, 100]\n", i));
    }
    let vfs = project(&town(4), &[("tests/t.toml", &test)]);
    let run = run_playtest(&vfs, "tests/t.toml", Game::data_only()).unwrap();
    assert_eq!(run.failures.iter().map(|d| d.code).collect::<Vec<_>>(), ["E0305"]);
}

#[test]
fn a_playtest_checks_each_frame_its_own_tables_in_file_order() {
    // Written out of frame order: two fail at frame 2, one at frame 5.
    let test = "[test]\nframes = 6\n\n[[expect]]\nframe = 5\nentity = \"w0\"\nenabled = false\n\n[[expect]]\nframe = 2\nentity = \"w1\"\nenabled = false\n\n[[expect]]\nframe = 2\nentity = \"w3\"\nenabled = false\n\n[[expect]]\nentity = \"w0\"\nenabled = true\n";
    let vfs = project(&town(4), &[("tests/t.toml", test)]);
    let run = run_playtest(&vfs, "tests/t.toml", Game::data_only()).unwrap();
    let failed: Vec<&str> = run.failures.iter().map(|d| d.message.split('`').nth(1).unwrap_or("")).collect();
    assert_eq!(failed, ["w1", "w3", "w0"]);
    assert_eq!(run.expects_checked, 4);
}

#[test]
fn a_placement_question_can_ask_about_a_turned_copy() {
    use crate::session::PlaceQuery;
    use rwgpuengine_core::json::Json;
    let q = |s: &str| PlaceQuery::parse(s);
    let asked = |prefab: &str, at, turn| Ok(PlaceQuery { prefab: prefab.into(), at, turn });
    assert_eq!(q("house"), asked("house", None, None));
    assert_eq!(q("house@3,4"), asked("house", Some([3, 4]), None));
    assert_eq!(q("house@3,4,90"), asked("house", Some([3, 4]), Some(1)));
    assert_eq!(q("house@-1, 2, 270"), asked("house", Some([-1, 2]), Some(3)));
    assert_eq!(q("house@180"), asked("house", None, Some(2)));
    for bad in ["@3,4", "house@", "house@3", "house@3,4,45", "house@3,4,90,1", "house@x,y", "house@3,"] {
        assert!(q(bad).is_err(), "{bad}");
    }
    // A shed of 3 by 1 on a ground 4 wide and 3 deep: unturned it fits along x from (1, 0),
    // turned a quarter it runs along y and reaches past the last row from (1, 1).
    let mut vfs = Vfs::new();
    vfs.insert("rwgpu.toml", "[project]\nname = \"t\"\n");
    vfs.insert("prefabs/shed.toml", "footprint = [3, 1]\nblock = {}\n");
    vfs.insert(
        "scenes/main.toml",
        "[ground]\nsize = [4, 3]\n\n[[connect]]\nfrom = \"ground\"\nsignal = \"tapped\"\naction = \"spawn\"\nprefab = \"shed\"\n",
    );
    let session = Session::load(&vfs, &SessionConfig::default(), Game::data_only()).expect("it loads");
    let (seen, frame) = (session.projected(false), session.render().0);
    let ask = |s: &str| session.place_json(&q(s).expect("a question"), &seen, &frame);
    let ok = |j: &Json| j.get("ok").and_then(Json::as_bool);
    let plain = ask("shed@1,0");
    assert_eq!((ok(&plain), plain.get("turn")), (Some(true), None));
    assert_eq!(plain.get("cells").map(Json::to_compact), Some("[[1,0],[2,0],[3,0]]".into()));
    let turned = ask("shed@1,0,90");
    assert_eq!(turned.get("cells").map(Json::to_compact), Some("[[1,0],[1,1],[1,2]]".into()));
    assert_eq!(turned.get("turn").and_then(Json::as_i64), Some(90));
    assert_eq!(turned.get("message").and_then(Json::as_str), Some("`shed` fits at (1, 0), turned 90"));
    let refused = ask("shed@1,1,270");
    assert_eq!((ok(&refused), refused.get("reason").and_then(Json::as_str)), (Some(false), Some("edge")));
    assert!(
        refused.get("message").and_then(Json::as_str).is_some_and(|m| m.contains("(1, 1), turned 270: cell (1, 3)"))
    );
    // Every cell where it fits: 2 unturned (x 0 and 1, three rows each: 6), 4 turned (the first row).
    assert_eq!(ask("shed").get("count").and_then(Json::as_i64), Some(6));
    assert_eq!(ask("shed@90").get("count").and_then(Json::as_i64), Some(4));
}

#[test]
fn missing_open_world_parts_reports_e0010_and_names_the_feature() {
    let d = crate::session::missing_open_world_parts();
    assert_eq!(d.code, "E0010");
    assert_eq!(rwgpuengine_core::codes::lookup(d.code).map(|c| c.slug), Some("template-feature-missing"));
    assert!(
        d.hint.as_deref().is_some_and(|h| h.contains("features = [\"open-world\"]")),
        "hint should name the feature to add: {:?}",
        d.hint
    );
}

#[cfg(not(all(feature = "look", feature = "physics", feature = "district")))]
#[test]
fn open_world_session_without_features_fails_with_e0010() {
    let mut vfs = Vfs::new();
    vfs.insert("rwgpu.toml", "[project]\nname = \"quarter\"\ntemplate = \"open-world\"\n");
    vfs.insert("scenes/main.toml", "[scene]\nname = \"Main\"\n\n[ground]\nsize = [4, 4]\n");
    let err = Session::load(&vfs, &SessionConfig::default(), Game::data_only()).unwrap_err();
    assert_eq!(err.len(), 1);
    assert_eq!(err[0].code, "E0010");
    assert!(
        err[0].hint.as_deref().is_some_and(|h| h.contains("features = [\"open-world\"]")),
        "hint: {:?}",
        err[0].hint
    );
}

#[cfg(feature = "physics")]
#[test]
fn playtest_expects_check_body_speed_camera_and_numeric_prop_bounds() {
    use rwgpuengine_data::Action;
    use rwgpuengine_sim::{Phase, Step, System};

    struct Driver;
    impl System for Driver {
        const NAME: &'static str = "driver";
        const RUNS: Phase = Phase::AfterInput;

        fn step(&self, world: &mut Step) {
            let Some(car) = world.find("car") else { return };
            let throttle = if world.input().down.contains(Action::Up) { 1.0 } else { 0.0 };
            world.drive(car, throttle, 0.0);
            if throttle > 0.0 {
                let c = world.int(car, "coins").unwrap_or(0) + 1;
                world.set(car, "coins", c);
            }
        }
    }

    let mut vfs = Vfs::new();
    vfs.insert("rwgpu.toml", "[project]\nname = \"t\"\ntemplate = \"open-world\"\n");
    vfs.insert(
        "scenes/main.toml",
        r#"
[scene]
name = "yard"
systems = ["driver"]

[camera]
view = "perspective"
center = [10, 10]
turn = 359

[ground]
size = [40, 40]

[[entity]]
name = "car"
at = [10, 10]
heading = 0
body = { length = 4.0, width = 1.8, mass = 1200 }
drive = { power = 8, brake = 10, top = 16, reverse = 4, steer = 30, grip = 0.8, drag = 0.2 }
props = { coins = 10, score = 2.5 }
"#,
    );
    vfs.insert(
        "tests/pass.toml",
        r#"
[test]
scene = "scenes/main.toml"
frames = 60

[[input]]
frame = 0
hold = "up"
for = 50

[[input]]
frame = 10
camera = { pan = [5, -2], turn = 2 }

[[expect]]
frame = 0
entity = "car"
speed_max = 0.01

[[expect]]
frame = 50
entity = "car"
speed_min = 3.0
speed_max = 16.0
props_at_least = { coins = 50, score = 2.0 }
props_at_most = { coins = 70, score = 3 }

[[expect]]
frame = 60
camera_center = [15, 8]
camera_turn = 1
camera_tol = 0.5
"#,
    );
    vfs.insert(
        "tests/fail.toml",
        r#"
[test]
scene = "scenes/main.toml"
frames = 20

[[expect]]
frame = 10
entity = "car"
speed_min = 5.0
props_at_least = { coins = 99 }
props_at_most = { score = 1.0 }

[[expect]]
frame = 20
camera_center = [0, 0]
camera_turn = 90
camera_tol = 0.5
"#,
    );

    let pass = run_playtest(&vfs, "tests/pass.toml", Game::new("t").system(Driver)).unwrap();
    assert!(pass.failures.is_empty(), "{:#?}", pass.failures);
    assert_eq!(pass.expects_checked, 3);

    let fail = run_playtest(&vfs, "tests/fail.toml", Game::new("t").system(Driver)).unwrap();
    assert_eq!(fail.failures.len(), 2, "{:#?}", fail.failures);
    assert!(fail.failures[0].message.contains("speed >= 5"));
    assert!(fail.failures[0].message.contains("props.coins >= 99"));
    assert!(fail.failures[0].message.contains("props.score <= 1"));
    assert!(fail.failures[1].message.contains("camera_center"));
    assert!(fail.failures[1].message.contains("camera_turn"));
}

#[test]
fn follow_camera_applies_distance_tilt_and_pulls_in_for_walls() {
    use rwgpuengine_sim::{Phase, Step, System};

    struct FollowWall;
    impl System for FollowWall {
        const NAME: &'static str = "follow_wall";
        const RUNS: Phase = Phase::AfterSignals;
        fn step(&self, w: &mut Step) {
            let p = w.find("actor").unwrap();
            let wide = w.flag(p, "wide").unwrap_or(false);
            let (dist, tilt) = if wide { (20.0, 32.0) } else { (10.0, 22.0) };
            // Camera turn 135 looks north (+y), so its eye sits south (-y) of the actor.
            w.follow_camera_view(w.at(p), Some(135.0), false, Some(dist), Some(tilt));
        }
    }

    let mut vfs = Vfs::new();
    vfs.insert("rwgpu.toml", "[project]\nname = \"cam\"\ntemplate = \"open-world\"\n");
    vfs.insert(
        "scenes/main.toml",
        r##"
[scene]
name = "cam"
systems = ["follow_wall"]

[camera]
view = "perspective"
center = [10, 10]
turn = 135
zoom = 0.6

[ground]
size = [30, 30]

[[entity]]
name = "actor"
at = [10.0, 10.0]
heading = 90.0
radius = 0.35
props = { wide = false }

[[entity]]
name = "wall"
pos = [10, 6]
solid = true
block = { color = "#888888", height = 8.0 }
"##,
    );

    let mut s = Session::load(&vfs, &SessionConfig::default(), Game::new("t").system(FollowWall)).unwrap();
    s.run_to(1);
    // Wall spans y in [5.5, 6.5], actor is at y = 10.0, eye points toward -y: camera must pull in < 5 m!
    let d_wall = s.camera.distance.expect("distance set");
    assert!(d_wall < 5.0 && d_wall > 2.0, "expected camera pulled in before wall, got {d_wall}");
    assert!((s.camera.tilt - 22.0).abs() < 1e-4, "expected tilt 22, got {}", s.camera.tilt);
    let eye = rwgpuengine_render::Projector::new(&s.view, &s.camera).eye().unwrap();
    assert!(eye[1] > 6.5, "eye must stay outside the wall: eye={eye:?}");

    // Move actor away from the wall and switch to wider car view: distance & tilt expand cleanly.
    let actor = s.world.find("actor").unwrap();
    s.world.put_free(actor, [20.0, 20.0, 0.0]);
    s.world.get_mut(actor).unwrap().props.insert("wide".into(), rwgpuengine_data::PropValue::Bool(true));
    s.run_to(35);
    assert!((s.camera.distance.unwrap() - 20.0).abs() < 0.01, "cam={:?}", s.camera);
    assert!((s.camera.tilt - 32.0).abs() < 0.01, "cam={:?}", s.camera);
}

#[test]
fn follow_camera_pull_in_respects_building_height_under_high_camera() {
    use rwgpuengine_sim::{Phase, Step, System};

    struct FollowHigh;
    impl System for FollowHigh {
        const NAME: &'static str = "follow_high";
        const RUNS: Phase = Phase::AfterSignals;
        fn step(&self, w: &mut Step) {
            let p = w.find("actor").unwrap();
            let dist = w.number(p, "dist").unwrap_or(170.0);
            let tilt = w.number(p, "tilt").unwrap_or(58.0);
            // Turn 135 looks toward +y, so the eye sits toward -y (behind the actor).
            w.follow_camera_view(w.at(p), Some(135.0), false, Some(dist), Some(tilt));
        }
    }

    let make_scene = |shed_height: f64, dist: f64, tilt: f64| -> Session {
        let mut vfs = Vfs::new();
        vfs.insert("rwgpu.toml", "[project]\nname = \"high\"\ntemplate = \"open-world\"\n");
        vfs.insert(
            "scenes/main.toml",
            format!(
                r##"
[scene]
name = "high"
systems = ["follow_high"]

[camera]
view = "perspective"
center = [225.5, 419.5]
turn = 135
zoom = 0.6

[ground]
size = [260, 440]

[[entity]]
name = "actor"
at = [225.5, 419.5]
heading = 90.0
radius = 0.35
props = {{ dist = {dist}, tilt = {tilt} }}

[[entity]]
name = "shed"
pos = [222, 414]
footprint = [17, 3]
solid = true
[[entity.shape]]
kind = "box"
at = [0.0, 0.0, 0.0]
size = [17.0, 3.0, {shed_height}]
color = "#9a5a42"
"##
            ),
        );
        Session::load(&vfs, &SessionConfig::default(), Game::new("t").system(FollowHigh)).unwrap()
    };

    // 1. Shed 4.6 m tall standing 3.0 m behind actor (y in [413.5, 416.5], actor at y = 419.5)
    //    under a high 170 m camera at 58 deg: the 3D ray crosses y = 416.5 at z = 4.80 m > 4.6 m,
    //    so it clears the roof and must NOT pull in.
    let mut high = make_scene(4.6, 170.0, 58.0);
    high.run_to(1);
    assert!(
        (high.camera.distance.unwrap() - 170.0).abs() < 0.01,
        "high camera clearing a 4.6 m shed must stay at 170 m, got {:?}",
        high.camera
    );

    // 2. Same 4.6 m shed, low 20 deg follow camera at 15 m: ray crosses y = 416.5 at z = 1.09 m < 4.6 m,
    //    so the shed stands between target and eye and MUST pull the camera in.
    let mut low = make_scene(4.6, 15.0, 20.0);
    low.run_to(1);
    let d_low = low.camera.distance.unwrap();
    assert!(d_low < 4.0 && d_low > 1.5, "low camera blocked by 4.6 m shed must pull in, got {d_low}");
    let eye_low = low.camera_eye().unwrap();
    assert!(eye_low[1] > 416.5, "eye must stay outside the shed: {eye_low:?}");

    // 3. Tall 12 m building at the same 3.0 m behind actor even at 58 deg: ray crosses y = 416.5 at
    //    z = 4.80 m < 12.0 m, so it genuinely intersects the building and MUST pull in.
    let mut tall = make_scene(12.0, 170.0, 58.0);
    tall.run_to(1);
    let d_tall = tall.camera.distance.unwrap();
    assert!(d_tall < 6.0 && d_tall > 2.0, "tall 12 m building blocking 58 deg ray must pull in, got {d_tall}");
    let eye_tall = tall.camera_eye().unwrap();
    assert!(eye_tall[1] > 416.5, "eye must stay outside the tall building: {eye_tall:?}");

    // 4. District building behind the actor: high 58 deg camera clearing the roof stays at 170 m,
    //    while a low 20 deg camera whose ray hits the building wall pulls in and keeps the eye outside.
    #[cfg(feature = "district")]
    {
        let district_scene = |dist: f64, tilt: f64| -> Session {
            let mut vfs = Vfs::new();
            vfs.insert("rwgpu.toml", "[project]\nname = \"dhigh\"\ntemplate = \"open-world\"\n");
            vfs.insert(
                "scenes/main.toml",
                format!(
                    r##"
[scene]
name = "dhigh"
systems = ["follow_high"]

[camera]
view = "perspective"
center = [30.0, 30.0]
turn = 135
zoom = 0.6

[district]
name = "Test"
seed = 1
blocks = [2, 2]
block = [40.0, 40.0]
street = 14.0
pavement = 3.0

[[zone]]
kind = "rowhouses"
from = [0, 0]
to = [1, 1]

[[entity]]
name = "actor"
at = [30.0, 30.0]
heading = 90.0
radius = 0.35
props = {{ dist = {dist}, tilt = {tilt} }}
"##
                ),
            );
            Session::load(&vfs, &SessionConfig::default(), Game::new("t").system(FollowHigh)).unwrap()
        };
        let mut s_hi = district_scene(170.0, 58.0);
        let lot = s_hi.world.district.as_ref().unwrap().lots[0];
        let h = lot.height();
        // Stand just outside the lot's 58-degree height clearance (+0.15 m past h / tan(58 deg)):
        // old padded ray-box clipped this by +0.45 m, whereas the exact 3D ray clears the roof.
        let (sin_58, cos_58) = rwgpuengine_core::math::sin_cos_deg64(58.0);
        let clear_dy = h * (cos_58 / sin_58) + 0.15;
        let actor_pos = [lot.mid[0], lot.hi[1] + clear_dy, 0.0];
        let aid = s_hi.world.find("actor").unwrap();
        s_hi.world.put_free(aid, actor_pos);
        s_hi.run_to(1);
        assert!(
            (s_hi.camera.distance.unwrap() - 170.0).abs() < 0.01,
            "high 58 deg camera clearing district lot (h={h:.2} m, dy={clear_dy:.2} m) must stay at 170 m, got {:?}",
            s_hi.camera
        );

        let mut s_lo = district_scene(15.0, 20.0);
        let aid_lo = s_lo.world.find("actor").unwrap();
        s_lo.world.put_free(aid_lo, actor_pos);
        s_lo.run_to(1);
        let d_lo = s_lo.camera.distance.unwrap();
        assert!(d_lo < 15.0, "low 20 deg camera blocked by district lot must pull in, got {d_lo}");
        let eye_lo = s_lo.camera_eye().unwrap();
        assert!(eye_lo[1] >= lot.hi[1] || eye_lo[2] >= h, "eye must stay outside lot: eye={eye_lo:?}");
    }
}

#[cfg(feature = "district")]
#[test]
fn playtest_expects_filter_hits_by_against() {
    use rwgpuengine_sim::{Phase, Step, System};

    struct WalkNorth;
    impl System for WalkNorth {
        const NAME: &'static str = "walk_north";
        const RUNS: Phase = Phase::AfterInput;
        fn step(&self, w: &mut Step) {
            if let Some(id) = w.find("runner") {
                w.walk(id, [0.0, 4.0]);
            }
        }
    }

    let base_scene = r#"
[scene]
name = "hits"
systems = ["walk_north"]

[district]
name = "Hits"
seed = 7
blocks = [2, 2]
block = [51.2, 38.4]
street = 14.0
pavement = 3.0

[[zone]]
kind = "rowhouses"
from = [0, 0]
to = [1, 1]
"#;
    let mut probe_vfs = Vfs::new();
    probe_vfs.insert("rwgpu.toml", "[project]\nname = \"h\"\ntemplate = \"open-world\"\n");
    probe_vfs.insert("scenes/main.toml", base_scene);
    let probe = Session::load(&probe_vfs, &SessionConfig::default(), Game::new("h").system(WalkNorth)).unwrap();
    let lot = probe.world.district.as_ref().unwrap().lots.iter().find(|l| l.facing == 0).unwrap();

    let scene = format!(
        "{base_scene}\n[[entity]]\nname = \"runner\"\nat = [{:.3}, {:.3}]\nheading = 90.0\nradius = 0.35\nbody = {{ mass = 75 }}\n",
        lot.mid[0],
        lot.lo[1] - 1.5
    );
    let mut vfs = Vfs::new();
    vfs.insert("rwgpu.toml", "[project]\nname = \"h\"\ntemplate = \"open-world\"\n");
    vfs.insert("scenes/main.toml", scene);
    vfs.insert(
        "tests/ok.toml",
        r#"
[test]
scene = "scenes/main.toml"
frames = 40

[[expect]]
frame = 40
event = "hit"
entity = "runner"
against = "building"
at_least = 1

[[expect]]
frame = 40
event = "hit"
entity = "runner"
against = "lamp"
at_most = 0
"#,
    );
    vfs.insert(
        "tests/wrong_against.toml",
        r#"
[test]
scene = "scenes/main.toml"
frames = 40

[[expect]]
frame = 40
event = "hit"
entity = "runner"
against = "lamp"
at_least = 1
"#,
    );

    let ok_run = run_playtest(&vfs, "tests/ok.toml", Game::new("h").system(WalkNorth)).unwrap();
    assert!(ok_run.failures.is_empty(), "expected building hit and 0 lamp hits: {:?}", ok_run.failures);

    let bad_run = run_playtest(&vfs, "tests/wrong_against.toml", Game::new("h").system(WalkNorth)).unwrap();
    assert_eq!(bad_run.failures.len(), 1);
    assert!(bad_run.failures[0].message.contains("against 'lamp'"), "msg={}", bad_run.failures[0].message);
}

#[cfg(feature = "district")]
#[test]
fn playtest_check_and_test_agree_on_handed_over_traffic_entities() {
    use rwgpuengine_data::check_project;
    use rwgpuengine_sim::{Phase, Step, System};

    struct DriveForward;
    impl System for DriveForward {
        const NAME: &'static str = "drive_forward";
        const RUNS: Phase = Phase::AfterInput;
        fn step(&self, w: &mut Step) {
            if let Some(id) = w.find("player_car") {
                w.drive(id, 1.0, 0.0);
            }
        }
    }

    let base = r#"
[scene]
name = "crash_car"
systems = ["drive_forward"]

[district]
name = "Crash"
seed = 7
blocks = [4, 4]
block = [76.8, 57.6]
street = 14.0
pavement = 3.0

[[zone]]
kind = "rowhouses"
from = [0, 0]
to = [3, 3]

[traffic]
cars = 40
people = 60
green_seconds = 12.0
speed = 9.0
walk_speed = 1.4
seed = 5
"#;
    let mut probe_vfs = Vfs::new();
    probe_vfs.insert("rwgpu.toml", "[project]\nname = \"tc\"\ntemplate = \"open-world\"\n");
    probe_vfs.insert("scenes/main.toml", base);
    let probe = Session::load(&probe_vfs, &SessionConfig::default(), Game::new("tc").system(DriveForward)).unwrap();
    let dw = probe.world.district.as_ref().unwrap();
    let target = probe.world.traffic.as_ref().unwrap().cars[0];
    let lane = &dw.lanes[target.lane as usize];
    let ahead_s = (target.s + 10.0).min(lane.length - 4.0);
    let p = lane.point_at(ahead_s);

    let scene = format!(
        "{base}\n[[entity]]\nname = \"player_car\"\nat = [{:.3}, {:.3}]\nheading = {:.3}\nbody = {{ length = 4.4, width = 1.8, mass = 1200 }}\ndrive = {{ power = 12.0, brake = 14.0, top = 20.0, reverse = 6.0, steer = 24.0, grip = 0.85, drag = 0.4 }}\n",
        p[0],
        p[1],
        (lane.heading + 180.0) % 360.0
    );
    let mut vfs = Vfs::new();
    vfs.insert("rwgpu.toml", "[project]\nname = \"tc\"\ntemplate = \"open-world\"\n");
    vfs.insert("scenes/main.toml", scene);
    vfs.insert(
        "tests/ok.toml",
        r#"
[test]
scene = "scenes/main.toml"
frames = 120

[[expect]]
frame = 120
event = "hit"
entity = "traffic_car_0"
other = "player_car"
against = "traffic_car"
at_least = 1

[[expect]]
frame = 120
entity = "traffic_car_0"
enabled = true

[[expect]]
frame = 120
event = "hit"
entity = "traffic_car_1"
at_most = 0
"#,
    );
    // check_project must accept valid traffic_car_0 / traffic_car_1 names (no E0202).
    let checked = check_project(&vfs);
    assert!(checked.ok(), "check_project must accept valid traffic entity names: {:?}", checked.diagnostics);

    // run_playtest passes when traffic_car_0 hands over and traffic_car_1 does not.
    let ok_run = run_playtest(&vfs, "tests/ok.toml", Game::new("tc").system(DriveForward)).unwrap();
    assert!(ok_run.failures.is_empty(), "ok playtest failed: {:?}", ok_run.failures);

    // Unhanded traffic_car_1 must NOT falsely match traffic_car_0's hit, and state checks report E0401.
    vfs.insert(
        "tests/unhanded.toml",
        r#"
[test]
scene = "scenes/main.toml"
frames = 120

[[expect]]
frame = 120
event = "hit"
entity = "traffic_car_1"
at_least = 1

[[expect]]
frame = 120
entity = "traffic_car_1"
enabled = true
"#,
    );
    let bad_run = run_playtest(&vfs, "tests/unhanded.toml", Game::new("tc").system(DriveForward)).unwrap();
    assert_eq!(bad_run.failures.len(), 2, "expected 2 failures for unhanded traffic_car_1: {:?}", bad_run.failures);
    assert_eq!(bad_run.failures[0].code, "E0401");
    assert_eq!(bad_run.failures[1].code, "E0401");
    assert!(bad_run.failures[1].message.contains("has not handed over"));

    // Out-of-range traffic_car_40 (cars = 40 -> valid 0..39) is refused by check_project with E0202.
    vfs.insert(
        "tests/out_of_range.toml",
        "[test]\nscene = \"scenes/main.toml\"\nframes = 10\n\n[[expect]]\nframe = 10\nevent = \"hit\"\nentity = \"traffic_car_40\"\n",
    );
    let checked2 = check_project(&vfs);
    assert!(!checked2.ok());
    assert!(checked2.diagnostics.iter().any(|d| d.code == "E0202"), "{:?}", checked2.diagnostics);
}

#[cfg(feature = "city")]
#[test]
fn playtest_city_traffic_edit_reroutes_and_stays_clean() {
    use rwgpuengine_data::PropValue;
    use rwgpuengine_sim::{Phase, Step, System, TripStart};
    use std::fmt::Write;

    struct CityEditDemo;
    impl System for CityEditDemo {
        const NAME: &'static str = "city_edit_demo";
        const RUNS: Phase = Phase::AfterInput;

        fn step(&self, w: &mut Step) {
            let f = w.frame();
            if f == 0 {
                // Cap drawn cars at 2 so trips 3 & 4 run as timed trips alongside drawn cars.
                w.set_city_traffic_cap(2);
                w.set_city_traffic_green_seconds(2.0);
                let _ = w.spawn_city_trip([0, 0], [16, 0], 1);
            }
            // Spawn car 2 on the approach stem just before the bridge is bulldozed on frame 480
            // (after car 1 has crossed onto the bridge around frame 380).
            if f == 460 {
                let _ = w.spawn_city_trip([0, 0], [16, 0], 2);
                // Trips 3 and 4 exceed drawn_cap=2 and become timed trips.
                assert_eq!(w.spawn_city_trip([0, 0], [16, 0], 3), TripStart::Timed);
                assert_eq!(w.spawn_city_trip([0, 0], [16, 0], 4), TripStart::Timed);
            }
            // Input action "confirm" bulldozes the fast 75 km/h bridge under active traffic.
            if w.input().pressed.contains(rwgpuengine_data::Action::Confirm) {
                for x in 5..=11 {
                    if let Some(id) = w.find(&format!("b{x}")) {
                        w.enable(id, false);
                    }
                }
            }
            if let Some(hud) = w.find("hud") {
                let s = w.city_traffic().stats;
                let a = w.audit_city_traffic();
                let violations = a.out_of_lane + a.overlapping + a.on_removed_segment + a.red_light_entries;
                w.set(hud, "rerouted", PropValue::Int(s.rerouted as i64));
                w.set(hud, "evicted", PropValue::Int(s.evicted as i64));
                w.set(hud, "arrived", PropValue::Int(s.arrived as i64));
                w.set(hud, "timed_arrived", PropValue::Int(s.timed_arrived as i64));
                w.set(hud, "violations", PropValue::Int(violations as i64));
            }
        }
    }

    let mut scene = String::from(
        "[scene]\nname = \"city_edit\"\ncell = 8.0\nsystems = [\"city_edit_demo\"]\n\n[[entity]]\nname = \"hud\"\npos = [0, 2]\n",
    );
    for x in 0..=4 {
        let _ = writeln!(scene, "\n[[entity]]\nprefab = \"street\"\npos = [{x}, 0]");
    }
    for x in 5..=11 {
        let _ = writeln!(scene, "\n[[entity]]\nname = \"b{x}\"\nprefab = \"avenue\"\npos = [{x}, 0]");
    }
    for x in 12..=16 {
        let _ = writeln!(scene, "\n[[entity]]\nprefab = \"street\"\npos = [{x}, 0]");
    }
    for y in 1..=6 {
        let _ = writeln!(scene, "\n[[entity]]\nprefab = \"street\"\npos = [4, {y}]");
        let _ = writeln!(scene, "\n[[entity]]\nprefab = \"street\"\npos = [12, {y}]");
    }
    for x in 5..=11 {
        let _ = writeln!(scene, "\n[[entity]]\nprefab = \"street\"\npos = [{x}, 6]");
    }

    let mut vfs = Vfs::new();
    vfs.insert("rwgpu.toml", "[project]\nname = \"city_edit\"\ntemplate = \"grid-builder\"\n");
    vfs.insert("prefabs/street.toml", "tile = { color = \"#555\" }\nroad = { speed = 50 }\n");
    vfs.insert("prefabs/avenue.toml", "tile = { color = \"#333\" }\nroad = { speed = 75 }\n");
    vfs.insert("scenes/main.toml", scene);
    vfs.insert(
        "tests/edit_under_traffic.toml",
        r#"
[test]
scene = "scenes/main.toml"
frames = 2200

[[input]]
frame = 480
press = "confirm"

[[expect]]
frame = 2200
event = "custom"
signal = "rerouted"
at_least = 2

[[expect]]
frame = 2200
entity = "hud"
props = { violations = 0, arrived = 2, timed_arrived = 2 }
props_at_least = { rerouted = 2, evicted = 1 }
"#,
    );

    let r1 = run_playtest(&vfs, "tests/edit_under_traffic.toml", Game::new("ce").system(CityEditDemo)).unwrap();
    assert!(r1.failures.is_empty(), "city edit playtest failed: {:?}", r1.failures);

    let r2 = run_playtest(&vfs, "tests/edit_under_traffic.toml", Game::new("ce").system(CityEditDemo)).unwrap();
    assert!(r2.failures.is_empty());
    assert_eq!(r1.state_hash, r2.state_hash, "playtest state hash must be deterministic");
}
