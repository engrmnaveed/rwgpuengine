//! Generated worlds: the shapes the benchmarks load, at a thousand entities.

use super::*;

/// The smallest even side whose every other cell holds `n` things.
pub(super) fn side_for(n: usize) -> usize {
    let mut side = 2;
    while (side / 2) * (side / 2) < n {
        side += 2;
    }
    side
}

/// The 3D study's town: `n` wanderers on every other cell.
pub(super) fn town(n: usize) -> String {
    let side = side_for(n);
    let mut s = format!("[ground]\nsize = [{side}, {side}]\n");
    for i in 0..n {
        let (x, y) = (2 * (i % (side / 2)), 2 * (i / (side / 2)));
        let _ = write!(s, "\n[[entity]]\npos = [{x}, {y}]\nwander = {{ step_frames = 1 }}\n");
    }
    s
}

/// Named plates, each with a wanderer beside it and a [[connect]] of its own.
pub(super) fn wired(n: usize) -> String {
    let pairs = n / 2;
    let side = side_for(pairs);
    let mut s =
        format!("[ground]\nsize = [{side}, {side}]\n\n[[entity]]\nname = \"hud\"\nprops = {{ on = 0, off = 0 }}\n");
    for i in 0..pairs {
        let (x, y) = (2 * (i % (side / 2)), 2 * (i / (side / 2)));
        let _ = write!(
            s,
            "\n[[entity]]\nname = \"p_{i}\"\nprefab = \"plate\"\npos = [{x}, {y}]\n\n[[entity]]\npos = [{}, {y}]\nwander = {{ step_frames = 1 }}\n",
            x + 1
        );
    }
    s.push_str("\n[[connect]]\nfrom_prefab = \"plate\"\nsignal = \"released\"\nto = \"hud\"\naction = \"add\"\nprop = \"off\"\n");
    for i in 0..pairs {
        let _ = write!(
            s,
            "\n[[connect]]\nfrom = \"p_{i}\"\nsignal = \"pressed\"\nto = \"hud\"\naction = \"add\"\nprop = \"on\"\n"
        );
    }
    s
}

/// Named entities that refer to each other: every [[connect]] names a
/// source, a target, a payer and a condition by name.
pub(super) fn linked(n: usize) -> String {
    let side = side_for(n);
    let mut s = format!("[ground]\nsize = [{side}, {side}]\n");
    for i in 0..n {
        let (x, y) = (2 * (i % (side / 2)), 2 * (i / (side / 2)));
        let _ = write!(
            s,
            "\n[[entity]]\nname = \"a_{i}\"\npos = [{x}, {y}]\ntile = {{}}\nprops = {{ n = 0, coins = 5 }}\nlabel = {{ text = \"{{n}}\" }}\n"
        );
    }
    for i in 0..n {
        let (to, cond) = ((i + 1) % n, (i + 2) % n);
        let _ = write!(
            s,
            "\n[[connect]]\nfrom = \"a_{i}\"\nsignal = \"tapped\"\nactions = [{{ action = \"add\", to = \"a_{to}\", prop = \"n\" }}, {{ action = \"spawn\", prefab = \"hut\", cost = {{ entity = \"a_{i}\", prop = \"coins\", amount = 1 }} }}]\nwhen = [{{ entity = \"a_{cond}\", prop = \"n\", at_least = 0 }}]\n"
        );
    }
    s
}

/// A playtest that names `n` entities of [`linked`].
pub(super) fn linked_test(n: usize) -> String {
    let mut s = "[test]\nframes = 10\n".to_string();
    for i in 0..n {
        let _ = write!(s, "\n[[expect]]\nentity = \"a_{i}\"\nprops = {{ n = 0 }}\n");
    }
    s
}

