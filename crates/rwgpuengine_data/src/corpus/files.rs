//! Inputs that reach each place the loader reports a problem, alone, several
//! in one file and spread over the files of one project.

use super::*;

/// The project file: (name, rwgpu.toml).
pub(super) const PROJECT_FILES: &[(&str, &str)] = &[
    ("syntax", "[project\nname = \"t\"\n"),
    ("empty", ""),
    ("unknown-key", "[project]\nname = \"t\"\nnmae = \"x\"\n"),
    ("unknown-section", "[project]\nname = \"t\"\n\n[render]\nfast = true\n"),
    ("missing-name", "[project]\nmain_scene = \"scenes/main.toml\"\n"),
    ("wrong-type", "[project]\nname = 3\n"),
    ("display-range", "[project]\nname = \"t\"\n\n[display]\nwidth = 0\nheight = 99999\nbackground = \"blue\"\n"),
    ("sim-range", "[project]\nname = \"t\"\n\n[sim]\ntick_rate = 5000\nseed = -1\n"),
    ("iso-range", "[project]\nname = \"t\"\n\n[iso]\ntile_width = 2\ntile_height = 2.5\n"),
    ("main-missing-hint", "[project]\nname = \"t\"\nmain_scene = \"scenes/mian.toml\"\n"),
    ("main-missing-no-hint", "[project]\nname = \"t\"\nmain_scene = \"levels/zzz.toml\"\n"),
    ("main-path-invalid", "[project]\nname = \"t\"\nmain_scene = \"/abs/main.toml\"\n"),
    ("main-path-backslash", "[project]\nname = \"t\"\nmain_scene = \"scenes\\\\main.toml\"\n"),
    ("engine-mismatch", "[project]\nname = \"t\"\nengine = \"9.9\"\n"),
    ("engine-invalid", "[project]\nname = \"t\"\nengine = \"not-a-version\"\n"),
    ("display-ok", "[project]\nname = \"t\"\n\n[display]\nwidth = 320\nheight = 240\nbackground = \"#000\"\n"),
    ("project-not-a-table", "project = \"t\"\n"),
];

/// Keep the pin's relationship to the running version across releases.
pub(super) fn engine_cases() -> Vec<Case> {
    let running = rwgpuengine_core::ENGINE_VERSION;
    let (major, minor, Some(patch)) = rwgpuengine_core::parse_engine_version(running).unwrap() else { unreachable!() };
    [
        ("engine-match", format!("{major}.{minor}"), ""),
        ("engine-patch", running.to_owned(), ""),
        ("engine-patch-mismatch", format!("{major}.{minor}.{}", patch + 1), ""),
        ("engine-and-main-missing", format!("{major}.{}", minor + 1), "main_scene = \"scenes/nope.toml\"\n"),
    ]
    .into_iter()
    .map(|(name, version, extra)| {
        let project = format!("[project]\nname = \"t\"\nengine = \"{version}\"\n{extra}");
        case(format!("project/{name}"), with(&[("rwgpu.toml", &project)]))
    })
    .collect()
}

#[test]
fn patch_warnings_follow_the_release_history() {
    // The running version here is deliberately synthetic so we exercise
    // upgrades even when the repository is on the first patch in a series.
    for (pin, changed, warn) in [
        ("1.2.4", &[][..], true),
        ("1.1.3", &[], true),
        ("2.2.3", &[], true),
        ("1.2", &[(1, 2, 3)], false),
        ("1.2.3", &[(1, 2, 3)], false),
        ("1.2.1", &[(1, 2, 1), (1, 2, 4), (1, 3, 2), (0, 2, 2)], false),
        ("1.2.1", &[(1, 2, 2)], true),
        ("1.2.1", &[(1, 2, 3)], true),
    ] {
        let text = format!("[project]\nname = \"t\"\nengine = \"{pin}\"\n");
        let vfs = with(&[("rwgpu.toml", &text)]);
        let (project, diags) = crate::load::load_project_for(&vfs, "1.2.3", changed);
        assert!(project.is_some());
        let codes: Vec<_> = diags.iter().map(|d| d.code).collect();
        assert_eq!(codes, if warn { &["W0205"][..] } else { &[] }, "{pin} {changed:?}");
    }
}

