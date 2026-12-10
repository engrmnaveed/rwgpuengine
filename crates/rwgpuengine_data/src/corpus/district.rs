//! Districts from text (ADR 0039): `[district]`, `[[zone]]`, `[[point]]`,
//! `[[road]]`, limits (`E0209`), unknown points (`E0213`) and coplanar
//! buildings (`W0210`).

use super::*;

const VALID: &str = r#"
[scene]
name = "quarter"

[look]
hour = 14

[district]
name = "Lantern Quarter"
seed = 7
blocks = [6, 5]
block = [76.8, 57.6]
street = 14.0
pavement = 3.0
streets = ["Quay Road", "Mill Lane"]

[[zone]]
kind = "rowhouses"
from = [0, 0]
to = [5, 4]

[[zone]]
kind = "shops"
from = [1, 1]
to = [4, 2]

[[zone]]
kind = "offices"
from = [2, 2]
to = [3, 3]

[[zone]]
kind = "park"
from = [4, 3]
to = [4, 3]

[[point]]
name = "west"
at = [20, 260]

[[point]]
name = "bend"
at = [240, 300]

[[point]]
name = "east"
at = [520, 250]

[[road]]
name = "Quay Road"
points = ["west", "bend", "east"]
width = 8.0
pavement = 3.0
"#;

const TINY: &str = "[scene]\nname = \"d\"\n\n[district]\nblocks = [2, 2]\n";

const COPLANAR: &str = r##"
[scene]
name = "flush"

[district]
blocks = [2, 2]

[[entity]]
name = "west_hall"
at = [40, 10]
shape = [{ kind = "box", at = [0, 0, 0], size = [0.8, 0.8, 2], color = "#c8b8a4" }]

[[entity]]
name = "east_hall"
at = [40.4, 10]
shape = [{ kind = "box", at = [0, 0, 0], size = [0.8, 0.8, 1.5], color = "#b4a490" }]
"##;

pub(super) fn district_cases() -> Vec<Case> {
    let open = |scene: &str| bare(&[("rwgpu.toml", OPEN_WORLD), ("scenes/main.toml", scene)]);
    vec![
        case("district/valid", open(VALID)),
        case("district/grid-builder", bare(&[("rwgpu.toml", PROJECT), ("scenes/main.toml", TINY)])),
        case(
            "district/orphan-tables",
            open(
                "[scene]\nname = \"d\"\n\n[[zone]]\nkind = \"park\"\nfrom = [0, 0]\nto = [0, 0]\n\n[[point]]\nname = \"a\"\nat = [0, 0]\n\n[[road]]\npoints = [\"a\", \"a\"]\n",
            ),
        ),
        case(
            "district/bad-params",
            open("[scene]\nname = \"d\"\n\n[district]\nblocks = [2, 2]\nstreet = 6\npavement = 3\nrepeat = [3, 2]\n"),
        ),
        case("district/over-limit", open("[scene]\nname = \"big\"\n\n[district]\nblocks = [200, 100]\n")),
        case(
            "district/zone-out-of-range",
            open(&format!("{TINY}\n[[zone]]\nkind = \"offices\"\nfrom = [0, 0]\nto = [2, 1]\n")),
        ),
        case(
            "district/duplicate-point",
            open(&format!(
                "{TINY}\n[[point]]\nname = \"gate\"\nat = [10, 10]\n\n[[point]]\nname = \"gate\"\nat = [20, 20]\n"
            )),
        ),
        case(
            "district/unknown-point",
            open(&format!(
                "{TINY}\n[[point]]\nname = \"west\"\nat = [10, 10]\n\n[[road]]\npoints = [\"west\", \"wset\"]\n"
            )),
        ),
        case(
            "district/unknown-point-and-other",
            open(&format!(
                "{TINY}\n[[zone]]\nkind = \"park\"\nfrom = [0, 0]\nto = [5, 5]\n\n[[point]]\nname = \"west\"\nat = [10, 10]\n\n[[road]]\npoints = [\"west\", \"east\"]\n"
            )),
        ),
        case(
            "district/zero-road",
            open(&format!(
                "{TINY}\n[[point]]\nname = \"a\"\nat = [10, 10]\n\n[[point]]\nname = \"b\"\nat = [10, 10]\n\n[[road]]\npoints = [\"a\", \"b\"]\n"
            )),
        ),
        case("district/coplanar-alone", open(COPLANAR)),
        case("district/coplanar-allowed", open(&format!("{COPLANAR}allow = [\"W0210\"]\n"))),
        case(
            "district/coplanar-with-other",
            open(&format!("{COPLANAR}\n[[entity]]\nname = \"west_hall\"\nat = [80, 80]\n")),
        ),
        case(
            "district/with-ground-and-streets",
            open(
                "[scene]\nname = \"layered\"\n\n[district]\nname = \"Harbour\"\nblocks = [2, 1]\nblock = [20.0, 20.0]\nstreet = 14.0\npavement = 3.0\nstreets = [\"North Wall\", \"Quay Road\", \"West Gate\", \"Mid Lane\", \"East Pier\"]\n\n[ground]\nsize = [80, 60]\n",
            ),
        ),
        case(
            "district/empty-lot",
            open(&format!("{TINY}\n[[lot]]\nname = \"depot\"\nblock = [0, 0]\nindex = 1\nempty = true\n")),
        ),
        case(
            "district/empty-lot-bad",
            open(&format!(
                "{TINY}\n[[lot]]\nname = \"depot\"\nblock = [5, 0]\nindex = 0\n\n[[lot]]\nname = \"far\"\nblock = [0, 0]\nindex = 999\n\n[[lot]]\nname = \"a\"\nblock = [0, 0]\nindex = 1\n\n[[lot]]\nname = \"a\"\nblock = [0, 0]\nindex = 2\n\n[[lot]]\nname = \"b\"\nblock = [0, 0]\nindex = 1\n"
            )),
        ),
    ]
}
