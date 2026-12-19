use super::*;
use crate::{InputFrame, NoSystems};
use PopulationUse::*;
use rwgpuengine_data::{SceneLoader, Vfs};

fn street(length: i32) -> World {
    let mut files = Vfs::new();
    files.insert("prefabs/road.toml", "tile = { color = \"#555\" }\nroad = { speed = 50 }\n");
    let mut scene = String::from("[scene]\ncell = 8.0\n");
    for x in 0..=length {
        scene.push_str(&format!("\n[[entity]]\nprefab = \"road\"\npos = [{x}, 0]\n"));
    }
    files.insert("scenes/main.toml", scene);
    World::new(&SceneLoader::new(&files).load_scene("scenes/main.toml").unwrap(), 7)
}

fn advance(w: &mut World, minute: u64, n: usize) -> PopulationStats {
    let input = InputFrame::default();
    for _ in 0..n {
        w.tick(&input, &mut NoSystems);
        Step::new(w, &input, "town").advance_population(minute);
    }
    w.population().stats()
}

#[test]
fn morning_and_evening_walk_at_exactly_800_metres() {
    let mut w = street(100);
    let input = InputFrame::default();
    let mut s = Step::new(&mut w, &input, "town");
    s.set_commute_speed(60);
    s.set_worker_share(50);
    s.set_premises(1, [0, 0], Homes, 8);
    s.set_premises(2, [100, 0], Shops, 6);
    assert_eq!(advance(&mut w, 419, 1).walking, 0);
    let morning = advance(&mut w, 540, 1);
    assert_eq!((morning.workers, morning.employed, morning.walking, morning.drove), (4, 4, 4, 0));
    assert_eq!(advance(&mut w, 600, 540).at_work, 4);
    assert_eq!(advance(&mut w, 1019, 1).at_work, 4);
    assert_eq!(advance(&mut w, 1140, 1).walking, 4);
    let end = advance(&mut w, 1200, 540);
    assert_eq!((end.walked, end.walking, end.at_work), (8, 0, 0));
    assert_eq!(advance(&mut w, 1440 + 540, 1).walking, 4);
}

#[test]
fn commuters_above_the_cap_are_timed_and_all_arrivals_survive_substeps() {
    let mut w = street(101);
    let input = InputFrame::default();
    let mut s = Step::new(&mut w, &input, "town");
    s.set_commute_speed(60);
    s.set_city_traffic_cap(1);
    s.set_premises(1, [0, 0], Homes, 3);
    s.set_premises(2, [101, 0], Works, 3);
    let morning = advance(&mut w, 540, 1);
    assert_eq!((morning.driving, morning.timed, morning.walking), (1, 2, 0));
    Step::new(&mut w, &input, "town").set_commute_speed(0);
    assert_eq!(advance(&mut w, 540, 90), morning);
    let mut replay = w.clone();
    for copy in [&mut w, &mut replay] {
        Step::new(copy, &input, "town").set_commute_speed(60);
        assert_eq!(advance(copy, 600, 90).at_work, 3);
    }
    assert_eq!(w.state_hash(), replay.state_hash());
    assert!(w.audit_city_traffic().is_clean());
}

#[test]
fn blocked_departures_keep_their_route_and_a_road_edit_invalidates_it() {
    let mut w = street(101);
    let input = InputFrame::default();
    let mut s = Step::new(&mut w, &input, "town");
    s.set_route_budget(1);
    s.set_premises(1, [0, 0], Homes, 4);
    s.set_premises(2, [101, 0], Works, 4);
    assert_eq!(advance(&mut w, 540, 1).driving, 1);
    assert_eq!(advance(&mut w, 540, 15).waiting, 3);
    assert_eq!(w.router.searches_total, 4);
    w.get_mut(50).unwrap().enabled = false;
    advance(&mut w, 541, 10);
    assert_eq!(w.population().stats().drove, 1);
    assert_eq!(w.population().stats().waiting, 0);
    assert_eq!(w.population().stats().at_work, 0);
}

