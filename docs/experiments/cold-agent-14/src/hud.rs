use super::*;

fn show(s: &mut Step, name: &str, key: &str, text: String) {
    let id = s.find(name).unwrap();
    s.set(id, key, text);
}

pub fn hint(s: &mut Step, msg: String) {
    show(s, "hint", "msg", msg);
}

pub fn press(s: &mut Step, town: u32, name: &str) {
    let msg = match name {
        "Pause" => {
            let hold = s.flag(town, "hold") != Some(true);
            s.set(town, "hold", hold);
            show(
                s,
                "Pause",
                "state",
                if hold { "Resume" } else { "Pause" }.into(),
            );
            if hold {
                "Time paused. You can still build."
            } else {
                "Time running."
            }
        }
        "Faster" => {
            let speed = match get(s, "speed") {
                1 => 10,
                10 => 60,
                _ => 1,
            };
            s.set(town, "speed", speed as i64);
            return hint(s, format!("Time rate {speed}x. Tap Faster to cycle."));
        }
        "Up" => {
            s.city_zoom(0.25);
            "Overview. Tap Up again to rise."
        }
        "Down" => {
            s.city_zoom(4.0);
            "Street view. Tap Down again to get closer."
        }
        "Road" | "Bulldoze" | "Homes" | "Shops" | "Works" | "Park" => {
            let old = s.text(town, "tool").unwrap().to_owned();
            show(s, &old, "mark", "  ".into());
            show(s, name, "mark", "> ".into());
            show(s, "brand", "tool", name.into());
            s.set(town, "tool", name.to_owned());
            match name {
                "Road" => "Drag a straight road. Each new cell costs 8.",
                "Bulldoze" => "Remove a road for 4 back or clear a building.",
                "Park" => "A park costs 400 and lifts values within 600 m by road.",
                "Works" => "Start here. Works create jobs and send goods to Shops.",
                "Shops" => "Shops need goods to grow. Build Works nearby.",
                _ => "Paint 2 x 2 lots within four cells of a road.",
            }
        }
        _ => return,
    };
    hint(s, msg.into());
}

fn commas(n: i64) -> String {
    let mut out = String::new();
    if n < 0 {
        out.push('-');
    }
    let number = n.unsigned_abs().to_string();
    for (i, ch) in number.chars().enumerate() {
        if i > 0 && (number.len() - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(ch);
    }
    out
}

pub fn update(s: &mut Step, town: u32, now: u64, p: PopulationStats, speed: i64) {
    for (key, n) in [
        ("residents", p.residents),
        ("workers", p.workers),
        ("jobs", p.jobs),
        ("shop_jobs", p.shop_jobs),
        ("works_jobs", p.works_jobs),
        ("at_work", p.at_work),
        ("driving", p.driving),
        ("walking", p.walking),
        ("waiting", p.waiting),
        ("timed", p.timed),
        ("trucks", p.trucks),
        ("deliveries", p.deliveries),
        ("walked", p.walked),
        ("drove", p.drove),
        ("timed_starts", p.timed_starts),
    ] {
        s.set(town, key, i64::from(n));
    }
    s.set(town, "rerouted", s.city_traffic().stats.rerouted as i64);
    s.set(town, "evicted", s.city_traffic().stats.evicted as i64);
    s.set(town, "stranded", s.city_traffic().stats.stranded as i64);
    s.set(town, "drawn", s.city_traffic().driving() as i64);
    let mut upgraded = 0;
    let mut maxed = 0;
    for (z, n) in [Zone::Homes, Zone::Shops, Zone::Works]
        .into_iter()
        .zip(demand(p))
    {
        let i = kind(z);
        let count = (1..=3)
            .map(|level| s.city_lots().count(z, level))
            .sum::<u32>();
        upgraded += s.city_lots().count(z, 2);
        maxed += s.city_lots().count(z, 3);
        s.set(town, PLOTS[i], i64::from(count));
        let bars = (n.div_ceil(2).min(8)) as usize;
        show(
            s,
            ["wantHomes", "wantShops", "wantWorks"][i],
            "meter",
            format!("{}{}", "#".repeat(bars), ".".repeat(8 - bars)),
        );
    }
    s.set(town, "upgraded", i64::from(upgraded));
    s.set(town, "maxed", i64::from(maxed));
    s.set(town, "day", (now / DAY + 1) as i64);
    s.set(
        town,
        "clock",
        format!("{:02}:{:02}", now / 60 % 24, now % 60),
    );
    s.set(town, "cash", commas(get(s, "money")));
    s.set(s.find("Faster").unwrap(), "speed", speed);
    show(s, "census", "people", commas(p.residents.into()));
    show(s, "census", "jobs", commas(p.jobs.into()));
    show(
        s,
        "flow",
        "trips",
        format!("Walk {}   Drive {}", p.walking, p.driving),
    );
    show(
        s,
        "flow",
        "goods",
        format!("Trucks {}   Loads {}", p.trucks, p.deliveries),
    );
    let net = get(s, "net");
    show(
        s,
        "hint",
        "ledger",
        format!(
            "Midnight {net:+}   Roads {}   Parks {}   At work {}",
            get(s, "roads"),
            get(s, "parks"),
            p.at_work
        ),
    );
}