/// Entities, appended to the base scene: (name, text).
pub(super) const ENTITY_SNIPS: &[(&str, &str)] = &[
    ("unknown-prefab-hint", "[[entity]]\nprefab = \"wal\"\npos = [1, 2]\n"),
    ("unknown-prefab-no-hint", "[[entity]]\nprefab = \"zeppelin\"\npos = [1, 2]\n"),
    ("unknown-prefab-subfolder", "[[entity]]\nprefab = \"props/wall\"\npos = [1, 2]\n"),
    ("name-with-cells", "[[entity]]\nname = \"rocks\"\nprefab = \"wall\"\ncells = [[0, 2], [1, 2]]\n"),
    ("duplicate-name", "[[entity]]\nname = \"plate\"\npos = [2, 2]\ntile = {}\n"),
    (
        "duplicate-name-twice",
        "[[entity]]\nname = \"hint\"\npos = [2, 2]\n\n[[entity]]\nname = \"hint\"\npos = [3, 2]\n",
    ),
    ("reserved-ground", "[[entity]]\nname = \"ground\"\npos = [2, 2]\ntile = {}\n"),
    ("reserved-self", "[[entity]]\nname = \"self\"\npos = [2, 2]\n"),
    ("props-and-counts", "[[entity]]\nname = \"tally\"\nprops = { huts = 1 }\ncounts = { huts = \"hut\" }\n"),
    (
        "footprint-and-behaviors",
        "[[entity]]\nname = \"big\"\npos = [0, 2]\nfootprint = [2, 1]\nmover = {}\nwander = {}\nsprite = {}\n",
    ),
    ("footprint-pushable", "[[entity]]\npos = [0, 2]\nfootprint = [1, 2]\npushable = true\nblock = {}\n"),
    (
        "footprint-screen",
        "[[entity]]\nname = \"panel\"\nscreen_pos = [0, 0]\nfootprint = [3, 1]\nlabel = { text = \"x\" }\n",
    ),
    ("footprint-zero", "[[entity]]\nname = \"flat\"\npos = [0, 2]\nfootprint = [0, -3]\ntile = {}\n"),
    (
        "label-unclosed",
        "[[entity]]\nname = \"sign\"\npos = [2, 2]\nlabel = { text = \"Score {points\" }\nprops = { points = 0 }\n",
    ),
    ("label-single-brace", "[[entity]]\nname = \"sign\"\npos = [2, 2]\nlabel = { text = \"a } b\" }\n"),
    ("label-bad-placeholder", "[[entity]]\nname = \"sign\"\npos = [2, 2]\nlabel = { text = \"{a b}\" }\n"),
    ("label-empty-placeholder", "[[entity]]\nname = \"sign\"\npos = [2, 2]\nlabel = { text = \"{}\" }\n"),
    (
        "label-unknown-prop-hint",
        "[[entity]]\nname = \"sign\"\npos = [2, 2]\nlabel = { text = \"Score {point}\" }\nprops = { points = 0 }\n",
    ),
    ("label-unknown-props-no-hint", "[[entity]]\npos = [2, 2]\nlabel = { text = \"{zzz} and {qqq}\" }\n"),
    (
        "label-unsupported-chars",
        "[[entity]]\nname = \"sign\"\npos = [2, 2]\nlabel = { text = \"Caf\u{e9} \u{f1} \u{e9}\\t\" }\n",
    ),
    (
        "label-unsupported-allowed",
        "[[entity]]\nname = \"sign\"\npos = [2, 2]\nlabel = { text = \"Caf\u{e9}\" }\nallow = [\"w0207\"]\n",
    ),
    ("label-escaped-braces", "[[entity]]\nname = \"sign\"\npos = [2, 2]\nlabel = { text = \"{{x}} }}\" }\n"),
    (
        "label-on-prefab",
        "[[entity]]\nname = \"sign\"\nprefab = \"coin\"\npos = [2, 2]\nlabel = { text = \"{n}\" }\nprops = { n = 1 }\n",
    ),
    (
        "pushable-moving",
        "[[entity]]\nname = \"box\"\npos = [2, 2]\nblock = {}\npushable = true\nmover = {}\npatrol = { path = [[2, 2]] }\n",
    ),
    (
        "screen-world-parts",
        "[[entity]]\nname = \"badge\"\nscreen_pos = [4, 4]\nblock = {}\ntrigger = {}\nsolid = true\npushable = true\ntile = {}\n",
    ),
    ("screen-movers", "[[entity]]\nscreen_pos = [4, 4]\nmover = {}\npatrol = { path = [[0, 0]] }\nwander = {}\n"),
    ("counts-unknown-prefab-hint", "[[entity]]\nname = \"tally\"\ncounts = { huts = \"hutt\" }\n"),
    ("counts-unknown-prefab-no-hint", "[[entity]]\nname = \"tally\"\ncounts = { a = \"zeppelin\", b = \"airship\" }\n"),
    (
        "cells-checked-once",
        "[[entity]]\npos = [0, 0, 2]\ncells = [[0, 2], [1, 2], [2, 2]]\nlabel = { text = \"{nothing}\" }\ncounts = { n = \"nope\" }\n",
    ),
    ("cells-one-checked", "[[entity]]\ncells = [[0, 2]]\nlabel = { text = \"{zz}\" }\ncounts = { n = \"nope\" }\n"),
    (
        "rules-and-counts",
        "[[entity]]\nname = \"x\"\npos = [0, 2]\nfootprint = [2, 1]\nmover = {}\ncounts = { n = \"nope\" }\nlabel = { text = \"{zz}\" }\n",
    ),
    ("cells-duplicates", "[[entity]]\nprefab = \"coin\"\ncells = [[0, 2], [0, 2]]\n"),
    ("cells-bad-item", "[[entity]]\nprefab = \"coin\"\ncells = [[0, 2], [1], \"x\", [1.5, 2]]\n"),
    ("cells-empty", "[[entity]]\nprefab = \"coin\"\ncells = []\n"),
    (
        "pos-wrong",
        "[[entity]]\nname = \"p1\"\npos = \"here\"\n\n[[entity]]\nname = \"p2\"\npos = [1]\n\n[[entity]]\nname = \"p3\"\npos = [1, 2, 3, 4]\n",
    ),
    ("pos-not-finite", "[[entity]]\nname = \"p1\"\npos = [nan, 0]\n\n[[entity]]\nname = \"p2\"\npos = [inf, 1]\n"),
    (
        "pos-rounding",
        "[[entity]]\nname = \"half\"\npos = [4.5, 1.49]\ntile = {}\n\n[[entity]]\nname = \"edge\"\npos = [7.6, -0.5]\ntile = {}\n",
    ),
    ("name-invalid", "[[entity]]\nname = \"a b\"\npos = [2, 2]\n\n[[entity]]\nname = \"\"\npos = [2, 2]\n"),
    ("name-wrong-type", "[[entity]]\nname = 7\npos = [2, 2]\n"),
    ("unknown-key-hint", "[[entity]]\nname = \"e\"\nsprit = { color = \"#fff\" }\n"),
    ("unknown-key-no-hint", "[[entity]]\nname = \"e\"\nzzzzzzzz = 1\n"),
    ("unknown-component-key", "[[entity]]\nname = \"e\"\nsprite = { colour = \"#fff\", sise = [1, 1] }\n"),
    ("component-wrong-type", "[[entity]]\nname = \"e\"\nsprite = 3\nblock = \"tall\"\nmover = []\n"),
    ("color-invalid", "[[entity]]\nname = \"e\"\nsprite = { color = \"orange\" }\ntile = { color = \"#12345\" }\n"),
    (
        "enum-invalid",
        "[[entity]]\nname = \"e\"\nsprite = { shape = \"circel\" }\npatrol = { path = [[0, 0]], mode = \"bounce\" }\n",
    ),
    ("int-range", "[[entity]]\nname = \"e\"\nlabel = { text = \"x\", scale = 9 }\nmover = { step_frames = 0 }\n"),
    ("num-range", "[[entity]]\nname = \"e\"\nblock = { height = 100.0 }\n"),
    ("props-nested", "[[entity]]\nname = \"e\"\nprops = { a = [1], b = { c = 1 }, d = 1, e = nan }\n"),
    ("props-wrong-type", "[[entity]]\nname = \"e\"\nprops = 3\ncounts = [\"x\"]\n"),
    ("counts-not-names", "[[entity]]\nname = \"e\"\ncounts = { a = 3, b = \"x y\" }\n"),
    ("allow-invalid", "[[entity]]\nname = \"e\"\nallow = [\"E0101\", 3, \"W0291\", \"nonsense\", \"W0201\"]\n"),
    ("allow-wrong-type", "[[entity]]\nname = \"e\"\nallow = \"W0201\"\n"),
    ("missing-required", "[[entity]]\nname = \"e\"\nlabel = {}\npatrol = {}\n"),
    ("bool-wrong-type", "[[entity]]\nname = \"e\"\nsolid = \"yes\"\nenabled = 1\npushable = 0\n"),
];

/// Static placement, appended to the base scene.
pub(super) const PLACEMENT_SNIPS: &[(&str, &str)] = &[
    ("solid-overlap", "[[entity]]\nprefab = \"wall\"\npos = [5, 1]\n"),
    ("solid-overlap-allowed-first", "[[entity]]\nprefab = \"wall\"\npos = [5, 1]\nallow = [\"W0201\"]\n"),
    ("solid-overlap-footprint", "[[entity]]\nname = \"shed\"\nprefab = \"house\"\npos = [6, 0]\n"),
    ("solid-overlap-three", "[[entity]]\nprefab = \"wall\"\ncells = [[1, 3], [1, 3], [1, 3]]\n"),
    ("solid-disabled-ignored", "[[entity]]\nprefab = \"wall\"\npos = [5, 1]\nenabled = false\n"),
    ("pushable-on-wall", "[[entity]]\nname = \"box\"\npos = [7, 1]\nblock = {}\npushable = true\n"),
    ("actor-in-solid", "[[entity]]\nname = \"ghost\"\npos = [5, 1]\nsprite = {}\nwander = {}\n"),
    ("actor-in-solid-unnamed", "[[entity]]\npos = [7, 0]\nsprite = {}\npatrol = { path = [[7, 0]] }\n"),
    (
        "actor-in-solid-allowed",
        "[[entity]]\nname = \"ghost\"\npos = [5, 1]\nsprite = {}\nwander = {}\nallow = [\"W0206\"]\n",
    ),
    ("actor-in-house", "[[entity]]\nname = \"ghost\"\npos = [5, 4]\nsprite = {}\nwander = {}\n"),
    (
        "actor-in-disabled-solid",
        "[[entity]]\nprefab = \"wall\"\npos = [2, 5]\nenabled = false\n\n[[entity]]\nname = \"ghost\"\npos = [2, 5]\nsprite = {}\nmover = {}\n",
    ),
    ("actor-on-pushable", "[[entity]]\nname = \"ghost\"\npos = [2, 3]\nsprite = {}\nwander = {}\n"),
    ("actor-on-actor", "[[entity]]\nname = \"twin\"\npos = [0, 0]\nsprite = {}\nmover = {}\n"),
    ("disabled-actor-in-solid", "[[entity]]\nname = \"ghost\"\npos = [5, 1]\nwander = {}\nenabled = false\n"),
    (
        "actor-in-solid-actor",
        "[[entity]]\nname = \"rock\"\npos = [3, 3]\nsolid = true\nwander = {}\n\n[[entity]]\nname = \"ghost\"\npos = [3, 3]\nwander = {}\n",
    ),
    ("outside-ground", "[[entity]]\nname = \"far\"\npos = [9, 9]\ntile = {}\n"),
    ("outside-ground-negative", "[[entity]]\npos = [-1, 0]\ntile = {}\n"),
    ("outside-ground-footprint", "[[entity]]\nname = \"barn\"\nprefab = \"house\"\npos = [7, 5]\n"),
    ("outside-ground-screen", "[[entity]]\nname = \"far\"\nscreen_pos = [900, 900]\nlabel = { text = \"x\" }\n"),
    ("outside-ground-allowed", "[[entity]]\npos = [9, 9]\ntile = {}\nallow = [\"W0202\"]\n"),
    ("outside-ground-cells", "[[entity]]\nprefab = \"coin\"\ncells = [[8, 0], [0, 8], [1, 1], [-2, -2]]\n"),
    (
        "three-warnings-one-entity",
        "[[entity]]\nprefab = \"wall\"\npos = [9, 0]\n\n[[entity]]\nname = \"lost\"\npos = [9, 0]\nsprite = {}\nmover = {}\nsolid = true\n",
    ),
    ("data-entity-anywhere", "[[entity]]\nname = \"data\"\npos = [99, 99]\nprops = { a = 1 }\n"),
];

