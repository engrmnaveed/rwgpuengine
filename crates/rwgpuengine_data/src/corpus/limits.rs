//! Sizes over the limits (E0209).

use super::*;

/// `n` entities made from `prefab`, each on a cell of their own.
pub(super) fn copies_of(prefab: &str, n: usize) -> String {
    (0..n).map(|i| format!("[[entity]]\nprefab = \"{prefab}\"\npos = [{}, {}]\n\n", i % 64, i / 64)).collect()
}

/// A prefab of one mebibyte (most of it a comment).
pub(super) fn mebibyte_prefab() -> String {
    let body = "tile = {}\n";
    format!("{body}#{}\n", "x".repeat((1 << 20) - body.len() - 2))
}

/// A playtest of `n` [[expect]] tables.
pub(super) fn expects(n: usize) -> String {
    (0..n).map(|_| "[[expect]]\nevent = \"moved\"\n").collect()
}

pub(super) fn limit_cases() -> Vec<Case> {
    let long = "k".repeat(129);
    let exactly = "k".repeat(128);
    let max_file = rwgpuengine_core::limits::FILE_BYTES.value as usize;
    let mut v = vec![
        case("limits/file", with(&[("scenes/main.toml", &format!("#{}\n", "x".repeat(max_file - 1)))])),
        case("limits/file-exactly", with(&[("tests/t.toml", &format!("#{}\n", "x".repeat(max_file - 2)))])),
        case("limits/key", scene_with(&format!("[[entity]]\nname = \"e\"\n{long} = 1\n"))),
        case("limits/key-exactly", scene_with(&format!("[[entity]]\nname = \"e\"\nprops = {{ {exactly} = 1 }}\n"))),
        case("limits/prop-key", scene_with(&format!("[[entity]]\nname = \"e\"\nprops = {{ {long} = 1, b = 2 }}\n"))),
        case("limits/counts-key", scene_with(&format!("[[entity]]\nname = \"e\"\ncounts = {{ {long} = \"hut\" }}\n"))),
        case(
            "limits/name",
            scene_with(&format!(
                "[[entity]]\nname = \"{long}\"\n\n[[connect]]\nfrom = \"plate\"\nsignal = \"pressed\"\nto = \"{long}x\"\naction = \"enable\"\n"
            )),
        ),
        case("limits/name-exactly", scene_with(&format!("[[entity]]\nname = \"{exactly}\"\n"))),
        case("limits/ground", bare_scene("[ground]\nsize = [4097, 4096]\n\n[[entity]]\nprefab = \"nope\"\n")),
        case("limits/ground-exactly", bare_scene("[ground]\nsize = [4096, 4096]\n")),
        case("limits/ground-huge", bare_scene("[ground]\nsize = [2147483647, 2147483647]\n")),
        case(
            "limits/map",
            bare_scene(&format!("[ground]\nmap = [\"{}\"]\n\n[[terrain]]\nchar = \"g\"\n", "g".repeat(16_777_217))),
        ),
        case(
            "limits/covered",
            scene_with(
                "[[entity]]\nname = \"field\"\npos = [0, 9]\nfootprint = [2048, 2049]\ntile = {}\n\n[[entity]]\nprefab = \"nope\"\n",
            ),
        ),
        case(
            "limits/covered-adds-up",
            scene_with(
                "[[entity]]\npos = [0, 9]\nfootprint = [2048, 1024]\ntile = {}\n\n[[entity]]\ncells = [[0, 2000], [1, 2000]]\nfootprint = [1024, 1024]\ntile = {}\n",
            ),
        ),
        case(
            "limits/footprint-huge",
            scene_with("[[entity]]\npos = [0, 9]\nfootprint = [2147483647, 2147483647]\nblock = {}\nsolid = true\n"),
        ),
        // A free body can touch (2 radius / cell, rounded up, + 1) cells along x and along y.
        case("limits/free-body", scene_with("[[entity]]\nname = \"blob\"\nat = [3.5, 2.5]\nradius = 8\n")),
        case("limits/free-body-exactly", scene_with("[[entity]]\nname = \"blob\"\nat = [3.5, 2.5]\nradius = 7.5\n")),
        case("limits/free-body-default", scene_with("[[entity]]\nname = \"blob\"\nat = [3.5, 2.5]\n")),
        case(
            "limits/free-body-cells",
            with(&[(
                "scenes/main.toml",
                &format!(
                    "{}\n[[entity]]\nname = \"blob\"\nat = [1, 1]\nradius = 4\n\n[[entity]]\nname = \"bead\"\nat = [1, 1]\nradius = 3.75\n",
                    base_scene().replacen("seed = 4\n", "seed = 4\ncell = 0.5\n", 1)
                ),
            )]),
        ),
        case(
            "limits/prefab-copies",
            with(&[
                ("prefabs/big.toml", &mebibyte_prefab()),
                (
                    "scenes/main.toml",
                    &format!("{}\n[[entity]]\nprefab = \"wal\"\n\n{}", base_scene(), copies_of("big", 129)),
                ),
            ]),
        ),
        case(
            "limits/prefab-copies-exactly",
            bare(&[
                ("rwgpu.toml", PROJECT),
                ("prefabs/big.toml", &mebibyte_prefab()),
                ("scenes/main.toml", &copies_of("big", 128)),
            ]),
        ),
        case("limits/playtest", with(&[("tests/t.toml", &expects(100_001))])),
        case(
            "limits/playtest-exactly",
            with(&[("tests/t.toml", &format!("[test]\nscene = \"scenes/main.toml\"\n{}", expects(100_000)))]),
        ),
    ];
    // Every cell of `cells` is an entity.
    let cells: Vec<String> = (0..1_000_001).map(|i| format!("[{}, {}]", i % 1000, i / 1000)).collect();
    v.push(case(
        "limits/entities",
        bare_scene(&format!(
            "[[entity]]\nprefab = \"nope\"\n\n[[entity]]\ncells = [{}]\ntile = {{}}\n",
            cells.join(", ")
        )),
    ));
    // Several limits, and other problems, in the files of one project.
    v.push(case(
        "limits/everything",
        with(&[
            ("rwgpu.toml", &format!("[project]\nname = \"all\"\nengine = \"0.0\"\n{long} = 1\n")),
            ("prefabs/big.toml", &mebibyte_prefab()),
            ("prefabs/odd.toml", &format!("{long} = 1\n")),
            ("scenes/a.toml", "[ground]\nsize = [5000, 5000]\n\n[[entity]]\nprefab = \"odd\"\n"),
            ("scenes/b.toml", &format!("[[entity]]\nprefab = \"wal\"\n\n{}", copies_of("big", 130))),
            (
                "scenes/c.toml",
                "[[entity]]\nfootprint = [3000, 3000]\nblock = {}\n\n[[entity]]\nname = \"x\"\nsprit = {}\n",
            ),
            ("scenes/d.toml", &format!("[[entity]]\nname = \"{long}\"\n")),
            ("tests/t.toml", &format!("[test]\nscene = \"scenes/c.toml\"\n{}", expects(100_001))),
            ("tests/u.toml", "[[expect]]\nentity = \"zeppelin\"\npos = [0, 0]\n"),
        ]),
    ));
    // Shape lists (ADR 0029): one over the limit in a scene and in a prefab, and one of exactly the limit.
    let most = rwgpuengine_core::limits::SHAPES_IN_A_LIST.get();
    let shapes = |n: usize| -> String {
        (0..n)
            .map(|i| format!("[[shape]]\nkind = \"box\"\nat = [0, 0, {}]\nsize = [1, 1, 0.5]\n\n", i as f32 * 0.5))
            .collect()
    };
    let in_scene = |n: usize| {
        format!("[[entity]]\nname = \"tower\"\npos = [0, 2]\n\n{}", shapes(n).replace("[[shape]]", "[[entity.shape]]"))
    };
    let towers = "[[entity]]\nprefab = \"tower\"\npos = [0, 2]\n\n[[entity]]\nprefab = \"tower\"\npos = [1, 2]\n";
    v.push(case("limits/shapes", scene_with(&format!("{}\n[[entity]]\nprefab = \"nope\"\n", in_scene(most + 1)))));
    v.push(case("limits/shapes-exactly", scene_with(&in_scene(most))));
    v.push(case(
        "limits/shapes-prefab",
        with(&[
            ("prefabs/tower.toml", &shapes(most + 2)),
            ("scenes/main.toml", &format!("{}\n{towers}", base_scene())),
        ]),
    ));
    // The last cell an entity can cover (ADR 0031): a footprint's far edge,
    // its cell plus its footprint, is at most the largest integer.
    let at = |text: &str| scene_with(&format!("[[entity]]\nname = \"far\"\n{text}\n"));
    // Positions are 32-bit floats: 2147483520 is the last whole number below 2^31 they hold.
    v.push(case("limits/last-cell", at("pos = [2147483520, 3]\nfootprint = [127, 1]\ntile = {}")));
    v.push(case("limits/past-the-last-cell", at("pos = [2147483647, 3]\ntile = {}")));
    v.push(case(
        "limits/past-the-last-cell-footprint",
        at("pos = [2147483645, 2147483640]\nfootprint = [2, 8]\nblock = {}\nsolid = true"),
    ));
    v.push(case(
        "limits/past-the-last-cell-turned",
        at("pos = [2147483640, 3]\nfootprint = [1, 8]\nturn = 90\ntile = {}"),
    ));
    v.push(case("limits/past-the-last-cell-far-away", at("pos = [1e30, -1e30]\nsprite = {}\nmover = {}")));
    v.push(case(
        "limits/past-the-last-cell-cells",
        scene_with("[[entity]]\nprefab = \"house\"\ncells = [[1, 4], [2147483647, 0], [2147483646, 2147483646]]\n"),
    ));
    v.push(case("limits/past-the-last-cell-data", at("pos = [2147483647, 2147483647]\nprops = { n = 1 }")));
    // A spawned copy's cells (ADR 0031): over the limit, at it, long and thin, spawned
    // twice (one diagnostic), the review's 8000 x 8000, and a large prefab only placed.
    let spawns = |n: usize| {
        let one = "[[connect]]\nfrom = \"ground\"\nsignal = \"tapped\"\naction = \"spawn\"\nprefab = \"big\"\n\n";
        format!("{}\n{}", base_scene(), one.repeat(n))
    };
    let big = |w: u32, h: u32, scene: &str| {
        with(&[("prefabs/big.toml", &format!("footprint = [{w}, {h}]\nblock = {{}}\n")), ("scenes/main.toml", scene)])
    };
    v.push(case("limits/spawned-cells", big(17, 16, &spawns(1))));
    v.push(case("limits/spawned-cells-exactly", big(16, 16, &spawns(1))));
    v.push(case("limits/spawned-cells-long", big(257, 1, &spawns(1))));
    v.push(case("limits/spawned-cells-twice", big(17, 17, &spawns(2))));
    v.push(case("limits/spawned-cells-huge", big(8000, 8000, &spawns(1))));
    let placed = format!("{}\n[[entity]]\nprefab = \"big\"\npos = [0, 9]\n", base_scene());
    v.push(case("limits/spawned-cells-only-placed", big(100, 100, &placed)));
    // Terrains: a map of 256 is `files/terrains-256`, of 255 `files/terrains-255`.
    // Plain ground makes no use of its [[terrain]] tables and loads as before.
    let plain = many_terrains(256).replacen("map = [", "size = [2, 2]\n# map = [", 1);
    v.push(case("limits/terrains-plain-ground", bare_scene(&plain)));
    // A prefab's `place` (ADR 0031): more rules than the limit, more names in
    // one list, and exactly the limit of each.
    let most = rwgpuengine_core::limits::PLACE_RULES.get();
    let names = |n: usize| (0..n).map(|i| format!("\"house{i}\"")).collect::<Vec<_>>().join(", ");
    let rules = |n: usize| (0..n).map(|_| "[[place]]\ntouching = [\"house\"]\n\n").collect::<String>();
    let spawned = format!(
        "{}\n[[connect]]\nfrom = \"plate\"\nsignal = \"pressed\"\naction = \"spawn\"\nprefab = \"dock\"\n",
        base_scene()
    );
    let dock = |text: String| {
        with(&[("prefabs/dock.toml", &format!("tile = {{}}\n\n{text}")), ("scenes/main.toml", &spawned)])
    };
    v.push(case("limits/place-rules", dock(rules(most + 1))));
    v.push(case("limits/place-rules-exactly", dock(rules(most))));
    v.push(case("limits/place-names", dock(format!("place = {{ touching = [{}] }}\n", names(most + 1)))));
    v.push(case("limits/place-names-exactly", dock(format!("place = {{ on = [{}] }}\n", names(most)))));
    // A scene's `systems`: the game code that runs in it (ADR 0034). The loader reads the names; only the
    // game's own command knows whether it has them.
    let systems = |value: &str| {
        let scene = base_scene().replacen("seed = 4\n", &format!("seed = 4\nsystems = {value}\n"), 1);
        with(&[("scenes/main.toml", &scene)])
    };
    let names = |n: usize| format!("[{}]", (0..n).map(|i| format!("\"s{i}\"")).collect::<Vec<_>>().join(", "));
    let most = rwgpuengine_core::limits::SCENE_SYSTEMS.value as usize;
    v.push(case("limits/scene-systems", systems(&names(most + 1))));
    v.push(case("limits/scene-systems-exactly", systems(&names(most))));
    v.push(case("limits/scene-systems-not-a-list", systems("\"walkers\"")));
    v
}
