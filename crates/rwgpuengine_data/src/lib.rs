//! `rwgpuengine_data` — text files are the source of truth.
//!
//! Scenes, prefabs, playtests and the project file are TOML with a published
//! schema. This crate turns text into typed definitions, or into diagnostics
//! with stable codes, file, line and fix hints, without running anything.
//!
//! - [`node`]: span-preserving document tree (TOML parsed by `toml_edit`).
//! - [`schema`]: the format registry: validation, defaults, JSON Schema, docs.
//! - [`defs`]: typed definitions the simulation is built from.
//! - [`shapes`]: a model's shape list counted out into solids (ADR 0036).
//! - [`load`]: the virtual file set, loaders and `check_project`.
//! - [`template`]: a template's file (ADR 0033), read by `rwgpu` and the gate.

pub mod defs;
#[cfg(any(feature = "district", feature = "city"))]
pub mod district;
pub mod load;
pub mod node;
pub mod save;
pub mod schema;
pub mod shapes;
pub mod template;

pub use defs::*;
pub use load::{CheckReport, PROJECT_FILE, SceneLoader, Vfs, check_project, in_template, load_playtest, load_project};

#[cfg(test)]
mod corpus;
#[cfg(test)]
mod tests;
