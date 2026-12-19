use super::*;
use crate::{InputFrame, NoSystems};
use rwgpuengine_core::rng::Rng;
use rwgpuengine_data::{SceneLoader, Vfs};
use std::fmt::Write;

fn street(length: i32) -> World {
    let mut scene = format!("[scene]\ncell = 8\n[ground]\nsize = [{length}, 16]\n");
    for x in 0..length {
        writeln!(scene, "[[entity]]\nname=\"r{x}\"\nprefab=\"street\"\npos=[{x}, 0]").unwrap();
    }
    let mut vfs = Vfs::new();
    vfs.insert("scenes/main.toml", scene);
    vfs.insert("prefabs/street.toml", "tile={color=\"#777\"}\nroad={speed=50}\n");
    let mut loader = SceneLoader::new(&vfs);
    let def = loader.load_scene("scenes/main.toml").unwrap_or_else(|| panic!("{:?}", loader.diags));
    World::new(&def, 7)
}

fn advance(w: &mut World) {
    w.tick(&InputFrame::default(), &mut NoSystems);
}

#[test]
fn frontage_and_rotation_are_bounded_and_hashed() {
    let mut w = street(140);
    let pristine = w.state_hash();
    for p in [[0, 0], [0, 4], [-1, 1], [139, 1], [i32::MAX, 1]] {
        assert_eq!(w.paint_lot(p, CityZone::Homes), None);
    }
    assert_eq!(w.state_hash(), pristine);
    for i in 0..65 {
        assert_eq!(w.paint_lot([i * 2, 1], CityZone::Homes), Some(i as u32));
    }
    let back = w.paint_lot([0, 3], CityZone::Shops).unwrap();
    let lot = *w.city_lots().get(back).unwrap();
    assert_eq!((lot.facing, lot.road), (3, [0, 0]));
    for cell in cells(lot.pos).unwrap() {
        assert_eq!(w.city_lots().at(cell), Some(&lot));
        assert!(w.paint_lot(cell, CityZone::Works).is_none());
    }
    let mut twin = w.clone();
    let changed = w.grow_lots([0, 0], 1, 100, |_, _, _| true);
    assert_eq!(changed.len(), 64);
    assert!(w.grow_lots([0, 0], 1, 100, |_, _, _| true).is_empty());
    assert_eq!(w.city_lots().count(CityZone::Homes, 1), 64);
    assert_eq!(w.city_lots().count(CityZone::Homes, 0), 1);
    assert_ne!(twin.state_hash(), w.state_hash());
    twin.grow_lots([0, 0], 1, 100, |_, _, _| true);
    assert_eq!(twin.state_hash(), w.state_hash());
    twin.city_lots.cursor = 0;
    assert_ne!(twin.state_hash(), w.state_hash());
    advance(&mut w);
    let changed = w.grow_lots([0, 0], 2, 100, |_, _, _| true);
    assert_eq!(changed.iter().map(|lot| lot.id).collect::<Vec<_>>(), [64, 65]);
}

#[test]
fn grows_then_rises_then_empties_one_day_after_the_road_is_cut() {
    let mut w = street(12);
    let id = w.paint_lot([8, 1], CityZone::Works).unwrap();
    let grow = |w: &mut World, t, u| {
        advance(w);
        w.grow_lots([0, 0], t, 10, |_, _, _| u);
        w.city_lots().get(id).unwrap().level
    };
    assert_eq!(grow(&mut w, 0, false), 0);
    assert_eq!(grow(&mut w, 1, true), 1);
    assert_eq!(grow(&mut w, 10, true), 1);
    assert_eq!(grow(&mut w, 11, true), 2);
    assert_eq!(grow(&mut w, 21, true), 3);
    assert_eq!(grow(&mut w, 31, true), 3);
    let road = w.find("r5").unwrap();
    w.get_mut(road).unwrap().enabled = false;
    assert_eq!(grow(&mut w, 32, true), 3);
    w.get_mut(road).unwrap().enabled = true;
    assert_eq!(grow(&mut w, 37, true), 3);
    w.get_mut(road).unwrap().enabled = false;
    assert_eq!(grow(&mut w, 38, true), 3);
    assert_eq!(grow(&mut w, 47, true), 3);
    assert_eq!(grow(&mut w, 48, true), 0);
    assert_eq!(grow(&mut w, 60, true), 0);
    let events = w.events.all().iter().filter_map(|e| e.signal.as_deref()).collect::<Vec<_>>();
    assert_eq!(events, ["grew", "rose", "rose", "emptied"]);
    w.get_mut(road).unwrap().enabled = true;
    assert_eq!(grow(&mut w, 61, true), 1);
    assert_eq!(w.bulldoze_lot([9, 2], 62).unwrap().level, 1);
    assert_eq!(grow(&mut w, 71, true), 0);
    assert_eq!(grow(&mut w, 72, true), 1);
}