/// `n` trees, a job that counts them and spawns on the ground with a cost.
pub(super) fn build(n: usize) -> String {
    let side = side_for(n);
    let mut s = format!(
        "[ground]\nsize = [{side}, {side}]\n\n[[entity]]\nname = \"bank\"\nprops = {{ coins = 1000000000, tries = 0 }}\n\n[[entity]]\nname = \"job\"\ncounts = {{ huts = \"hut\", trees = \"tree\" }}\n"
    );
    for i in 0..n {
        let (x, y) = (2 * (i % (side / 2)), 2 * (i / (side / 2)));
        let _ = write!(s, "\n[[entity]]\nprefab = \"tree\"\npos = [{x}, {y}]\n");
    }
    s.push_str("\n[[connect]]\nfrom = \"ground\"\nsignal = \"tapped\"\naction = \"spawn\"\nprefab = \"hut\"\ncost = { entity = \"bank\", prop = \"coins\", amount = 1 }\n\n[[connect]]\nfrom = \"ground\"\nsignal = \"refused\"\nto = \"bank\"\naction = \"add\"\nprop = \"tries\"\n");
    s
}

/// Every actor starts in a wall, and every [[connect]] names an entity that
/// does not exist: the slow paths of errors and warnings.
pub(super) fn crowded(n: usize) -> String {
    let side = side_for(n);
    let mut s = format!("[ground]\nsize = [{side}, {side}]\n");
    for i in 0..n {
        let (x, y) = (2 * (i % (side / 2)), 2 * (i / (side / 2)));
        let _ = write!(
            s,
            "\n[[entity]]\nname = \"w_{i}\"\nprefab = \"wall\"\npos = [{x}, {y}]\n\n[[entity]]\npos = [{x}, {y}]\nwander = {{}}\nsolid = true\n"
        );
    }
    for i in 0..n {
        let _ =
            write!(s, "\n[[connect]]\nfrom = \"w_{i}\"\nsignal = \"tapped\"\nto = \"x_{i}\"\naction = \"disable\"\n");
    }
    s
}

pub(super) fn generated() -> Vec<Case> {
    let n = 1000;
    vec![
        case("generated/town-1000", bare_scene(&town(n))),
        case(
            "generated/wired-1000",
            bare(&[
                ("rwgpu.toml", PROJECT),
                ("scenes/main.toml", &wired(n)),
                ("prefabs/plate.toml", "tile = {}\ntrigger = {}\n"),
            ]),
        ),
        case(
            "generated/linked-1000",
            bare(&[
                ("rwgpu.toml", PROJECT),
                ("scenes/main.toml", &linked(n)),
                ("prefabs/hut.toml", HUT),
                ("tests/t.toml", &linked_test(n)),
            ]),
        ),
        case(
            "generated/build-1000",
            bare(&[
                ("rwgpu.toml", PROJECT),
                ("scenes/main.toml", &build(n)),
                ("prefabs/tree.toml", "sprite = {}\nsolid = true\n"),
                ("prefabs/hut.toml", "block = {}\nsolid = true\n"),
            ]),
        ),
        case(
            "generated/crowded-300",
            bare(&[("rwgpu.toml", PROJECT), ("scenes/main.toml", &crowded(300)), ("prefabs/wall.toml", WALL)]),
        ),
        case("generated/missing-40", missing_world(40)),
        case("generated/places-40", places_world(40)),
    ]
}

/// `cargo xtask load-bench missing` at `n`: prefabs of 16 rules of 16
/// `touching` names, each spawned, and a `missing` condition for each.
fn missing_world(n: usize) -> Vfs {
    let mut vfs = bare(&[("rwgpu.toml", PROJECT)]);
    let mut s = "[ground]\nsize = [8, 8]\n\n[[entity]]\nname = \"hud\"\nprops = { n = 0 }\n".to_string();
    for i in 0..n {
        let mut p = String::from("tile = {}\n");
        for rule in 0..16 {
            let names: Vec<String> = (0..16).map(|k| format!("\"p{}\"", (i + 1 + rule * 16 + k) % n)).collect();
            let _ = write!(p, "\n[[place]]\ntouching = [{}]\n", names.join(", "));
        }
        vfs.insert(format!("prefabs/p{i}.toml"), p);
        let _ =
            write!(s, "\n[[connect]]\nfrom = \"ground\"\nsignal = \"tapped\"\naction = \"spawn\"\nprefab = \"p{i}\"\n");
        let _ = write!(
            s,
            "\n[[connect]]\nfrom = \"ground\"\nsignal = \"refused\"\nto = \"hud\"\naction = \"add\"\nprop = \"n\"\nwhen = [{{ reason = \"touching\", missing = \"p{i}\" }}]\n"
        );
    }
    vfs.insert("scenes/main.toml", s);
    vfs
}

