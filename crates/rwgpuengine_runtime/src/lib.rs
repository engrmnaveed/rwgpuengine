//! `rwgpuengine_runtime` — the composition root.
//!
//! Ties data, simulation and rendering together for both front ends (the
//! CLI and the web player): load a [`Session`], step it with scripted and
//! live input, render, inspect, and run playtests. Rust game code plugs in
//! as a [`Game`]: systems at named places of the step (ADR 0034). A player shows a session through a
//! [`Presenter`], which repaints only when the picture changes.

pub mod playtest;
pub mod present;
pub mod record;
pub mod session;

pub use playtest::{PlaytestRun, ShotCapture, run_playtest, run_playtest_with_coverage};
pub use present::Presenter;
pub use record::Recorder;
pub use rwgpuengine_sim::code::{Game, Phase, Step, System};
pub use rwgpuengine_sim::{ConnectionCoverage, SoundItem, SoundList};
pub use session::{InspectOptions, LiveInput, PlaceQuery, Script, Session, SessionConfig};

#[cfg(test)]
mod tests;
