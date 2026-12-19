//! `rwgpuengine_render` — the render list and the CPU reference renderer.
//!
//! world → [`list::build`] → [`RenderList`] → [`reference::project`] →
//! [`Projected`] → [`reference::render`] → pixels and owners →
//! [`report::build_report`] / [`image::encode_png`].
//!
//! The render list is what every renderer reads: a camera, a light, solid
//! instances (boxes, flat rectangles, and the models `[[shape]]` lists are
//! baked into, [`model`]), cards and a 2D layer. The reference renderer here draws it on
//! the CPU, with no GPU and no window, to identical bytes on every platform;
//! picking ([`pick`]) and the frame report read the same projection, so what
//! is shown, what is reported and what a tap hits cannot disagree.
//!
//! Players that only show the picture use a [`Painter`]: the same pixels
//! without owners, statistics or a report.

pub mod camera;
pub mod chunk;
#[cfg(feature = "city")]
pub mod city_mobility;
#[cfg(any(feature = "district", feature = "city"))]
pub mod district;
pub mod draw;
pub mod font;
pub mod image;
pub mod list;
#[cfg(feature = "look")]
pub mod look;
pub mod model;
pub mod paint;
pub mod pick;
pub mod reference;
pub mod report;
#[cfg(feature = "look")]
pub mod skin;
pub mod view;

pub use camera::{Camera, CardPlace, FacePlanes, Projector};
pub use chunk::{ChunkFace, ChunkId, ChunkLamp, ChunkMesh, ChunkRef};
#[cfg(any(feature = "district", feature = "city"))]
pub use district::{DistrictStream, StreamStats};
pub use draw::{DrawItem, Part, Rect, Shape};
pub use list::{Card, CardBody, Instance, Light, Look, Mesh, RenderList};
pub use model::{Baked, Model, bake};
pub use reference::{Coverage, Frame, Item, ItemStats, Painter, Projected, project, render};
pub use report::{EntityReport, FrameReport, build_report};
pub use rwgpuengine_data::LookCurve;
pub use view::{LookClock, View};

#[cfg(test)]
mod tests;