/// [[connect]] tables, appended to the base scene.
pub(super) const CONNECT_SNIPS: &[(&str, &str)] = &[
    (
        "from-both",
        "[[connect]]\nfrom = \"plate\"\nfrom_prefab = \"house\"\nsignal = \"pressed\"\nto = \"door\"\naction = \"enable\"\n",
    ),
    ("from-neither", "[[connect]]\nsignal = \"pressed\"\nto = \"door\"\naction = \"enable\"\n"),
    ("from-unknown-hint", "[[connect]]\nfrom = \"plat\"\nsignal = \"pressed\"\nto = \"door\"\naction = \"enable\"\n"),
    (
        "from-unknown-no-hint",
        "[[connect]]\nfrom = \"zeppelin\"\nsignal = \"pressed\"\nto = \"door\"\naction = \"enable\"\n",
    ),
    ("from-cells-entity", "[[connect]]\nfrom = \"wall\"\nsignal = \"tapped\"\nto = \"door\"\naction = \"enable\"\n"),
    (
        "from-prefab-unknown",
        "[[connect]]\nfrom_prefab = \"hous\"\nsignal = \"tapped\"\nto = \"door\"\naction = \"enable\"\n",
    ),
    (
        "from-prefab-unknown-no-hint",
        "[[connect]]\nfrom_prefab = \"zeppelin\"\nsignal = \"tapped\"\nto = \"door\"\naction = \"enable\"\n",
    ),
    ("signal-typo", "[[connect]]\nfrom = \"plate\"\nsignal = \"presed\"\nto = \"door\"\naction = \"enable\"\n"),
    (
        "signal-changed-never",
        "[[connect]]\nfrom = \"door\"\nsignal = \"changed\"\nto = \"door\"\naction = \"enable\"\n",
    ),
    (
        "signal-spawned-never",
        "[[connect]]\nfrom = \"plate\"\nsignal = \"spawned\"\nto = \"door\"\naction = \"enable\"\n",
    ),
    (
        "signal-refused-never",
        "[[connect]]\nfrom = \"plate\"\nsignal = \"refused\"\nto = \"door\"\naction = \"enable\"\n",
    ),
    ("signal-other-never", "[[connect]]\nfrom = \"plate\"\nsignal = \"zzz\"\nto = \"door\"\naction = \"enable\"\n"),
    ("signal-custom-trigger", "[[connect]]\nfrom = \"pad\"\nsignal = \"off\"\nto = \"door\"\naction = \"enable\"\n"),
    (
        "signal-custom-trigger-typo",
        "[[connect]]\nfrom = \"pad\"\nsignal = \"of\"\nto = \"door\"\naction = \"enable\"\n",
    ),
    (
        "signal-prefab-pressed",
        "[[connect]]\nfrom_prefab = \"house\"\nsignal = \"pressed\"\nto = \"door\"\naction = \"enable\"\n",
    ),
    (
        "signal-prefab-spawned",
        "[[connect]]\nfrom_prefab = \"house\"\nsignal = \"spawned\"\nto = \"town\"\naction = \"add\"\nprop = \"coins\"\nvalue = -1\n",
    ),
    (
        "signal-prefab-changed-never",
        "[[connect]]\nfrom_prefab = \"wall\"\nsignal = \"changed\"\nto = \"door\"\naction = \"enable\"\n",
    ),
    (
        "signal-prefab-refused-never",
        "[[connect]]\nfrom_prefab = \"wall\"\nsignal = \"refused\"\nto = \"door\"\naction = \"enable\"\n",
    ),
    (
        "signal-prefab-spawned-never",
        "[[connect]]\nfrom_prefab = \"coin\"\nsignal = \"spawned\"\nto = \"door\"\naction = \"enable\"\n",
    ),
    (
        "signal-prefab-collected",
        "[[connect]]\nfrom_prefab = \"coin\"\nsignal = \"collected\"\nto = \"hud\"\naction = \"add\"\nprop = \"coins\"\n",
    ),
    (
        "signal-prefab-changed-named-copy",
        "[[entity]]\nname = \"bank\"\nprefab = \"coin\"\npos = [2, 2]\nprops = { n = 0 }\n\n[[connect]]\nfrom = \"plate\"\nsignal = \"pressed\"\nto = \"bank\"\naction = \"add\"\nprop = \"n\"\n\n[[connect]]\nfrom_prefab = \"coin\"\nsignal = \"changed\"\nto = \"door\"\naction = \"enable\"\n",
    ),
    (
        "signal-prefab-refused-named-copy",
        "[[entity]]\nname = \"shop\"\nprefab = \"hut\"\npos = [3, 5]\n\n[[connect]]\nfrom = \"shop\"\nsignal = \"tapped\"\naction = \"spawn\"\nprefab = \"hut\"\n\n[[connect]]\nfrom_prefab = \"hut\"\nsignal = \"refused\"\nto = \"door\"\naction = \"enable\"\n",
    ),
    (
        "signal-prefab-refused-self",
        "[[connect]]\nfrom_prefab = \"hut\"\nsignal = \"tapped\"\naction = \"spawn\"\nprefab = \"hut\"\n\n[[connect]]\nfrom_prefab = \"hut\"\nsignal = \"refused\"\nto = \"door\"\naction = \"enable\"\n",
    ),
    (
        "signal-ground-pressed",
        "[[connect]]\nfrom = \"ground\"\nsignal = \"pressed\"\nto = \"door\"\naction = \"enable\"\n",
    ),
    ("signal-ground-taped", "[[connect]]\nfrom = \"ground\"\nsignal = \"taped\"\nto = \"door\"\naction = \"enable\"\n"),
    (
        "signal-ground-changed",
        "[[connect]]\nfrom = \"ground\"\nsignal = \"changed\"\nto = \"door\"\naction = \"enable\"\n",
    ),
    (
        "signal-counts-changed",
        "[[connect]]\nfrom = \"job\"\nsignal = \"changed\"\nto = \"door\"\naction = \"enable\"\n",
    ),
    (
        "signal-cost-payer-changed",
        "[[connect]]\nfrom = \"town\"\nsignal = \"changed\"\nto = \"door\"\naction = \"enable\"\n",
    ),
    (
        "signal-self-changed",
        "[[connect]]\nfrom = \"hint\"\nsignal = \"tapped\"\nto = \"self\"\naction = \"set\"\nprop = \"msg\"\nvalue = \"x\"\n\n[[connect]]\nfrom = \"hint\"\nsignal = \"changed\"\nto = \"door\"\naction = \"enable\"\n",
    ),
    (
        "signal-and-form",
        "[[connect]]\nfrom = \"plate\"\nsignal = \"zzz\"\nto = \"door\"\naction = \"enable\"\nactions = [{ action = \"disable\", to = \"door\" }]\n",
    ),
    (
        "spawn-to-and-prefab",
        "[[connect]]\nfrom = \"ground\"\nsignal = \"tapped\"\naction = \"spawn\"\nto = \"town\"\n\n[[connect]]\nfrom = \"ground\"\nsignal = \"tapped\"\naction = \"spawn\"\nto = \"town\"\nprefab = \"hutt\"\n",
    ),
    (
        "action-both",
        "[[connect]]\nfrom = \"plate\"\nsignal = \"pressed\"\nto = \"door\"\naction = \"enable\"\nactions = [{ action = \"disable\", to = \"door\" }]\n",
    ),
    ("action-neither", "[[connect]]\nfrom = \"plate\"\nsignal = \"pressed\"\nto = \"door\"\n"),
    (
        "actions-top-keys",
        "[[connect]]\nfrom = \"plate\"\nsignal = \"pressed\"\nto = \"door\"\nprop = \"x\"\nvalue = 1\nprefab = \"hut\"\ncost = { entity = \"town\", prop = \"coins\", amount = 1 }\nactions = [{ action = \"disable\", to = \"door\" }]\n",
    ),
    ("actions-empty", "[[connect]]\nfrom = \"plate\"\nsignal = \"pressed\"\nactions = []\n"),
    ("actions-not-tables", "[[connect]]\nfrom = \"plate\"\nsignal = \"pressed\"\nactions = [1, \"x\"]\n"),
    (
        "actions-each-checked",
        "[[connect]]\nfrom = \"plate\"\nsignal = \"pressed\"\nactions = [{ to = \"door\" }, { action = \"disable\", to = \"dor\" }, { action = \"add\", to = \"hud\", prop = \"gold\" }, { action = \"spawn\" }, { action = \"spawn\", prefab = \"hutt\" }, { action = \"set\", to = \"hud\", prop = \"coins\" }, { action = \"enable\", to = \"door\", value = 3 }]\n",
    ),
    (
        "spawn-with-to",
        "[[connect]]\nfrom = \"ground\"\nsignal = \"tapped\"\naction = \"spawn\"\nprefab = \"hut\"\nto = \"town\"\n",
    ),
    ("spawn-no-prefab", "[[connect]]\nfrom = \"ground\"\nsignal = \"tapped\"\naction = \"spawn\"\n"),
    (
        "spawn-unknown-prefab",
        "[[connect]]\nfrom = \"ground\"\nsignal = \"tapped\"\naction = \"spawn\"\nprefab = \"hutt\"\n",
    ),
    (
        "spawn-unknown-prefab-no-hint",
        "[[connect]]\nfrom = \"ground\"\nsignal = \"tapped\"\naction = \"spawn\"\nprefab = \"zeppelin\"\n",
    ),
    (
        "spawn-twice",
        "[[connect]]\nfrom = \"plate\"\nsignal = \"pressed\"\naction = \"spawn\"\nprefab = \"hut\"\n\n[[connect]]\nfrom = \"pad\"\nsignal = \"on\"\nactions = [{ action = \"spawn\", prefab = \"hut\" }, { action = \"spawn\", prefab = \"coin\" }]\n",
    ),
    (
        "spawn-with-prop",
        "[[connect]]\nfrom = \"ground\"\nsignal = \"tapped\"\naction = \"spawn\"\nprefab = \"hut\"\nprop = \"x\"\nvalue = 2\n",
    ),
    (
        "cost-unknown-entity-hint",
        "[[connect]]\nfrom = \"pad\"\nsignal = \"on\"\naction = \"spawn\"\nprefab = \"hut\"\ncost = { entity = \"twon\", prop = \"coins\", amount = 3 }\n",
    ),
    (
        "cost-unknown-entity-no-hint",
        "[[connect]]\nfrom = \"pad\"\nsignal = \"on\"\naction = \"spawn\"\nprefab = \"hut\"\ncost = { entity = \"zeppelin\", prop = \"coins\", amount = 3 }\n",
    ),
    (
        "cost-unknown-prop",
        "[[connect]]\nfrom = \"pad\"\nsignal = \"on\"\naction = \"spawn\"\nprefab = \"hut\"\ncost = { entity = \"town\", prop = \"gold\", amount = 3 }\n",
    ),
    (
        "cost-counts-prop",
        "[[connect]]\nfrom = \"pad\"\nsignal = \"on\"\naction = \"spawn\"\nprefab = \"hut\"\ncost = { entity = \"job\", prop = \"houses\", amount = 1 }\n",
    ),
    (
        "cost-string-prop",
        "[[connect]]\nfrom = \"pad\"\nsignal = \"on\"\naction = \"spawn\"\nprefab = \"hut\"\ncost = { entity = \"hint\", prop = \"msg\", amount = 1 }\n",
    ),
    (
        "cost-zero",
        "[[connect]]\nfrom = \"pad\"\nsignal = \"on\"\naction = \"spawn\"\nprefab = \"hut\"\ncost = { entity = \"town\", prop = \"coins\", amount = 0 }\n",
    ),
    (
        "cost-negative",
        "[[connect]]\nfrom = \"pad\"\nsignal = \"on\"\naction = \"spawn\"\nprefab = \"hut\"\ncost = { entity = \"town\", prop = \"coins\", amount = -2.5 }\n",
    ),
    (
        "cost-float-on-int",
        "[[connect]]\nfrom = \"pad\"\nsignal = \"on\"\naction = \"spawn\"\nprefab = \"hut\"\ncost = { entity = \"town\", prop = \"coins\", amount = 1.5 }\n",
    ),
    (
        "cost-missing-amount",
        "[[connect]]\nfrom = \"pad\"\nsignal = \"on\"\naction = \"spawn\"\nprefab = \"hut\"\ncost = { entity = \"town\", prop = \"coins\" }\n",
    ),
    (
        "cost-float-on-float",
        "[[connect]]\nfrom = \"pad\"\nsignal = \"on\"\naction = \"spawn\"\nprefab = \"hut\"\ncost = { entity = \"hud\", prop = \"rate\", amount = 0.25 }\n",
    ),
    (
        "cost-unknown-key",
        "[[connect]]\nfrom = \"pad\"\nsignal = \"on\"\naction = \"spawn\"\nprefab = \"hut\"\ncost = { who = \"town\", prop = \"coins\", amount = 1 }\n",
    ),
    (
        "cost-on-non-spawn",
        "[[connect]]\nfrom = \"plate\"\nsignal = \"pressed\"\nto = \"door\"\naction = \"disable\"\ncost = { entity = \"town\", prop = \"coins\", amount = 1 }\n",
    ),
    (
        "prefab-on-non-spawn",
        "[[connect]]\nfrom = \"plate\"\nsignal = \"pressed\"\nto = \"door\"\naction = \"disable\"\nprefab = \"hut\"\n",
    ),
    ("non-spawn-no-to", "[[connect]]\nfrom = \"plate\"\nsignal = \"pressed\"\naction = \"toggle\"\n"),
    ("self-with-ground", "[[connect]]\nfrom = \"ground\"\nsignal = \"tapped\"\nto = \"self\"\naction = \"disable\"\n"),
    ("to-unknown-hint", "[[connect]]\nfrom = \"plate\"\nsignal = \"pressed\"\nto = \"dor\"\naction = \"enable\"\n"),
    (
        "to-unknown-no-hint",
        "[[connect]]\nfrom = \"plate\"\nsignal = \"pressed\"\nto = \"zeppelin\"\naction = \"enable\"\n",
    ),
    (
        "to-unknown-with-prop",
        "[[connect]]\nfrom = \"plate\"\nsignal = \"pressed\"\nto = \"hd\"\naction = \"add\"\nprop = \"coins\"\n",
    ),
    (
        "self-entity-add",
        "[[connect]]\nfrom = \"hud\"\nsignal = \"tapped\"\nto = \"self\"\naction = \"add\"\nprop = \"coins\"\n",
    ),
    (
        "self-entity-unknown-prop",
        "[[connect]]\nfrom = \"hud\"\nsignal = \"tapped\"\nto = \"self\"\naction = \"add\"\nprop = \"coin\"\n",
    ),
    (
        "self-unknown-source",
        "[[connect]]\nfrom = \"zeppelin\"\nsignal = \"tapped\"\nto = \"self\"\naction = \"set\"\nprop = \"coins\"\nvalue = 1\n",
    ),
    (
        "self-prefab-unknown-prop",
        "[[connect]]\nfrom_prefab = \"house\"\nsignal = \"tapped\"\nto = \"self\"\naction = \"add\"\nprop = \"level\"\n",
    ),
    ("add-no-prop", "[[connect]]\nfrom = \"plate\"\nsignal = \"pressed\"\nto = \"hud\"\naction = \"add\"\n"),
    (
        "add-counts-prop",
        "[[connect]]\nfrom = \"plate\"\nsignal = \"pressed\"\nto = \"job\"\naction = \"add\"\nprop = \"houses\"\n",
    ),
    (
        "set-counts-prop",
        "[[connect]]\nfrom = \"plate\"\nsignal = \"pressed\"\nto = \"job\"\naction = \"set\"\nprop = \"houses\"\nvalue = 1\n",
    ),
    (
        "add-string-prop",
        "[[connect]]\nfrom = \"plate\"\nsignal = \"pressed\"\nto = \"hud\"\naction = \"add\"\nprop = \"mode\"\n",
    ),
    (
        "add-float-on-int",
        "[[connect]]\nfrom = \"plate\"\nsignal = \"pressed\"\nto = \"hud\"\naction = \"add\"\nprop = \"coins\"\nvalue = 0.5\n",
    ),
    (
        "add-int-on-float",
        "[[connect]]\nfrom = \"plate\"\nsignal = \"pressed\"\nto = \"hud\"\naction = \"add\"\nprop = \"rate\"\nvalue = 1\n",
    ),
    (
        "add-string-value",
        "[[connect]]\nfrom = \"plate\"\nsignal = \"pressed\"\nto = \"hud\"\naction = \"add\"\nprop = \"rate\"\nvalue = \"1\"\n",
    ),
    (
        "set-no-value",
        "[[connect]]\nfrom = \"plate\"\nsignal = \"pressed\"\nto = \"hud\"\naction = \"set\"\nprop = \"coins\"\n",
    ),
    (
        "set-wrong-type",
        "[[connect]]\nfrom = \"plate\"\nsignal = \"pressed\"\nactions = [{ action = \"set\", to = \"hud\", prop = \"coins\", value = \"many\" }, { action = \"set\", to = \"hud\", prop = \"on\", value = \"yes\" }, { action = \"set\", to = \"hud\", prop = \"mode\", value = 2 }]\n",
    ),
    (
        "set-value-not-finite",
        "[[connect]]\nfrom = \"plate\"\nsignal = \"pressed\"\nto = \"hud\"\naction = \"set\"\nprop = \"rate\"\nvalue = nan\n",
    ),
    (
        "set-value-table",
        "[[connect]]\nfrom = \"plate\"\nsignal = \"pressed\"\nto = \"hud\"\naction = \"set\"\nprop = \"rate\"\nvalue = [1]\n",
    ),
    (
        "prop-on-enable",
        "[[connect]]\nfrom = \"plate\"\nsignal = \"pressed\"\nto = \"door\"\naction = \"enable\"\nprop = \"x\"\nvalue = 1\n",
    ),
    ("action-unknown", "[[connect]]\nfrom = \"plate\"\nsignal = \"pressed\"\nto = \"door\"\naction = \"disabel\"\n"),
    ("signal-missing", "[[connect]]\nfrom = \"plate\"\nto = \"door\"\naction = \"enable\"\n"),
    (
        "connect-unknown-key",
        "[[connect]]\nfrom = \"plate\"\nsignal = \"pressed\"\nto = \"door\"\naction = \"enable\"\nwhen_all = []\n",
    ),
];