#[test]
fn coverage_is_exact_at_600m_and_changes_on_edits_even_inside_a_single_edge() {
    let mut w = street(80);
    let park = w.paint_lot([0, 1], CityZone::Park).unwrap();
    w.paint_lot([75, 1], CityZone::Homes).unwrap();
    assert_eq!(w.land_value([0, 0]), 601);
    assert_eq!(w.land_value([74, 0]), 9);
    assert_eq!(w.land_value([75, 0]), 1);
    assert_eq!(w.land_value([76, 0]), 0);
    assert_eq!(w.land_value([76, 2]), 1); // frontage at x = 75
    w.paint_lot([78, 1], CityZone::Park).unwrap();
    assert_eq!(w.land_value([75, 0]), 1 + 577);
    let id = w.find("r40").unwrap();
    w.get_mut(id).unwrap().enabled = false;
    advance(&mut w);
    assert_eq!(w.land_value([40, 0]), 0);
    assert_eq!(w.land_value([75, 0]), 577);
    w.get_mut(id).unwrap().enabled = true;
    advance(&mut w);
    assert_eq!(w.land_value([75, 0]), 578);
    assert_eq!(w.bulldoze_lot([1, 2], 2).unwrap().id, park);
    assert_eq!(w.land_value([75, 0]), 577);
    assert!(w.city_lots().at([0, 1]).is_none());
    assert_eq!(w.paint_lot([0, 1], CityZone::Park), Some(park));
    assert_eq!(w.land_value([75, 0]), 578);
}

#[test]
fn budget_failure_cannot_publish_partial_park_or_double_charge_its_area() {
    let mut w = street(12);
    w.work.coverage_cells = CITY_COVERAGE_CELLS.get() - 4;
    assert_eq!(w.paint_lot([0, 1], CityZone::Park), None);
    assert!(w.city_lots().is_empty());
    assert_eq!(w.land_value([0, 0]), 0);
    assert_eq!(w.limits_hit()[0].limit.code.unwrap().code, "E0315");
    assert!(w.events.all().iter().any(|e| e.kind == EventKind::Error));
    advance(&mut w);
    assert_eq!(w.paint_lot([0, 1], CityZone::Park), Some(0));
    assert_eq!(w.land_value([0, 0]), 601);
    w.work.coverage_cells = CITY_COVERAGE_CELLS.get();
    assert!(w.bulldoze_lot([0, 2], 0).is_none());
    assert_eq!(w.land_value([0, 0]), 601);
    advance(&mut w);
    assert!(w.bulldoze_lot([0, 2], 1).is_some());
    assert_eq!(w.land_value([0, 0]), 0);
}

#[test]
fn stops_at_lot_and_park_limits_before_mutating_the_map() {
    for (limit, zone, code) in
        [(CITY_PREMISES.get(), CityZone::Homes, "E0313"), (CITY_PARKS.get(), CityZone::Park, "E0314")]
    {
        // One long road with room for exactly one too many 2x2 lots.
        let width = 2 * (limit + 1);
        let mut vfs = Vfs::new();
        vfs.insert(
            "scenes/main.toml",
            format!("[scene]\ncell = 8\n[ground]\nsize = [{width},3]\n[[entity]]\nprefab = \"street\"\npos = [0,0]\n"),
        );
        vfs.insert(
            "prefabs/street.toml",
            format!("footprint=[{width},1]\ntile={{color=\"#777\"}}\nroad={{speed=50}}\n"),
        );
        let mut loader = SceneLoader::new(&vfs);
        let def = loader.load_scene("scenes/main.toml").unwrap_or_else(|| panic!("{:?}", loader.diags));
        let mut w = World::new(&def, 7);
        for id in 0..limit {
            assert_eq!(w.paint_lot([2 * id as i32, 1], zone), Some(id as u32));
        }
        assert!(w.limits_hit().is_empty());
        assert_eq!(w.paint_lot([2 * limit as i32, 1], zone), None);
        assert_eq!(w.limits_hit()[0].limit.code.unwrap().code, code);
        assert_eq!(w.city_lots().len(), limit);
        assert!(w.city_lots().at([2 * limit as i32, 1]).is_none());
    }
}

#[test]
fn random_road_edits_match_a_cell_walk_on_dense_and_sparse_maps() {
    let mut rng = Rng::new(7);
    let mut roads = BTreeMap::new();
    for y in 0..10 {
        for x in 0..14 {
            roads.insert((x, y), if x % 3 == 0 { 75 } else { 50 });
        }
    }
    let parks = BTreeMap::from([(0, [0, 0]), (1, [6, 7]), (2, [13, 8])]);
    let mut coverage = coverage::Coverage::default();
    for edit in 0..100 {
        if edit == 75 {
            roads.insert((10_000_000, 10_000_000), 50);
        }
        let cell = (rng.below(14) as i32, rng.below(10) as i32);
        if roads.remove(&cell).is_none() {
            roads.insert(cell, 75);
        }
        // Sparse construction takes keys in (y,x) order.
        let net = RoadGraph::from_sparse_cells(&roads.iter().map(|(&(x, y), &s)| ((y, x), s)).collect(), 65.0);
        assert!(coverage.sync(&net, &parks, &mut 0));
        let mut expected = BTreeMap::new();
        for &origin in parks.values() {
            let mut layer = BTreeSet::from([origin]);
            let mut seen = BTreeSet::new();
            for d in 0..=9 {
                for [x, y] in std::mem::take(&mut layer) {
                    if !roads.contains_key(&(x, y)) || !seen.insert([x, y]) {
                        continue;
                    }
                    *expected.entry([x, y]).or_insert(0) += 601 - d * 65;
                    for [dx, dy] in ROAD_DIRS {
                        layer.insert([x + dx, y + dy]);
                    }
                }
            }
        }
        for y in 0..10 {
            for x in 0..14 {
                assert_eq!(coverage.value([x, y]), expected.get(&[x, y]).copied().unwrap_or(0), "edit {edit} {x} {y}");
            }
        }
    }
}
