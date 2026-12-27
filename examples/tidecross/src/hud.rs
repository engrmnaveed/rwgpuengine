//! The board reads the same accounting properties the playtests inspect.
use super::{GRAIN, PRICE, QUOTA, TIMBER, TURNS};
use rwgpuengine::{EntityId, Step};

fn caption(step: &mut Step, name: &str, text: String) {
    if let Some(id) = step.find(name) {
        step.set(id, "caption", text);
    }
}

pub(super) fn refresh(step: &mut Step, ledger: EntityId) {
    if step.find("masthead").is_none() {
        return;
    }
    let value = |key| step.int(ledger, key).unwrap_or_default();
    let (grain, timber, turn, cash) = (value("grain"), value("timber"), value("turn"), value("credits"));
    let moving = value("moving") > 0;
    let done = step.flag(ledger, "done") == Some(true);
    let won = step.flag(ledger, "won") == Some(true);
    let old = step.flag(ledger, "old") == Some(true);
    for (cargo, delivered) in [("grain", grain), ("timber", timber)] {
        caption(step, cargo, format!("{delivered} / {QUOTA}"));
        for n in 1..=QUOTA {
            if let Some(id) = step.find(&format!("{cargo}_{n}"))
                && step.enabled(id) != (n <= delivered)
            {
                step.enable(id, n <= delivered);
            }
        }
    }
    caption(step, "funds", format!("{cash}"));
    caption(step, "wave", format!("{turn:02} / {TURNS}"));
    let status = if done {
        "FINISHED"
    } else if !old {
        "LIFTED"
    } else if !super::old_bridge_open(turn + 1) {
        "LAST CALL"
    } else {
        "OPEN"
    };
    caption(step, "tide", status.into());
    for (button, cargo) in [("send_grain", GRAIN), ("send_timber", TIMBER)] {
        let wait = step.int(ledger, cargo.queue).unwrap_or_default();
        let sent = step.find(cargo.truck).and_then(|id| step.int(id, "bridge")).unwrap_or(0) > 0;
        let action = if done {
            "total"
        } else if moving && sent {
            "en route"
        } else if moving {
            "waiting"
        } else {
            "first"
        };
        let line = if done {
            let delivered = step.int(ledger, cargo.delivered).unwrap_or_default();
            format!("{delivered} delivered")
        } else {
            format!("+{}   Queue {}", cargo.pay, wait - i64::from(sent))
        };
        caption(step, button, format!("{} {action}\n{line}", cargo.name));
    }
    for (button, key, title) in [("build_north", "north", "North bridge"), ("build_south", "south", "South bridge")] {
        let cost = if step.flag(ledger, key) == Some(true) {
            "OPEN".into()
        } else if done {
            "CLOSED".into()
        } else if moving {
            format!("Cost {PRICE}")
        } else if cash < PRICE {
            format!("Need {} more", PRICE - cash)
        } else {
            format!("Build for {PRICE}")
        };
        caption(step, button, format!("{title}\n{cost}"));
    }
    if done {
        let outcome = if won { "CONTRACTS FILLED" } else { "CONTRACTS MISSED" };
        caption(step, "result", outcome.into());
        caption(step, "summary", format!("{grain} grain   /   {timber} timber   /   {cash} credits"));
    }
    for name in ["shade", "card", "stripe", "result", "summary", "again"] {
        if let Some(id) = step.find(name)
            && step.enabled(id) != done
        {
            step.enable(id, done);
        }
    }
}