/// `when` lists, each in a [[connect]] appended to the base scene.
pub(super) const WHEN_SNIPS: &[(&str, &str)] = &[
    ("reason-with-others", "{ reason = \"edge\", entity = \"town\", enabled = true }"),
    ("reason-unknown", "{ reason = \"water\" }"),
    ("no-entity", "{ enabled = true }"),
    ("unknown-entity-hint", "{ entity = \"pa\", occupied = true }"),
    ("unknown-entity-no-hint", "{ entity = \"zeppelin\", occupied = true }"),
    ("kinds-none", "{ entity = \"pad\" }"),
    ("kinds-two", "{ entity = \"pad\", occupied = true, enabled = true }"),
    ("kinds-three", "{ entity = \"hud\", occupied = true, enabled = true, prop = \"coins\" }"),
    ("compare-without-prop", "{ entity = \"pad\", enabled = true, at_least = 2, equals = 1 }"),
    ("compares-nothing", "{ entity = \"hud\", prop = \"coins\" }"),
    ("unknown-prop-hint", "{ entity = \"hud\", prop = \"coin\", at_least = 1 }"),
    ("unknown-prop-no-hint", "{ entity = \"pad\", prop = \"zzz\", equals = 1 }"),
    ("at-least-on-string", "{ entity = \"hud\", prop = \"mode\", at_least = 1 }"),
    ("at-most-on-bool", "{ entity = \"hud\", prop = \"on\", at_most = 1 }"),
    ("equals-type", "{ entity = \"hud\", prop = \"coins\", equals = \"3\" }"),
    ("equals-int-on-float", "{ entity = \"hud\", prop = \"rate\", equals = 1 }"),
    ("range-empty", "{ entity = \"hud\", prop = \"coins\", at_least = 3, at_most = 2 }"),
    ("type-and-range", "{ entity = \"hud\", prop = \"mode\", at_least = 3, at_most = 2, equals = 1 }"),
    ("counts-prop-equals", "{ entity = \"job\", prop = \"houses\", equals = \"two\" }"),
    (
        "several-items",
        "{ entity = \"zeppelin\", occupied = true }, { entity = \"pad\" }, { entity = \"hud\", prop = \"coin\", at_least = 1 }",
    ),
    ("item-not-table", "1, { entity = \"pad\", occupied = true }"),
    ("unknown-key", "{ entity = \"pad\", ocupied = true }"),
    ("not-finite", "{ entity = \"hud\", prop = \"rate\", at_least = inf }"),
    ("cells-entity", "{ entity = \"wall\", occupied = true }"),
];

