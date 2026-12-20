//! Boundary cases for the mayor's policies. The longer playthroughs live in tests/.
use super::*;
use rwgpuengine::testing::{TestWorld, call_with, steps, tap_ground, tap_on};

#[test]
fn demand_starts_one_household_and_compares_shares_without_rounding() {
    assert_eq!(demand(&PopulationStats::default()), [true, false, false]);
    let mut town =
        PopulationStats { residents: 10, workers: 5, jobs: 6, shop_jobs: 2, works_jobs: 4, ..Default::default() };
    assert_eq!(demand(&town), [true, false, false]);
    town.residents = 11;
    town.workers = 6;
    assert_eq!(demand(&town), [false, true, true]);
}

#[test]
fn clearing_a_home_keeps_the_zone_and_withdraws_its_residents() {
    let mut session = TestWorld::from_project(env!("CARGO_MANIFEST_DIR")).start(game());
    let home = [3, 62];
    let tools = tools::Tools;
    let select = |world: &mut rwgpuengine::World, name| {
        let button = world.find(name).unwrap();
        call_with(&tools, world, &tap_on(button));
    };
    select(&mut session.world, "Homes");
    for _ in 0..2 {
        call_with(&tools, &mut session.world, &tap_ground(home));
    }
    steps(&mut session, TICKS);
    let original = *session.world.city_lots().at(home).unwrap();
    assert_eq!(original.level, 1);
    assert_eq!(session.world.population().stats().residents, 4);
    select(&mut session.world, "Bulldoze");
    let hit = session.world.taken_by(home).unwrap();
    for _ in 0..2 {
        call_with(&tools, &mut session.world, &tap_on(hit));
    }
    steps(&mut session, TICKS);
    let cleared = *session.world.city_lots().at(home).unwrap();
    assert_eq!((cleared.id, cleared.zone, cleared.level), (original.id, CityZone::Homes, 0));
    assert_eq!(session.world.population().stats().residents, 0);
}

#[test]
fn the_camera_works_while_paused_and_sunlight_follows_the_town_clock() {
    use rwgpuengine::LiveInput;

    let mut s = TestWorld::from_project(env!("CARGO_MANIFEST_DIR")).start(game());
    let tap = |x, y| LiveInput { taps: vec![(x, y)], ..Default::default() };
    let overview = s.camera.zoom;
    s.step(&tap(79., 509.)); // Pause.
    s.step(&tap(130., 634.)); // Down.
    steps(&mut s, 3);
    assert_eq!(s.camera.zoom, overview * 2.0);
    assert_eq!(s.world.look_hour(), Some(6.0));
    s.step(&tap(53., 634.)); // Up.
    assert_eq!(s.camera.zoom, overview);
    s.step(&tap(79., 571.)); // 4x.
    steps(&mut s, 149);
    assert_eq!(s.world.look_hour(), Some(7.0));
}

// These tests supply resolved taps, as Session does after picking. This
// lets several independent strokes share the same simulation tick.
fn town_world() -> (rwgpuengine::World, Game) {
    let s = TestWorld::from_project(env!("CARGO_MANIFEST_DIR")).start(game());
    let mut systems = game();
    systems.select(&["tools".into(), "town".into()]).unwrap();
    (s.world, systems)
}

fn batch(taps: impl IntoIterator<Item = rwgpuengine::InputFrame>) -> rwgpuengine::InputFrame {
    rwgpuengine::InputFrame { taps: taps.into_iter().flat_map(|f| f.taps).collect(), ..Default::default() }
}

fn number(w: &rwgpuengine::World, key: &str) -> i64 {
    w.by_name("town").unwrap().props[key].as_num().unwrap() as i64
}

#[test]
fn replay_can_suppress_one_stroke_and_still_build_the_next_in_the_same_tick() {
    let (mut w, mut systems) = town_world();
    w.tick(&tap_ground([12, 64]), &mut systems);
    assert!(w.construction().is_empty());
    let mut alternate = w.clone();
    let mut redo = w.clone();
    let taps = batch([[14, 64], [17, 64], [19, 64]].map(tap_ground));
    w.tick(&taps, &mut systems);
    assert_eq!(w.construction(), &[0, 2]);
    assert_eq!(number(&w, "money"), 4800 - 6 * 8);

    alternate.skip_construction(&[0]);
    alternate.tick(&taps, &mut systems);
    assert_eq!(alternate.construction(), &[2]);
    assert_eq!(number(&alternate, "money"), 4800 - 3 * 8);
    assert_eq!(number(&alternate, "anchor_x"), -1);
    assert!(alternate.taken_by([12, 64]).is_none());
    assert!(alternate.taken_by([17, 64]).is_some());
    alternate.tick(&batch([[12, 64], [14, 64]].map(tap_ground)), &mut systems);
    assert_eq!(alternate.construction(), &[1]);
    assert_eq!(number(&alternate, "money"), 4800 - 6 * 8);

    redo.tick(&taps, &mut systems);
    assert_eq!(w.state_hash(), redo.state_hash());
}

