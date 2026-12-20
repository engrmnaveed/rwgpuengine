//! A car driven by keys (ADR 0038, piece E7.4): the yard's game code. The car
//! and the people are bodies: the physics moves them on the ground plane and
//! stops them at walls, bollards, the ground's edge and each other. This code
//! only says what their drivers want.
//!
//! **drive** (after input): the car named `car` answers the arrow keys. Up
//! is the throttle, down the brake (and, once stopped, reverse), right and
//! left the steering (right turns it clockwise as the iso view shows it,
//! toward +y).
//!
//! **pace** (after input): every `person` walks along x at its prop `speed`
//! (metres a second), toward `to` while its prop `going` is 1 and toward
//! `from` while it is -1, and turns back at either end. What stops it on the
//! way (the car, a bollard) stops it there until it is free again.

use rwgpuengine::{Action, ActionSet, Game, Phase, Step, System};

#[cfg(test)]
mod tests;

/// The yard's game code.
pub fn game() -> Game {
    Game::new("car-yard").with_version(env!("CARGO_PKG_VERSION")).system(Drive).system(Pace)
}

rwgpuengine::web_module!(game);

/// -1, 0 or 1: `plus` held, neither or both, `minus` held.
fn axis(down: ActionSet, plus: Action, minus: Action) -> f64 {
    f64::from(i8::from(down.contains(plus)) - i8::from(down.contains(minus)))
}

/// The arrow keys drive the car.
pub struct Drive;

impl System for Drive {
    const NAME: &'static str = "drive";
    const RUNS: Phase = Phase::AfterInput;

    fn step(&self, world: &mut Step) {
        let Some(car) = world.find("car") else { return };
        let down = world.input().down;
        let (throttle, steering) = (axis(down, Action::Up, Action::Down), axis(down, Action::Right, Action::Left));
        world.drive(car, throttle, steering);
    }
}

/// People pace from one end of their path to the other.
pub struct Pace;

impl System for Pace {
    const NAME: &'static str = "pace";
    const RUNS: Phase = Phase::AfterInput;

    fn step(&self, world: &mut Step) {
        for person in world.with("person") {
            let x = world.at(person)[0];
            let (from, to) = (world.number(person, "from").unwrap_or(x), world.number(person, "to").unwrap_or(x));
            let speed = world.number(person, "speed").unwrap_or(1.0);
            let mut going = world.int(person, "going").unwrap_or(1);
            if going > 0 && x >= to {
                going = -1;
            } else if going < 0 && x <= from {
                going = 1;
            }
            if world.int(person, "going") != Some(going) {
                world.set(person, "going", going);
            }
            world.walk(person, [going as f64 * speed, 0.0]);
        }
    }
}