pub(super) fn when_connect(cond: &str) -> String {
    format!(
        "[[connect]]\nfrom = \"plate\"\nsignal = \"pressed\"\nto = \"door\"\naction = \"disable\"\nwhen = [{cond}]\n"
    )
}

/// Grounds, each a scene of its own: (name, scene).
pub(super) const GROUND_SCENES: &[(&str, &str)] = &[
    ("terrain-char-empty", "[ground]\nmap = [\"g\"]\n\n[[terrain]]\nchar = \"\"\n\n[[terrain]]\nchar = \"g\"\n"),
    ("terrain-char-long", "[ground]\nmap = [\"g\"]\n\n[[terrain]]\nchar = \"ab\"\n\n[[terrain]]\nchar = \"g\"\n"),
    ("terrain-char-space", "[ground]\nmap = [\"g\"]\n\n[[terrain]]\nchar = \" \"\n\n[[terrain]]\nchar = \"g\"\n"),
    (
        "terrain-char-twice",
        "[ground]\nmap = [\"g\"]\n\n[[terrain]]\nchar = \"g\"\nname = \"grass\"\n\n[[terrain]]\nchar = \"g\"\nname = \"moss\"\n\n[[terrain]]\nchar = \"g\"\n",
    ),
    ("terrain-missing-char", "[ground]\nmap = [\"g\"]\n\n[[terrain]]\nname = \"x\"\n\n[[terrain]]\nchar = \"g\"\n"),
    ("terrain-char-not-string", "[ground]\nmap = [\"g\"]\n\n[[terrain]]\nchar = 7\n\n[[terrain]]\nchar = \"g\"\n"),
    (
        "terrain-bad-keys",
        "[ground]\nmap = [\"g\"]\n\n[[terrain]]\nchar = \"g\"\nname = \"a b\"\nbuild = \"no\"\ncolor = \"red\"\n",
    ),
    ("no-size-no-map", "[ground]\ncolor = \"#fff\"\n"),
    ("empty-ground-table", "[ground]\n"),
    ("ground-not-table", "ground = [8, 8]\n"),
    ("map-empty-row", "[ground]\nmap = [\"\"]\n"),
    ("map-empty-list", "[ground]\nmap = []\n"),
    ("map-ragged", "[ground]\nmap = [\"gg\", \"g\", \"ggg\"]\n\n[[terrain]]\nchar = \"g\"\n"),
    (
        "map-unknown-char",
        "[ground]\nmap = [\"gx\", \"gw\"]\n\n[[terrain]]\nchar = \"g\"\n\n[[terrain]]\nchar = \"w\"\n",
    ),
    ("map-unknown-none-declared", "[ground]\nmap = [\"ab\"]\n"),
    (
        "map-unknown-several-rows",
        "[ground]\nmap = [\"xg\", \"gy\", \"zz\", \"gg\"]\n\n[[terrain]]\nchar = \"g\"\nname = \"grass\"\n",
    ),
    ("map-unknown-unicode", "[ground]\nmap = [\"g\u{e9}\", \"g\u{1F600}\"]\n\n[[terrain]]\nchar = \"g\"\n"),
    ("map-ragged-and-unknown", "[ground]\nmap = [\"gx\", \"g\", \"xg\"]\n\n[[terrain]]\nchar = \"g\"\n"),
    ("map-size-mismatch", "[ground]\nmap = [\"gg\", \"gg\"]\nsize = [3, 2]\n\n[[terrain]]\nchar = \"g\"\n"),
    ("map-size-match", "[ground]\nmap = [\"gg\", \"gg\"]\nsize = [2, 2]\n\n[[terrain]]\nchar = \"g\"\n"),
    ("map-colors", "[ground]\nmap = [\"g\"]\ncolor = \"#fff\"\nalt_color = \"#eee\"\n\n[[terrain]]\nchar = \"g\"\n"),
    ("map-not-strings", "[ground]\nmap = [1, \"g\"]\n\n[[terrain]]\nchar = \"g\"\n"),
    (
        "map-unicode-terrain",
        "[ground]\nmap = [\"\u{e9}\u{e9}\", \"\u{e9}g\"]\n\n[[terrain]]\nchar = \"\u{e9}\"\n\n[[terrain]]\nchar = \"g\"\n",
    ),
    ("plain", "[ground]\nsize = [3, 2]\ncolor = \"#123\"\n"),
    ("plain-alt", "[ground]\nsize = [3, 2]\ncolor = \"#123\"\nalt_color = \"#456\"\n"),
    ("plain-size-wrong", "[ground]\nsize = [3]\n"),
    ("plain-size-float", "[ground]\nsize = [3.5, 2]\n"),
    ("terrain-without-map", "[ground]\nsize = [3, 2]\n\n[[terrain]]\nchar = \"g\"\n"),
    ("negative-size", "[ground]\nsize = [-3, 2]\n\n[[entity]]\npos = [0, 0]\ntile = {}\n"),
    ("zero-size", "[ground]\nsize = [0, 0]\n\n[[entity]]\npos = [0, 0]\ntile = {}\n"),
    ("not-tables", "entity = 3\nconnect = \"everything\"\nterrain = { char = \"g\" }\n"),
    ("no-ground", "[[entity]]\npos = [50, -50]\ntile = {}\nsolid = true\n\n[[entity]]\npos = [50, -50]\nwander = {}\n"),
];