#[test]
fn empty_refused_and_partially_overlapping_strokes_report_only_real_changes() {
    let (mut w, mut systems) = town_world();
    let bulldoze = tap_on(w.find("Bulldoze").unwrap());
    let taps = batch([
        tap_ground([0, 64]),
        tap_ground([11, 64]), // Highway only.
        tap_ground([10, 64]),
        tap_ground([13, 64]), // Two new cells.
        tap_ground([12, 64]),
        tap_ground([13, 64]), // Already there.
        bulldoze,
        tap_ground([10, 64]),
        tap_ground([12, 64]), // Highway protected, one refund.
        tap_ground([10, 64]),
        tap_ground([12, 64]), // Nothing left to clear.
    ]);
    let mut skipped = w.clone();
    w.tick(&taps, &mut systems);
    assert_eq!(w.construction(), &[3, 8]);
    assert_eq!(number(&w, "money"), 4800 - 16 + 4);
    skipped.skip_construction(&[8, 10]);
    skipped.tick(&taps, &mut systems);
    assert_eq!(skipped.construction(), &[3]);
    assert_eq!(number(&skipped, "money"), 4800 - 16);

    let town = w.find("town").unwrap();
    Step::new(&mut w, &Default::default(), "test").set(town, "money", 7);
    let road = tap_on(w.find("Road").unwrap());
    w.tick(&batch([road, tap_ground([12, 64]), tap_ground([12, 64])]), &mut systems);
    assert!(w.construction().is_empty());
    assert_eq!(number(&w, "money"), 7);
}

#[test]
fn single_park_stamps_zoning_and_demolition_are_independent_commits() {
    let (mut w, mut systems) = town_world();
    let park = tap_on(w.find("Park").unwrap());
    let homes = tap_on(w.find("Homes").unwrap());
    let clear = tap_on(w.find("Bulldoze").unwrap());
    let taps = batch([
        park,
        tap_ground([2, 62]),
        tap_ground([2, 62]), // Second park refused.
        homes,
        tap_ground([2, 62]),
        tap_ground([5, 63]), // Room only for the eastern home.
        tap_ground([4, 62]),
        tap_ground([5, 63]), // No room left.
    ]);
    let mut without_home = w.clone();
    without_home.skip_construction(&[5, 7]);
    without_home.tick(&taps, &mut systems);
    assert_eq!(without_home.construction(), &[1]);
    assert_eq!(without_home.city_lots().len(), 1);
    let mut without_parks = w.clone();
    without_parks.skip_construction(&[1, 2]);
    without_parks.tick(&taps, &mut systems);
    assert_eq!(without_parks.construction(), &[5]);
    assert_eq!(number(&without_parks, "money"), 4800);
    assert_eq!(without_parks.city_lots().count(CityZone::Homes, 0), 2);

    w.tick(&taps, &mut systems);
    assert_eq!(w.construction(), &[1, 5]);
    assert_eq!(number(&w, "money"), 4400);
    for _ in 1..TICKS {
        w.tick(&Default::default(), &mut systems);
    }
    assert_eq!(w.city_lots().at([4, 62]).unwrap().level, 1);
    let demo = batch([clear, tap_ground([2, 62]), tap_ground([2, 62]), tap_ground([4, 62]), tap_ground([4, 62])]);
    let mut kept = w.clone();
    kept.skip_construction(&[4]);
    kept.tick(&demo, &mut systems);
    assert_eq!(kept.construction(), &[2]);
    assert_eq!(kept.city_lots().at([4, 62]).unwrap().level, 1);
    w.tick(&demo, &mut systems);
    assert_eq!(w.construction(), &[2, 4]);
    assert!(w.city_lots().at([2, 62]).is_none());
    assert_eq!(w.city_lots().at([4, 62]).unwrap().level, 0);
    assert_eq!(w.population().stats().residents, 0);
}
