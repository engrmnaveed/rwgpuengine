# 0051. City blocks and distant buildings

Accepted for E8.7 under [Q40](../open-questions.md#decided) on 2026-12-20.
The [city study](../proposals/city-builder.md) measured over a gigabyte of GPU memory
for an overview using only the district's three levels of detail.

## Decision

The city paints its [lots](0050-zones-growth-and-park-coverage.md) on a grid of
8 m cells. The renderer groups them by the block of 8 by 8 cells containing their
lowest corner. It uses the distance in metres from the camera eye, including height,
to the ground footprint of the block. The three thresholds come from the template.
A building staying put can change detail as the camera rises above it.

- For the three closer bands, [the district builder](0039-districts-from-text-and-streaming.md)
  supplies the solids. The lot's road sets its front. Homes use row houses, shops use
  storefronts, and works use the larger glazed buildings with a chimney. Game-owned
  parks have no second building on top. The renderer converts metres back into cells.
- At most 64 occupied blocks receive detailed meshes per frame. The closest come
  first, with ties broken by block coordinates. A changed block gets a new chunk id
  from the positions, facings, uses and levels of its buildings, the band and the
  scale. Unchanged blocks reuse their CPU meshes and GPU buffers. The same ceiling
  bounds uploads even on the first frame or after a camera jump.
- All remaining visible buildings appear immediately as instanced boxes with flat
  roofs, using the district rule's wall and roof colours. They have no lamps and
  cast no sun shadows. The CPU reference excludes them from its caster list, and
  the GPU submits the corresponding runs of ordinary boxes to its sun pass.
  The band selection and scene content depend only on the current world and view,
  so a cold render and a warm render agree.
- A uniform city ground with the look can use one flat rectangle. Picking still
  draws every cell separately. A detailed building carries the cell of its own lot
  through the chunk's face group. This lets a tap identify a building separately
  from the road and the other sites on its block.

## Measurements

`cargo xtask gpu --fast -- --city-bench` on Apple M5 Pro, Metal, 1920 by 1080.
The 8.1 km map has 181,873 buildings. The benchmark checks that all four corners
are visible and that each building has a box. Its 60 degree view pulls farther
back than the 1 km game's camera to fit the entire map.

| view | median of 60 GPU frames | GPU memory |
|---|---|---|
| whole map | 4.945 ms | 164,763,300 bytes |
| Larkmoor street | 3.782 ms | 172,001,876 bytes |
| Larkmoor noon | 3.604 ms | 156,448,164 bytes |
| Larkmoor lamplight | 3.629 ms | 156,820,644 bytes |

The whole-map cold list took 5.60 ms. Its first GPU draw took 189.70 ms, including
initialization. With a caster per distant building the median had been 16.76 ms.
`cargo xtask gpu --fast -- --scene city` held all six scenes to the existing look
tolerance, with at most two pixels of structure different, both on edges.
The cache tests compare the faces on cold and warm draws, raise one building on
a two-block street and check that only its own block is rebuilt.