/// Playtests, as tests/t.toml in the base project: (name, text).
pub(super) const PLAYTESTS: &[(&str, &str)] = &[
    ("syntax", "[test\nframes = 1\n"),
    ("empty", ""),
    ("input-kinds-none", "[[input]]\nframe = 1\n"),
    ("input-kinds-two", "[[input]]\nframe = 1\npress = \"up\"\ntap = [1, 1]\n"),
    ("input-kinds-camera-tap", "[[input]]\nframe = 1\ncamera = { turn = 90 }\ntap = [1, 1]\n"),
    ("input-kinds-all", "[[input]]\nframe = 1\npress = \"up\"\nhold = \"up\"\ntap = [1, 1]\ncamera = {}\nfor = 2\n"),
    ("for-without-hold", "[[input]]\nframe = 1\npress = \"up\"\nfor = 3\n"),
    (
        "input-after-end",
        "[test]\nframes = 10\n\n[[input]]\nframe = 10\npress = \"up\"\n\n[[input]]\nframe = 99\nhold = \"left\"\nfor = 2\n\n[[input]]\nframe = 9\ntap = [3, 3]\n",
    ),
    ("input-after-default-end", "[[input]]\nframe = 400\npress = \"up\"\n"),
    ("input-unknown-action", "[[input]]\nframe = 1\npress = \"jump\"\n"),
    ("input-missing-frame", "[[input]]\npress = \"up\"\n"),
    ("input-camera-bad", "[[input]]\nframe = 1\ncamera = { turn = 999, zoom = 0, view = \"fish\", spin = 1 }\n"),
    ("expect-count-without-prefab", "[[expect]]\ncount = 1\n"),
    (
        "expect-event-prefab-wrong",
        "[[expect]]\nevent = \"spawned\"\nprefab = \"house\"\ncount = 1\npos = [1, 1]\nenabled = true\n",
    ),
    ("expect-prefab-extra", "[[expect]]\nprefab = \"house\"\nentity = \"player\"\nsolid = true\n"),
    (
        "expect-prefab-event-keys",
        "[[expect]]\nprefab = \"house\"\nother = \"player\"\nat_most = 1\nat_least = 0\nsignal = \"x\"\nreason = \"solid\"\n",
    ),
    ("expect-checks-nothing", "[[expect]]\nframe = 3\n\n[[expect]]\nentity = \"player\"\n"),
    ("expect-mixes-event", "[[expect]]\nevent = \"moved\"\nentity = \"player\"\npos = [1, 0]\nprops = { a = 1 }\n"),
    (
        "expect-event-keys-without-event",
        "[[expect]]\nentity = \"player\"\npos = [1, 0]\nother = \"door\"\nat_most = 3\nat_least = 1\nsignal = \"s\"\n",
    ),
    ("expect-range", "[[expect]]\nevent = \"moved\"\nat_least = 3\nat_most = 1\n"),
    ("expect-changed-not-action", "[[expect]]\nevent = \"moved\"\nchanged = true\n"),
    ("expect-reason-not-blocked", "[[expect]]\nevent = \"moved\"\nreason = \"solid\"\n"),
    (
        "expect-frame-after-end",
        "[test]\nframes = 10\n\n[[expect]]\nframe = 11\nentity = \"player\"\npos = [0, 0]\n\n[[expect]]\nframe = 10\nentity = \"player\"\npos = [0, 0]\n\n[[expect]]\nframe = 12\nevent = \"moved\"\n",
    ),
    ("scene-missing-hint", "[test]\nscene = \"scenes/mian.toml\"\n"),
    ("scene-missing-no-hint", "[test]\nscene = \"levels/nothing.toml\"\n"),
    ("expect-prefab-unknown", "[[expect]]\nprefab = \"hous\"\ncount = 1\n\n[[expect]]\nprefab = \"zeppelin\"\n"),
    (
        "expect-other-unknown",
        "[[expect]]\nevent = \"blocked\"\nother = \"dor\"\n\n[[expect]]\nevent = \"blocked\"\nother = \"zeppelin\"\n",
    ),
    (
        "expect-entity-unknown",
        "[[expect]]\nentity = \"playr\"\npos = [0, 0]\n\n[[expect]]\nentity = \"zeppelin\"\nenabled = true\n",
    ),
    ("expect-event-entity-unknown", "[[expect]]\nevent = \"moved\"\nentity = \"zeppelin\"\nother = \"playr\"\n"),
    ("expect-props-unknown", "[[expect]]\nentity = \"hud\"\nprops = { coin = 0, mood = \"x\" }\n"),
    ("expect-props-type", "[[expect]]\nentity = \"hud\"\nprops = { coins = \"0\", rate = 1, on = 1, mode = 2.5 }\n"),
    ("expect-props-float-for-int", "[[expect]]\nentity = \"hud\"\nprops = { coins = 1.0 }\n"),
    ("expect-props-counts", "[[expect]]\nentity = \"job\"\nprops = { houses = 2 }\n"),
    ("expect-text-no-label", "[[expect]]\nentity = \"door\"\ntext = \"x\"\n"),
    ("expect-text-ok", "[[expect]]\nentity = \"hud\"\ntext = \"Coins: 0 play {ok}\"\n"),
    ("expect-cells-entity", "[[expect]]\nentity = \"wall\"\nenabled = true\n"),
    ("expect-unknown-event", "[[expect]]\nevent = \"exploded\"\n"),
    ("shot-missing-reference", "[[shot]]\nframe = 1\n"),
    ("shot-ok", "[[shot]]\nreference = \"tests/refs/a.png\"\n"),
    ("test-unknown-key", "[test]\nframez = 10\n"),
    ("test-frames-zero", "[test]\nframes = 0\n"),
    ("test-frames-huge", "[test]\nframes = 2000000\n\n[[input]]\nframe = 1500000\npress = \"up\"\n"),
    (
        "expect-everything",
        "[test]\nframes = 30\n\n[[expect]]\nentity = \"playr\"\npos = [0, 0]\n\n[[expect]]\nentity = \"hud\"\nprops = { coin = 1, coins = \"x\" }\ntext = \"t\"\n\n[[expect]]\nevent = \"blocked\"\nother = \"zeppelin\"\nreason = \"push\"\n\n[[expect]]\nprefab = \"hous\"\ncount = 2\n\n[[expect]]\ncount = 1\n\n[[expect]]\nframe = 31\nevent = \"moved\"\n",
    ),
];

