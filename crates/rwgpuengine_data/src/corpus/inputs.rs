//! The inputs of the loader tests (`tests.rs`), one case each.

use super::*;

pub(super) fn test_inputs() -> Vec<Case> {
    let mut v = Vec::new();
    let p = t::project;
    v.push(case(
        "tests/a-valid-project",
        p(&[
            ("prefabs/wall.toml", t::WALL),
            (
                "scenes/main.toml",
                "\n[ground]\nsize = [4, 4]\n\n[[entity]]\nname = \"player\"\npos = [0, 0]\nsprite = { color = \"#fc0\" }\nmover = {}\n\n[[entity]]\nprefab = \"wall\"\ncells = [[2, 0], [2, 1]]\n\n[[entity]]\nname = \"plate\"\npos = [1, 1]\ntile = {}\ntrigger = {}\n\n[[entity]]\nname = \"gate\"\nprefab = \"wall\"\npos = [2, 2]\nblock = { color = \"#a33\" }\n\n[[connect]]\nfrom = \"plate\"\nsignal = \"pressed\"\nto = \"gate\"\naction = \"disable\"\n",
            ),
            ("tests/smoke.toml", "\n[test]\nframes = 60\n\n[[input]]\nframe = 1\npress = \"right\"\n\n[[expect]]\nentity = \"player\"\npos = [1, 0]\n"),
        ]),
    ));
    v.push(case(
        "tests/missing-prefab",
        p(&[("prefabs/wall.toml", t::WALL), ("scenes/main.toml", "[[entity]]\nprefab = \"wal\"\npos = [0, 0]\n")]),
    ));
    v.push(case(
        "tests/reference-errors",
        p(&[(
            "scenes/main.toml",
            "\n[[entity]]\nname = \"a\"\npos = [0, 0]\n\n[[entity]]\nname = \"a\"\npos = [1, 0]\n\n[[entity]]\nname = \"b\"\ncells = [[0, 1]]\n\n[[connect]]\nfrom = \"a\"\nsignal = \"pressed\"\nto = \"gaet\"\naction = \"toggle\"\n",
        )]),
    ));
    v.push(case(
        "tests/static-placement",
        p(&[
            ("prefabs/wall.toml", t::WALL),
            (
                "scenes/main.toml",
                "[ground]\nsize = [2, 2]\n[[entity]]\nprefab = \"wall\"\ncells = [[0, 0], [0, 0], [5, 5]]\n",
            ),
        ]),
    ));
    v.push(case(
        "tests/playtest-checks",
        p(&[
            ("scenes/main.toml", "[[entity]]\nname = \"p\"\n"),
            (
                "tests/t.toml",
                "\n[test]\nframes = 10\n\n[[input]]\nframe = 20\npress = \"up\"\n\n[[input]]\nframe = 1\npress = \"up\"\ntap = [1, 1]\n\n[[expect]]\nentity = \"q\"\nenabled = true\n",
            ),
        ]),
    ));
    v.push(case(
        "tests/main-scene-and-engine",
        bare(&[
            ("rwgpu.toml", "[project]\nname = \"t\"\nengine = \"9.9\"\nmain_scene = \"scenes/mian.toml\"\n"),
            ("scenes/main.toml", ""),
        ]),
    ));
    v.push(case(
        "tests/reason-needs-blocked",
        p(&[
            ("scenes/main.toml", "[[entity]]\nname = \"p\"\n"),
            ("tests/t.toml", "[[expect]]\nevent = \"moved\"\nreason = \"solid\"\n"),
        ]),
    ));
    v.push(case(
        "tests/event-only-keys",
        p(&[
            ("scenes/main.toml", "[[entity]]\nname = \"p\"\n"),
            (
                "tests/t.toml",
                "[[expect]]\nentity = \"p\"\nenabled = true\nother = \"p\"\n\n[[expect]]\nevent = \"moved\"\nat_least = 3\nat_most = 1\n\n[[expect]]\nevent = \"blocked\"\nother = \"ghost\"\n",
            ),
        ]),
    ));
    for (i, allow) in ["", "allow = [\"W0201\"]", "allow = [\"E0101\"]", "allow = [\"W0291\"]"].iter().enumerate() {
        let scene = format!(
            "[[entity]]\nname = \"a\"\nprefab = \"wall\"\n\n[[entity]]\nname = \"b\"\nprefab = \"wall\"\n{allow}\n"
        );
        v.push(case(format!("tests/allow-{i}"), p(&[("prefabs/wall.toml", t::WALL), ("scenes/main.toml", &scene)])));
    }
    for (i, allow) in ["", "allow = [\"W0206\"]"].iter().enumerate() {
        let scene = format!(
            "[[entity]]\nprefab = \"wall\"\npos = [1, 1]\n\n[[entity]]\nname = \"bit\"\npos = [1, 1]\npatrol = {{ path = [[1, 1]] }}\n{allow}\n"
        );
        v.push(case(
            format!("tests/actor-in-solid-{i}"),
            p(&[("prefabs/wall.toml", t::WALL), ("scenes/main.toml", &scene)]),
        ));
    }
    let logic = |extra: &str| {
        let scene = format!("{}\n{extra}", t::LOGIC);
        p(&[("scenes/main.toml", &scene)])
    };
    v.push(case("tests/logic-valid", p(&[("scenes/main.toml", t::LOGIC)])));
    v.push(case(
        "tests/logic-unknown-prop",
        logic(
            "[[connect]]\nfrom = \"coin\"\nsignal = \"collected\"\nto = \"hud\"\naction = \"add\"\nprop = \"coin\"\n",
        ),
    ));
    let bad = [
        "action = \"add\"\nprop = \"mode\"",
        "action = \"set\"\nprop = \"coins\"\nvalue = \"many\"",
        "action = \"add\"\nprop = \"coins\"\nvalue = 0.5",
        "action = \"set\"\nprop = \"coins\"",
        "action = \"add\"",
        "action = \"disable\"\nprop = \"coins\"",
    ];
    for (i, body) in bad.iter().enumerate() {
        v.push(case(
            format!("tests/logic-props-{i}"),
            logic(&format!("[[connect]]\nfrom = \"coin\"\nsignal = \"collected\"\nto = \"hud\"\n{body}\n")),
        ));
    }
    let conds = [
        "{ entity = \"plate_c\", occupied = true }",
        "{ entity = \"plate_b\" }",
        "{ entity = \"plate_b\", occupied = true, enabled = true }",
        "{ entity = \"hud\", prop = \"coins\" }",
        "{ entity = \"hud\", prop = \"coin\", at_least = 1 }",
        "{ entity = \"hud\", prop = \"mode\", at_least = 1 }",
        "{ entity = \"hud\", prop = \"coins\", equals = \"3\" }",
        "{ entity = \"hud\", prop = \"coins\", at_least = 3, at_most = 2 }",
        "{ entity = \"plate_b\", enabled = true, at_least = 2 }",
        "{ entity = \"plate_b\", ocupied = true }",
    ];
    for (i, cond) in conds.iter().enumerate() {
        v.push(case(
            format!("tests/logic-when-{i}"),
            logic(&format!(
                "[[connect]]\nfrom = \"plate_b\"\nsignal = \"pressed\"\nto = \"door\"\naction = \"disable\"\nwhen = [{cond}]\n"
            )),
        ));
    }
    v.push(case(
        "tests/logic-changed",
        logic("[[connect]]\nfrom = \"door\"\nsignal = \"changed\"\nto = \"door\"\naction = \"enable\"\n"),
    ));
    let labels = [
        "label = { text = \"Score {score}\" }\nprops = { points = 0 }",
        "label = { text = \"Score {points\" }\nprops = { points = 0 }",
        "label = { text = \"a } b\" }",
        "label = { text = \"Caf\u{e9}\" }",
        "screen_pos = [4, 4]\nblock = {}",
        "screen_pos = [4, 4]\ntrigger = {}",
        "label = { text = \"x\", scale = 9 }",
    ];
    for (i, body) in labels.iter().enumerate() {
        v.push(case(
            format!("tests/logic-label-{i}"),
            logic(&format!("[[entity]]\nname = \"extra\"\npos = [4, 3]\n{body}\n")),
        ));
    }
    v.push(case("tests/logic-label-escaped", logic("[[entity]]\nname = \"e\"\nlabel = { text = \"{{x}}\" }\n")));
    v.push(case(
        "tests/logic-label-allowed",
        logic("[[entity]]\nname = \"e\"\nlabel = { text = \"Caf\u{e9}\" }\nallow = [\"W0207\"]\n"),
    ));
    let expects = [
        "entity = \"hud\"\nprops = { coins = 0 }\ntext = \"Coins: 0/3 play\"",
        "entity = \"hud\"\nprops = { coin = 0 }",
        "entity = \"hud\"\nprops = { coins = \"0\" }",
        "entity = \"door\"\ntext = \"x\"",
    ];
    for (i, body) in expects.iter().enumerate() {
        let test = format!("[test]\nframes = 10\n[[expect]]\n{body}\n");
        v.push(case(format!("tests/logic-expect-{i}"), p(&[("scenes/main.toml", t::LOGIC), ("tests/t.toml", &test)])));
    }
    let crate_scene = |extra: &str| {
        format!(
            "[ground]\nsize = [4, 4]\n\n[[entity]]\nname = \"c\"\npos = [1, 1]\nblock = {{}}\npushable = true\n{extra}\n"
        )
    };
    for (i, extra) in [
        "",
        "mover = {}",
        "\n[[entity]]\nname = \"w\"\npos = [1, 1]\nblock = {}\nsolid = true\n",
        "screen_pos = [1, 1]",
    ]
    .iter()
    .enumerate()
    {
        v.push(case(format!("tests/pushable-{i}"), p(&[("scenes/main.toml", &crate_scene(extra))])));
    }
    let b = t::builder_project;
    v.push(case(
        "tests/builder-valid",
        b("\n[[connect]]\nfrom = \"ground\"\nsignal = \"tapped\"\naction = \"spawn\"\nprefab = \"house\"\nwhen = [{ entity = \"town\", prop = \"coins\", at_least = 3 }]\n\n[[connect]]\nfrom_prefab = \"house\"\nsignal = \"spawned\"\nto = \"town\"\naction = \"add\"\nprop = \"coins\"\nvalue = -3\n\n[[connect]]\nfrom_prefab = \"house\"\nsignal = \"tapped\"\nto = \"self\"\naction = \"disable\"\n"),
    ));
    let terrain = |ground: &str| {
        let text = format!("{ground}\n[[terrain]]\nchar = \"g\"\n\n[[terrain]]\nchar = \"w\"\nbuild = false\n");
        p(&[("scenes/main.toml", &text)])
    };
    for (i, ground) in [
        "[ground]\nmap = [\"gg\", \"gw\"]",
        "[ground]\nmap = [\"gx\", \"gw\"]",
        "[ground]\nmap = [\"gg\", \"g\"]",
        "[ground]\nmap = [\"gg\", \"gw\"]\nsize = [3, 2]",
        "[ground]\nmap = [\"gg\", \"gw\"]\ncolor = \"#fff\"",
        "[ground]\ncolor = \"#fff\"",
    ]
    .iter()
    .enumerate()
    {
        v.push(case(format!("tests/terrain-{i}"), terrain(ground)));
    }
    v.push(case(
        "tests/terrain-chars",
        p(&[(
            "scenes/main.toml",
            "[ground]\nmap = [\"g\"]\n[[terrain]]\nchar = \"g\"\n[[terrain]]\nchar = \"g\"\n[[terrain]]\nchar = \"ab\"\n",
        )]),
    ));
    let spawn =
        |keys: &str| b(&format!("[[connect]]\nfrom = \"ground\"\nsignal = \"tapped\"\naction = \"spawn\"\n{keys}"));
    for (i, keys) in ["", "prefab = \"house\"\nto = \"town\"", "prefab = \"hosue\""].iter().enumerate() {
        v.push(case(format!("tests/spawn-{i}"), spawn(keys)));
    }
    let builder_snips = [
        "[[connect]]\nfrom = \"ground\"\nsignal = \"pressed\"\naction = \"spawn\"\nprefab = \"house\"",
        "[[connect]]\nfrom = \"ground\"\nsignal = \"tapped\"\nto = \"self\"\naction = \"disable\"",
        "[[connect]]\nsignal = \"tapped\"\nto = \"town\"\naction = \"disable\"",
        "[[connect]]\nfrom = \"town\"\nfrom_prefab = \"house\"\nsignal = \"tapped\"\nto = \"town\"\naction = \"disable\"",
        "[[connect]]\nfrom_prefab = \"house\"\nsignal = \"spawned\"\nto = \"town\"\naction = \"disable\"",
        "[[connect]]\nfrom_prefab = \"house\"\nsignal = \"tapped\"\nto = \"self\"\naction = \"add\"\nprop = \"level\"",
        "[[connect]]\nfrom = \"town\"\nsignal = \"tapped\"\naction = \"disable\"",
        "[[connect]]\nfrom = \"town\"\nsignal = \"tapped\"\nto = \"town\"\naction = \"disable\"\nprefab = \"house\"",
        "[[entity]]\npos = [0, 0]\nfootprint = [2, 1]\nmover = {}\nsprite = {}",
        "[[entity]]\nname = \"ground\"\npos = [0, 0]\ntile = {}",
        "[[entity]]\nname = \"self\"\npos = [0, 0]\ntile = {}",
        "[[entity]]\nprefab = \"house\"\npos = [0, 0]\n\n[[entity]]\npos = [1, 1]\nblock = {}\nsolid = true",
        "[[entity]]\nprefab = \"house\"\npos = [2, 2]",
    ];
    for (i, extra) in builder_snips.iter().enumerate() {
        v.push(case(format!("tests/builder-{i}"), b(extra)));
    }
    let house_test = |expect: &str| {
        let test = format!("[test]\nscene = \"scenes/main.toml\"\nframes = 10\n\n[[expect]]\n{expect}\n");
        p(&[
            ("prefabs/house.toml", t::HOUSE),
            ("scenes/main.toml", "[ground]\nsize = [4, 4]\n"),
            ("tests/t.toml", &test),
        ])
    };
    for (i, expect) in [
        "prefab = \"house\"\ncount = 0",
        "prefab = \"house\"\npos = [1, 1]",
        "prefab = \"hous\"\ncount = 1",
        "count = 1",
        "prefab = \"house\"\nenabled = true",
        "event = \"skipped\"\nprefab = \"house\"\nat_least = 1",
        "event = \"blocked\"\nreason = \"occupied\"\nprefab = \"house\"",
        "event = \"spawned\"\nprefab = \"house\"\ncount = 1",
        "event = \"spawned\"\nprefab = \"house\"\npos = [1, 1]",
    ]
    .iter()
    .enumerate()
    {
        v.push(case(format!("tests/prefab-expect-{i}"), house_test(expect)));
    }
    let refused = |when: &str| t::hint_on_refused(when);
    v.push(case("tests/refused-0", b(&refused(""))));
    v.push(case("tests/refused-1", b(&refused("when = [{ reason = \"terrain\" }]"))));
    v.push(case("tests/refused-2", b(&refused("").replace(t::SPAWN_HOUSE, ""))));
    v.push(case("tests/refused-3", b(&refused("when = [{ reason = \"water\" }]"))));
    v.push(case("tests/refused-4", b(&refused("when = [{ reason = \"edge\", entity = \"town\", enabled = true }]"))));
    v.push(case(
        "tests/refused-5",
        b(&refused("when = [{ reason = \"edge\" }]").replace("signal = \"refused\"", "signal = \"tapped\"")),
    ));
    v.push(case("tests/refused-6", b(&refused("when = [{ enabled = true }]"))));
    for (i, spawns) in [true, false].iter().enumerate() {
        let spawn = if *spawns {
            "[[connect]]\nfrom = \"town\"\nsignal = \"tapped\"\naction = \"spawn\"\nprefab = \"house\"\n"
        } else {
            ""
        };
        v.push(case(
            format!("tests/refused-town-{i}"),
            b(&format!(
                "{spawn}\n[[connect]]\nfrom = \"town\"\nsignal = \"refused\"\nto = \"town\"\naction = \"set\"\nprop = \"coins\"\nvalue = 0"
            )),
        ));
    }
    let job = |counts: &str, extra: &str| b(&format!("[[entity]]\nname = \"job\"\ncounts = {counts}\n{extra}"));
    let reads = "label = { text = \"Houses {houses}\" }\nscreen_pos = [0, 0]\n\n[[connect]]\nfrom = \"job\"\nsignal = \"changed\"\nto = \"town\"\naction = \"set\"\nprop = \"coins\"\nvalue = 9\nwhen = [{ entity = \"job\", prop = \"houses\", at_least = 2 }]";
    v.push(case("tests/counts-0", job("{ houses = \"house\" }", reads)));
    v.push(case("tests/counts-1", job("{ houses = \"hous\" }", "")));
    v.push(case("tests/counts-2", job("{ houses = 3 }", "")));
    v.push(case("tests/counts-3", job("{ houses = \"house\" }", "props = { houses = 0 }")));
    v.push(case(
        "tests/counts-4",
        job(
            "{ houses = \"house\" }",
            "\n[[connect]]\nfrom = \"town\"\nsignal = \"tapped\"\nto = \"job\"\naction = \"add\"\nprop = \"houses\"",
        ),
    ));
    v.push(case(
        "tests/counts-5",
        job(
            "{ houses = \"house\" }",
            "\n[[connect]]\nfrom = \"job\"\nsignal = \"changed\"\nto = \"town\"\naction = \"disable\"\nwhen = [{ entity = \"job\", prop = \"houses\", equals = \"two\" }]",
        ),
    ));
    v.push(case(
        "tests/counts-6",
        b("[[entity]]\nname = \"job\"\nprops = { n = 0 }\n\n[[connect]]\nfrom = \"job\"\nsignal = \"changed\"\nto = \"town\"\naction = \"disable\""),
    ));
    let grouped = |connect: &str| {
        b(&format!(
            "[[entity]]\nname = \"hint\"\nprops = {{ msg = \"\" }}\n\n[[connect]]\nfrom = \"ground\"\nsignal = \"tapped\"\n{connect}"
        ))
    };
    let ok = "actions = [\n  { action = \"spawn\", prefab = \"house\" },\n  { action = \"add\", to = \"town\", prop = \"coins\", value = -3 },\n  { action = \"set\", to = \"hint\", prop = \"msg\", value = \"\" },\n]";
    let groups = [
        ok.to_string(),
        format!("action = \"spawn\"\nprefab = \"house\"\n{ok}"),
        "when = []".to_string(),
        "to = \"town\"\nactions = [{ action = \"disable\", to = \"town\" }]".to_string(),
        "actions = []".to_string(),
        "actions = [{ to = \"town\" }]".to_string(),
        "actions = [{ action = \"disable\", to = \"twon\" }]".to_string(),
        "actions = [{ action = \"add\", to = \"town\", prop = \"gold\" }]".to_string(),
        "actions = [{ action = \"spawn\" }]".to_string(),
        "actions = [{ action = \"spawn\", prefab = \"hous\" }]".to_string(),
        "actions = [{ action = \"set\", to = \"hint\", prop = \"msg\", value = \"x\" }]\n\n[[connect]]\nfrom = \"hint\"\nsignal = \"changed\"\nto = \"town\"\naction = \"disable\"".to_string(),
    ];
    for (i, g) in groups.iter().enumerate() {
        v.push(case(format!("tests/actions-{i}"), grouped(g)));
    }
    for (i, expect) in
        ["event = \"action\"\nchanged = true\nat_least = 0", "event = \"skipped\"\nchanged = true\nat_least = 0"]
            .iter()
            .enumerate()
    {
        let test = format!("[test]\nscene = \"scenes/main.toml\"\nframes = 10\n\n[[expect]]\n{expect}\n");
        v.push(case(
            format!("tests/changed-{i}"),
            p(&[("scenes/main.toml", "[ground]\nsize = [4, 4]\n"), ("tests/t.toml", &test)]),
        ));
    }
    let costed = |cost: &str, extra: &str| {
        b(&format!(
            "[[entity]]\nname = \"sign\"\nprops = {{ msg = \"\" }}\ncounts = {{ houses = \"house\" }}\n\n[[connect]]\nfrom = \"ground\"\nsignal = \"tapped\"\naction = \"spawn\"\nprefab = \"house\"\ncost = {cost}\n{extra}"
        ))
    };
    let ok_cost = "{ entity = \"town\", prop = \"coins\", amount = 3 }";
    for (i, cost) in [
        ok_cost,
        "{ entity = \"twon\", prop = \"coins\", amount = 3 }",
        "{ entity = \"town\", prop = \"gold\", amount = 3 }",
        "{ entity = \"sign\", prop = \"msg\", amount = 3 }",
        "{ entity = \"sign\", prop = \"houses\", amount = 1 }",
        "{ entity = \"town\", prop = \"coins\", amount = 0 }",
        "{ entity = \"town\", prop = \"coins\", amount = -2 }",
        "{ entity = \"town\", prop = \"coins\", amount = 1.5 }",
        "{ entity = \"town\", prop = \"coins\" }",
    ]
    .iter()
    .enumerate()
    {
        v.push(case(format!("tests/cost-{i}"), costed(cost, "")));
    }
    v.push(case(
        "tests/cost-non-spawn",
        b(&format!(
            "[[connect]]\nfrom = \"town\"\nsignal = \"tapped\"\nto = \"town\"\naction = \"disable\"\ncost = {ok_cost}"
        )),
    ));
    v.push(case(
        "tests/cost-in-list",
        b(&format!(
            "[[connect]]\nfrom = \"ground\"\nsignal = \"tapped\"\ncost = {ok_cost}\nactions = [{{ action = \"spawn\", prefab = \"house\" }}]"
        )),
    ));
    v.push(case(
        "tests/cost-funds",
        costed(
            ok_cost,
            "\n[[connect]]\nfrom = \"ground\"\nsignal = \"refused\"\nto = \"sign\"\naction = \"set\"\nprop = \"msg\"\nvalue = \"too dear\"\nwhen = [{ reason = \"funds\" }]\n\n[[connect]]\nfrom = \"town\"\nsignal = \"changed\"\nto = \"sign\"\naction = \"set\"\nprop = \"msg\"\nvalue = \"paid\"",
        ),
    ));
    v
}
