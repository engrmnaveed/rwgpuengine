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