/// Two names equally close to `gate_c`, written `gate_b` first: a hint that
/// takes names in file order says `gate_b`, one in sorted order `gate_a`.
pub(super) const TIES: &str =
    "[[entity]]\nname = \"gate_b\"\nprops = { n = 0 }\n\n[[entity]]\nname = \"gate_a\"\nprops = { n = 0 }\n";

/// Projects of several files.
pub(super) fn file_cases() -> Vec<Case> {
    let mut v = Vec::new();
    let ties = |connect: &str| scene_with(&format!("{TIES}\n{connect}"));
    v.push(case(
        "ties/from",
        ties("[[connect]]\nfrom = \"gate_c\"\nsignal = \"tapped\"\nto = \"door\"\naction = \"enable\"\n"),
    ));
    v.push(case(
        "ties/to",
        ties("[[connect]]\nfrom = \"plate\"\nsignal = \"pressed\"\nto = \"gate_c\"\naction = \"enable\"\n"),
    ));
    v.push(case(
        "ties/cost",
        ties("[[connect]]\nfrom = \"plate\"\nsignal = \"pressed\"\naction = \"spawn\"\nprefab = \"hut\"\ncost = { entity = \"gate_c\", prop = \"n\", amount = 1 }\n"),
    ));
    v.push(case(
        "ties/when",
        ties("[[connect]]\nfrom = \"plate\"\nsignal = \"pressed\"\nto = \"door\"\naction = \"enable\"\nwhen = [{ entity = \"gate_c\", enabled = true }]\n"),
    ));
    v.push(case(
        "ties/expect",
        with(&[
            ("scenes/main.toml", &format!("{}\n{TIES}", base_scene())),
            ("tests/t.toml", "[[expect]]\nentity = \"gate_c\"\nenabled = true\n\n[[expect]]\nevent = \"moved\"\nother = \"gate_c\"\n"),
        ]),
    ));
    v.push(case(
        "ties/props",
        scene_with(
            "[[entity]]\nname = \"meter\"\nprops = { level_b = 0, level_a = 0 }\nlabel = { text = \"{level_c}\" }\n",
        ),
    ));
    v.push(case(
        "ties/prefabs",
        scene_with_files(
            "[[entity]]\nprefab = \"tree_c\"\n\n[[entity]]\nname = \"count\"\ncounts = { n = \"tree_c\" }\n",
            &[("prefabs/tree_b.toml", "tile = {}\n"), ("prefabs/tree_a.toml", "tile = {}\n")],
        ),
    ));
    v.push(case("files/prefab-syntax", with(&[("prefabs/wall.toml", "block = {\n")])));
    v.push(case(
        "files/prefab-unknown-key-used-twice",
        with(&[("prefabs/wall.toml", "block = {}\nsolid = true\nsolidd = 1\n")]),
    ));
    v.push(case("files/prefab-unused-invalid", with(&[("prefabs/junk.toml", "zzz = 1\nname = \"x\"\n")])));
    v.push(case("files/prefab-empty", with(&[("prefabs/blank.toml", "")])));
    v.push(case(
        "files/prefab-subfolder",
        scene_with_files(
            "[[entity]]\nprefab = \"props/tree\"\npos = [0, 2]\n\n[[entity]]\nprefab = \"props/tre\"\npos = [1, 2]\n",
            &[("prefabs/props/tree.toml", "sprite = { color = \"#2a2\" }\nsolid = true\n")],
        ),
    ));
    v.push(case(
        "files/prefab-invalid-from-prefab",
        scene_with_files(
            "[[connect]]\nfrom_prefab = \"junk\"\nsignal = \"tapped\"\nto = \"self\"\naction = \"add\"\nprop = \"x\"\n\n[[entity]]\nprefab = \"junk\"\npos = [0, 2]\n\n[[connect]]\nfrom = \"ground\"\nsignal = \"tapped\"\naction = \"spawn\"\nprefab = \"junk\"\n",
            &[("prefabs/junk.toml", "zzz = 1\n")],
        ),
    ));
    v.push(case(
        "files/spawn-screen-prefab",
        scene_with_files(
            "[[connect]]\nfrom = \"plate\"\nsignal = \"pressed\"\naction = \"spawn\"\nprefab = \"badge\"\n",
            &[("prefabs/badge.toml", "screen_pos = [0, 0]\nlabel = { text = \"x\" }\n")],
        ),
    ));
    v.push(case(
        "files/spawn-screen-prefab-cost",
        scene_with_files(
            "[[connect]]\nfrom = \"plate\"\nsignal = \"pressed\"\naction = \"spawn\"\nprefab = \"badge\"\ncost = { entity = \"town\", prop = \"coins\", amount = 0 }\n",
            &[("prefabs/badge.toml", "screen_pos = [0, 0]\nlabel = { text = \"x\" }\n")],
        ),
    ));
    v.push(case(
        "files/spawn-prefab-checks",
        scene_with_files(
            "[[connect]]\nfrom = \"plate\"\nsignal = \"pressed\"\nactions = [{ action = \"spawn\", prefab = \"rover\" }, { action = \"spawn\", prefab = \"rover\" }]\n\n[[connect]]\nfrom_prefab = \"rover\"\nsignal = \"spawned\"\nto = \"self\"\naction = \"add\"\nprop = \"fuel\"\n",
            &[(
                "prefabs/rover.toml",
                "footprint = [2, 2]\nmover = {}\nlabel = { text = \"{fuel} Caf\u{e9}\" }\ncounts = { n = \"zeppelin\" }\nprops = { n = 1 }\n",
            )],
        ),
    ));
    v.push(case(
        "files/self-prefab-label",
        scene_with_files(
            "[[connect]]\nfrom_prefab = \"meter\"\nsignal = \"tapped\"\nto = \"self\"\naction = \"set\"\nprop = \"level\"\nvalue = \"high\"\n\n[[connect]]\nfrom_prefab = \"meter\"\nsignal = \"tapped\"\nto = \"self\"\naction = \"add\"\nprop = \"tag\"\n\n[[connect]]\nfrom_prefab = \"meter\"\nsignal = \"tapped\"\nto = \"self\"\naction = \"add\"\nprop = \"count\"\n",
            &[("prefabs/meter.toml", "props = { level = 1, tag = \"a\" }\ncounts = { count = \"hut\" }\ntile = {}\n")],
        ),
    ));
    v.push(case(
        "files/main-scene-elsewhere",
        with(&[
            ("rwgpu.toml", "[project]\nname = \"t\"\nmain_scene = \"levels/one.toml\"\n"),
            (
                "levels/one.toml",
                "[[entity]]\nprefab = \"wal\"\n\n[[entity]]\nname = \"a\"\n\n[[entity]]\nname = \"a\"\n",
            ),
        ]),
    ));
    v.push(case(
        "files/two-scenes-one-bad-prefab",
        with(&[
            ("prefabs/wall.toml", "block = {}\nsolid = \"yes\"\n"),
            (
                "scenes/b.toml",
                "[[entity]]\nprefab = \"wall\"\npos = [1, 1]\n\n[[entity]]\nprefab = \"wall\"\npos = [2, 1]\n",
            ),
        ]),
    ));
    v.push(case("files/scene-empty", with(&[("scenes/main.toml", "")])));
    v.push(case(
        "files/not-toml-ignored",
        with(&[
            ("scenes/readme.md", "# notes"),
            ("prefabs/wall.txt", "x"),
            ("tests/notes.txt", "y"),
            ("other/x.toml", "zzz"),
        ]),
    ));
    v.push(case("files/project-only", bare(&[("rwgpu.toml", PROJECT)])));
    v.push(case("files/no-project", {
        let mut vfs = with(&[]);
        let mut out = Vfs::new();
        for p in vfs.paths().map(str::to_string).collect::<Vec<_>>() {
            if p != "rwgpu.toml" {
                out.insert(p.clone(), vfs.get(&p).unwrap_or_default().to_string());
            }
        }
        vfs = out;
        vfs
    }));
    v.push(case("files/empty", Vfs::new()));
    v.push(case(
        "files/no-project-broken-files",
        bare(&[("scenes/main.toml", "[[entity]]\nprefab = \"nope\"\n"), ("tests/t.toml", "[[input]]\nframe = 1\n")]),
    ));
    v.push(case(
        "files/test-scene-elsewhere",
        with(&[
            (
                "tests/t.toml",
                "[test]\nscene = \"levels/alt.toml\"\nframes = 5\n\n[[expect]]\nentity = \"knight\"\npos = [0, 0]\n\n[[expect]]\nentity = \"kngiht\"\nenabled = true\n",
            ),
            ("levels/alt.toml", "[ground]\nsize = [2, 2]\n\n[[entity]]\nname = \"knight\"\nsprite = {}\n"),
        ]),
    ));
    v.push(case(
        "files/test-scene-elsewhere-fails",
        with(&[
            (
                "tests/t.toml",
                "[test]\nscene = \"levels/alt.toml\"\n\n[[expect]]\nentity = \"zeppelin\"\npos = [0, 0]\n",
            ),
            ("tests/u.toml", "[test]\nscene = \"levels/alt.toml\"\n"),
            ("levels/alt.toml", "[[entity]]\nprefab = \"nope\"\n"),
        ]),
    ));
    v.push(case(
        "files/project-broken-playtests",
        with(&[
            ("rwgpu.toml", "[project]\nname = 3\n"),
            ("tests/t.toml", "[[expect]]\nentity = \"zeppelin\"\npos = [0, 0]\ncount = 3\n"),
        ]),
    ));
    v.push(case(
        "files/playtest-subfolder",
        with(&[("tests/more/deep.toml", "[[expect]]\nentity = \"zeppelin\"\npos = [0, 0]\n")]),
    ));
    v.push(Case {
        name: "files/playtest-not-found".into(),
        vfs: with(&[]),
        extra_playtests: vec!["tests/nothing.toml".into(), "levels/test.toml".into()],
    });
    v.push(case("files/scene-syntax", with(&[("scenes/main.toml", "[[entity]\nname = \"x\"\n")])));
    v.push(case(
        "files/scene-duplicate-key",
        with(&[("scenes/main.toml", "[[entity]]\nname = \"x\"\nname = \"y\"\n")]),
    ));
    v.push(case(
        "files/scene-unknown-top",
        with(&[("scenes/main.toml", "[[entiti]]\npos = [0, 0]\n\n[scen]\nname = \"x\"\n")]),
    ));
    v.push(case("files/scene-meta-bad", with(&[("scenes/main.toml", "[scene]\nname = 1\nseed = -4\ndoc = []\n")])));
    v.push(case(
        "files/camera-bad",
        with(&[(
            "scenes/main.toml",
            "[camera]\nview = \"fisheye\"\nzoom = 100\nturn = 720\ncenter = [1]\noffset = \"x\"\n",
        )]),
    ));
    v.push(case("files/terrains-255", bare_scene(&many_terrains(255))));
    v.push(case("files/terrains-256", bare_scene(&many_terrains(256))));
    v
}

