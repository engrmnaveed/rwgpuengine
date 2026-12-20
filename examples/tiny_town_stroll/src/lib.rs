//! A walker crossing Tiny Town off the grid (ADR 0035, piece E7.1): Tiny
//! Town's island and town (copied from `examples/tiny_town`, which has no
//! code) and the game code that walks a free thing across it.
//!
//! **stroll** (after movement): every free `walker` walks toward its next
//! `stop` (the stop whose prop `order` equals the walker's `next`), `speed`
//! metres a step along the straight line, facing where it goes. On the stop
//! it says `arrives` and goes on to the next, after the last to stop 1 again.
//! It asks the cell index who is within [`PASS_DISTANCE`] of it, and says
//! `passes` once for each building, tree or boulder that comes that near.
//!
//! Everything it knows is in props: a walker's `speed`, `next` (the order of
//! the stop it walks to), `stops` (how many there are) and `passed` (the id of
//! the last thing it passed, -1 for none). Its place and heading are its own
//! (`at`, `heading`): metres and degrees, `f64`, exact operations only.

use rwgpuengine::math::atan2_deg;
use rwgpuengine::{EntityId, Game, Phase, Step, System};

#[cfg(test)]
mod tests;

/// How near a thing must come for the walker to say it passes it, in metres.
pub const PASS_DISTANCE: f64 = 0.6;

/// What the walker says it passes.
pub const LANDMARKS: [&str; 4] = ["house", "tree", "well", "boulder"];

/// The stroll's game code.
pub fn game() -> Game {
    Game::new("tiny-town-stroll").with_version(env!("CARGO_PKG_VERSION")).system(Stroll)
}

rwgpuengine::web_module!(game);

/// The stop of this `order`.
fn stop(world: &Step, order: i64) -> Option<EntityId> {
    world.with("stop").into_iter().find(|s| world.int(*s, "order") == Some(order))
}

/// A walker walks from stop to stop, off the grid.
pub struct Stroll;

impl System for Stroll {
    const NAME: &'static str = "stroll";
    const RUNS: Phase = Phase::AfterMovement;

    fn step(&self, world: &mut Step) {
        for walker in world.with("walker") {
            if !world.is_free(walker) {
                continue;
            }
            let next = world.int(walker, "next").unwrap_or(1);
            let Some(target) = stop(world, next) else { continue };
            let (here, there) = (world.at(walker), world.at(target));
            let speed = world.number(walker, "speed").unwrap_or(0.0);
            let (dx, dy) = (there[0] - here[0], there[1] - here[1]);
            let left = (dx * dx + dy * dy).sqrt();
            if left <= speed {
                world.put_at(walker, there);
                let stops = world.int(walker, "stops").unwrap_or(1).max(1);
                world.set(walker, "next", next % stops + 1);
                world.say_with(walker, Some(target), "arrives", move |_| format!("at stop {next}"));
            } else {
                world.face(walker, atan2_deg(dy, dx));
                world.put_at(walker, [here[0] + dx * (speed / left), here[1] + dy * (speed / left)]);
            }
            self.pass(world, walker);
        }
    }
}

impl Stroll {
    /// Say `passes` for a landmark within [`PASS_DISTANCE`] (the first in id
    /// order, as `near` answers), once while it stays the one in reach.
    fn pass(&self, world: &mut Step, walker: EntityId) {
        let at = world.at(walker);
        let Some(near) = world.near(at, PASS_DISTANCE) else { return };
        let landmark =
            near.into_iter().find(|id| world.entity(*id).prefab.as_deref().is_some_and(|p| LANDMARKS.contains(&p)));
        let passed = world.int(walker, "passed").unwrap_or(-1);
        match landmark {
            Some(id) if i64::from(id) != passed => {
                world.set(walker, "passed", i64::from(id));
                world.say_with(walker, Some(id), "passes", |w| w.get(id).map_or_else(String::new, |e| e.describe()));
            }
            _ => {}
        }
    }
}
