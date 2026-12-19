//! Streaming world chunks: baked flat faces and lights for one block or road
//! segment of a district (ADR 0039).
//!
//! Both renderers draw [`RenderList::chunks`](crate::RenderList::chunks) from
//! the exact same [`ChunkMesh`] data: the CPU reference projects its faces in
//! [`crate::reference`], and the GPU renderer uploads each unseen [`ChunkId`]
//! once into its own vertex buffer and drops buffers whose id leaves the list.

use std::sync::Arc;

use rwgpuengine_core::color::Rgba;

/// Stable identity of a cached streaming chunk. Two chunks with the same
/// `ChunkId` carry identical geometry and lights.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct ChunkId {
    /// Deterministic hash of the district or the visible building data in one city block.
    pub district: u64,
    /// `0` = block chunk `(bx, by)`, `1` = bent road segment `(seg_idx, 0)`, `2` = city block.
    pub kind: u8,
    pub bx: u32,
    pub by: u32,
    /// Detail band (`0` = Near, `1` = Full, `2` = Bare).
    pub band: u8,
}

/// One convex flat face (3 or 4 corners) inside a [`ChunkMesh`].
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ChunkFace {
    /// Indices into [`ChunkMesh::points`]; `corners[3] == u32::MAX` for a triangle.
    pub corners: [u32; 4],
    /// Outward unit normal.
    pub normal: [f32; 3],
    /// World `z` height for horizontal faces (`normal.z` near ±1), else `None`.
    pub level: Option<f32>,
    /// Depth tie-break rank for level faces (`0` for non-level, `1` base, `2` markings/paths).
    pub rank: u8,
    /// Base color before look lighting.
    pub color: Rgba,
    /// Color shaded under the scene's default light (structure pass / non-look).
    pub shaded: Rgba,
    /// Index into `schema::TEXTURES`.
    pub texture: u8,
    pub glass: bool,
    pub glow: f32,
    /// Owner group within this chunk (ground, road, or building index) so edges
    /// between buildings are distinct owners in the reference frame.
    pub group: u16,
}

impl ChunkFace {
    pub fn len(&self) -> usize {
        if self.corners[3] == u32::MAX { 3 } else { 4 }
    }

    pub fn is_empty(&self) -> bool {
        false
    }
}

/// A street lamp light carried by a chunk, converted into a look lamp when drawn.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ChunkLamp {
    pub pos: [f32; 3],
    pub color: Rgba,
    pub glow: f32,
}

/// One streamed chunk of static world geometry.
#[derive(Clone, Debug)]
pub struct ChunkMesh {
    pub id: ChunkId,
    /// World-space `[min, max]` bounding box.
    pub bounds: [[f32; 3]; 2],
    pub points: Vec<[f32; 3]>,
    pub faces: Vec<ChunkFace>,
    pub lamps: Vec<ChunkLamp>,
    pub casts_shadow: bool,
}

impl ChunkMesh {
    /// Approximate CPU heap bytes held by this chunk.
    pub fn memory_bytes(&self) -> usize {
        self.points.len() * std::mem::size_of::<[f32; 3]>()
            + self.faces.len() * std::mem::size_of::<ChunkFace>()
            + self.lamps.len() * std::mem::size_of::<ChunkLamp>()
    }
}

/// Reference-counted chunk handle stored in [`RenderList`](crate::RenderList).
/// Equality compares by [`ChunkId`] so comparing two render lists is O(chunks).
#[derive(Clone, Debug)]
pub struct ChunkRef(pub Arc<ChunkMesh>);

impl PartialEq for ChunkRef {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0) || self.0.id == other.0.id
    }
}