#[test]
fn removing_a_home_or_a_job_releases_slots_and_ignores_old_arrivals() {
    let mut w = street(101);
    let input = InputFrame::default();
    let mut s = Step::new(&mut w, &input, "town");
    s.set_commute_speed(60);
    s.set_premises(1, [0, 0], Homes, 2);
    s.set_premises(2, [101, 0], Works, 1);
    s.set_premises(3, [101, 0], Shops, 1);
    advance(&mut w, 540, 1);
    let mut s = Step::new(&mut w, &input, "town");
    s.set_premises(2, [101, 0], Works, 0);
    s.set_premises(1, [0, 0], Homes, 0);
    s.set_premises(1, [0, 0], Homes, 2);
    let now = advance(&mut w, 600, 100);
    assert_eq!((now.at_work, now.residents, now.jobs, now.employed), (0, 2, 1, 1));
    assert_eq!(advance(&mut w, 1440 + 540, 100).at_work, 1);
}

#[test]
fn goods_go_to_the_longest_waiting_shop_and_expire_after_two_days() {
    let mut w = street(8);
    let input = InputFrame::default();
    let mut s = Step::new(&mut w, &input, "town");
    s.set_commute_speed(30);
    s.set_premises(1, [0, 0], Works, 2);
    s.set_premises(2, [8, 0], Shops, 2);
    s.set_premises(3, [8, 0], Shops, 2);
    assert_eq!(advance(&mut w, 359, 1).trucks, 0);
    assert_eq!(advance(&mut w, 360, 1).trucks, 1);
    assert!(w.population().is_truck(w.city_traffic().car(0).unwrap().who));
    assert_eq!(advance(&mut w, 361, 40).deliveries, 1);
    assert_eq!(w.population().sites[&2].time, 361);
    assert_eq!(w.population().sites[&3].time, 0);
    assert_eq!(advance(&mut w, 721, 40).deliveries, 2);
    assert_eq!(w.population().sites[&3].time, 721);
    w.get_mut(4).unwrap().enabled = false;
    assert_eq!(advance(&mut w, 361 + 2 * DAY, 40).deliveries, 2);
    assert!(!w.population().shop_supplied(2, 361 + 2 * DAY));
    assert!(w.population().shop_supplied(3, 361 + 2 * DAY));
}

#[test]
fn an_excess_capacity_is_refused_before_allocating_or_changing_the_lot() {
    let mut w = street(1);
    let input = InputFrame::default();
    let mut s = Step::new(&mut w, &input, "town");
    s.set_premises(1, [0, 0], Homes, 1);
    assert!(!s.set_premises(1, [0, 0], Works, u32::MAX));
    assert_eq!(w.limits_hit()[0].limit, &CITY_CITIZENS);
    assert_eq!(w.population().stats().residents, 1);
    assert_eq!(w.population().stats().jobs, 0);
}

#[test]
fn a_long_road_still_allows_short_walks_between_frontages() {
    let mut w = street(128);
    let input = InputFrame::default();
    let mut s = Step::new(&mut w, &input, "town");
    s.set_premises(1, [30, 0], Homes, 1);
    s.set_premises(2, [90, 0], Shops, 1);
    s.set_commute_speed(60);
    assert_eq!(advance(&mut w, 540, 1).walking, 1);
    let start = w.city_walkers().next().unwrap();
    assert_eq!((start.pos, start.dir), ([240., 0.], 0));
    advance(&mut w, 540, 160);
    let halfway = w.city_walkers().next().unwrap();
    assert_eq!(halfway.pos, [480., 0.]);
    assert_eq!(halfway.metres, 240.);
    assert_eq!(advance(&mut w, 540, 160).at_work, 1);
    assert_eq!(w.city_walkers().count(), 0);
}

#[test]
fn a_timed_commuter_cannot_reach_a_cut_off_job() {
    let mut w = street(101);
    let input = InputFrame::default();
    let mut s = Step::new(&mut w, &input, "town");
    s.set_commute_speed(60);
    s.set_city_traffic_cap(0);
    s.set_premises(1, [0, 0], Homes, 1);
    s.set_premises(2, [101, 0], Shops, 1);
    assert_eq!(advance(&mut w, 540, 1).timed, 1);
    w.get_mut(50).unwrap().enabled = false;
    let stranded = advance(&mut w, 600, 80);
    assert_eq!((stranded.timed, stranded.at_work), (0, 0));
    w.get_mut(50).unwrap().enabled = true;
    assert_eq!(advance(&mut w, 540 + DAY, 80).at_work, 1);
}
