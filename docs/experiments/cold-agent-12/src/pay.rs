//! The money: what a job pays and what a crash costs. Starting values, tuned
//! so that a careful night earns something and a reckless one barely breaks
//! even (`tests/shift_careful.toml`, `tests/shift_reckless.toml`).

/// Coins the courier starts the night with.
pub const START_COINS: i64 = 40;

/// Steps for which a job's pay falls by one coin: ten minutes of the day
/// (an hour is a minute of steps at 60 a second, so a minute is 60 steps).
pub const PAY_DECAY_STEPS: u64 = 600;

/// A crash slower than this (metres a second) is a bump and costs nothing.
pub const BUMP_SPEED: f64 = 1.5;

/// Steps both cars stand still after a crash.
pub const CRASH_STOP_STEPS: u64 = 90;

/// Steps after that in which a bump is part of the same crash (not paid again).
pub const CRASH_GRACE_STEPS: i64 = 60;

/// What a job pays at first, from the metres along the streets it spans
/// (the courier to the pickup, then the pickup to the drop).
pub fn base_pay(metres: f64) -> i64 {
    8 + (metres / 40.0) as i64
}

/// The least a job pays, however late.
pub fn floor_pay(metres: f64) -> i64 {
    4 + (metres / 160.0) as i64
}

/// What a job pays `elapsed` steps after it was offered: a coin less every
/// ten minutes of the day, never below its floor.
pub fn pay_now(base: i64, floor: i64, elapsed: u64) -> i64 {
    (base - (elapsed / PAY_DECAY_STEPS) as i64).max(floor)
}

/// What the repair of a crash at `speed` metres a second costs: nothing for
/// a bump, then a coin and one more for every 4 m/s.
pub fn repair_cost(speed: f64) -> i64 {
    if speed < BUMP_SPEED { 0 } else { 1 + (speed / 4.0) as i64 }
}