/// `cargo xtask load-bench places` at `n`: a map of 255 terrains, one prefab
/// of 16 rules of 16 `on` and `touching` names, spawned `n` times.
fn places_world(n: usize) -> Vfs {
    let chars: Vec<char> = (0..255u32).filter_map(|i| char::from_u32(0x4e00 + i)).collect();
    let mut s = format!("[ground]\nmap = [\"{}\"]\n", chars.iter().collect::<String>());
    for (i, c) in chars.iter().enumerate() {
        let _ = write!(s, "\n[[terrain]]\nchar = \"{c}\"\nname = \"t{i}\"\n");
    }
    let last: Vec<String> = (239..255).map(|i| format!("\"t{i}\"")).collect();
    let mut prefab = String::from("tile = {}\n");
    for _ in 0..16 {
        let _ = write!(prefab, "\n[[place]]\non = [{0}]\ntouching = [{0}]\n", last.join(", "));
    }
    for _ in 0..n {
        s.push_str("\n[[connect]]\nfrom = \"ground\"\nsignal = \"tapped\"\naction = \"spawn\"\nprefab = \"big\"\n");
    }
    bare(&[("rwgpu.toml", PROJECT), ("scenes/main.toml", &s), ("prefabs/big.toml", &prefab)])
}

/// Past the cap on "did you mean" hints in a file (`limits::HINTS_PER_FILE`,
/// ADR 0028): made to pass it.
pub(super) fn hint_cases() -> Vec<Case> {
    let most = rwgpuengine_core::limits::HINTS_PER_FILE.get();
    let crowded_with = |n: usize, extra: &str| format!("{}{extra}", crowded(n));
    // An unknown key, an unknown `when` entity and an unknown prop after the cap:
    // keys are hinted from the schema and do not count; names do.
    let after = "\n[[entity]]\nname = \"sign\"\nlabel = { text = \"{coins}\" }\nfrom = 1\n\n[[connect]]\nfrom = \"w_0\"\nsignal = \"tapped\"\nto = \"w_1\"\naction = \"enable\"\nwhen = [{ entity = \"w_2x\", enabled = true }]\n";
    let expects: String =
        (0..most + 1).map(|i| format!("[[expect]]\nentity = \"w_{i}x\"\nenabled = true\n\n")).collect();
    let named: String = (0..10).map(|i| format!("[[entity]]\nname = \"w_{i}\"\npos = [{i}, 0]\n\n")).collect();
    let mut two = bare(&[("rwgpu.toml", PROJECT), ("prefabs/wall.toml", WALL)]);
    two.insert("scenes/main.toml", crowded(most));
    two.insert("scenes/other.toml", crowded(most));
    vec![
        case(
            "hints/one-past",
            bare(&[("rwgpu.toml", PROJECT), ("scenes/main.toml", &crowded(most + 1)), ("prefabs/wall.toml", WALL)]),
        ),
        case(
            "hints/after-the-cap",
            bare(&[
                ("rwgpu.toml", PROJECT),
                ("scenes/main.toml", &crowded_with(most, after)),
                ("prefabs/wall.toml", WALL),
            ]),
        ),
        case("hints/each-file-its-own", two),
        case(
            "hints/playtest",
            bare(&[("rwgpu.toml", PROJECT), ("scenes/main.toml", &named), ("tests/t.toml", &expects)]),
        ),
    ]
}