pub(super) fn scene_with_files(extra: &str, files: &[(&str, &str)]) -> Vfs {
    let mut vfs = scene_with(extra);
    for (path, text) in files {
        vfs.insert(*path, *text);
    }
    vfs
}

/// A map that uses `n` terrains, one row of each character.
pub(super) fn many_terrains(n: u32) -> String {
    let chars: Vec<char> = (0..n).filter_map(|i| char::from_u32(0x4e00 + i)).collect();
    let row: String = chars.iter().collect();
    let mut s = format!("[ground]\nmap = [\"{row}\"]\n");
    for c in &chars {
        let _ = write!(s, "\n[[terrain]]\nchar = \"{c}\"\n");
    }
    s
}

/// One project with a problem of every kind, in many files.
pub(super) fn everything() -> Vfs {
    let mut vfs = with(&[
        ("rwgpu.toml", "[project]\nname = \"all\"\nengine = \"0.0\"\n\n[display]\nwidth = 0\n"),
        ("prefabs/wall.toml", "block = {}\nsolid = true\nsolidd = 1\n"),
        ("prefabs/junk.toml", "[x\n"),
    ]);
    let joined = |snips: &[(&str, &str)]| snips.iter().map(|(_, t)| *t).collect::<Vec<_>>().join("\n");
    vfs.insert("scenes/main.toml", format!("{}\n{}", base_scene(), joined(ENTITY_SNIPS)));
    vfs.insert("scenes/b.toml", format!("{}\n{}", base_scene(), joined(CONNECT_SNIPS)));
    vfs.insert("scenes/c.toml", format!("{}\n{}", base_scene(), joined(PLACEMENT_SNIPS)));
    let all_when: Vec<&str> = WHEN_SNIPS.iter().map(|(_, c)| *c).collect();
    vfs.insert("scenes/d.toml", format!("{}\n{}", base_scene(), when_connect(&all_when.join(", "))));
    for (i, (_, scene)) in GROUND_SCENES.iter().enumerate().step_by(3) {
        vfs.insert(format!("scenes/g{i:02}.toml"), *scene);
    }
    for (i, (_, text)) in PLAYTESTS.iter().enumerate().step_by(2) {
        vfs.insert(format!("tests/t{i:02}.toml"), *text);
    }
    vfs.insert(
        "tests/zz.toml",
        "[test]\nscene = \"scenes/b.toml\"\n\n[[expect]]\nentity = \"hud\"\nprops = { coin = 1 }\n",
    );
    vfs
}
