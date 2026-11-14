# ADR-0005 — Block geometry system (Phase 4 corrective milestone)

**Date:** 2026-11-14
**Status:** ACCEPTED (128 workspace tests green; lavapipe goldens; AVD 4/4 harness)
Builds on ADR-0002 (Android runtime), ADR-0003 (rendering foundation), ADR-0004 (world rendering).

## 1. What the Bedrock Samples actually provide (inspection result)

`bedrock-samples-main/behavior_pack/shapes/` contains **218 files** in the
`minecraft:voxel_shape` format:

```json
{ "format_version": "1.21.110",
  "minecraft:voxel_shape": {
    "description": { "identifier": "minecraft:wall_north_low" },
    "shape": { "boxes": [ { "min": [5,0,0], "max": [11,14,11] } ] } } }
```

Format facts (verified 2026-11-14):
- Boxes are axis-aligned, in **1/16 voxel units** relative to the cell.
- Multiple boxes per shape are allowed (the wall files repeat the post and arm
  boxes with overlapping volumes — the engine does its own internal culling).
- Shape inventory: **165 wall** variants (post/arms/height combinations),
  11 generic `box_16xNx16`, 7 `composter_level_*`, 7 `cake_bites_*`, 4 `shelf_*`,
  4 `piglin_wall_head_*`, 4 `bell_attachment_*`, 3 `big_dripleaf_*`, 2 `fence*`,
  plus single-purpose shapes (`anvil`, `cactus`, `chest_type_single`, `fence_gate*`,
  `grindstone`, `heavy_core`, `lectern`, `slab_type_top`, `wall_head_facing_*`).
- **The samples ship NO stair shapes and no plant/bush shape.** Stair geometry is
  baked into the vanilla engine; the only plant-ish archetype evidence is
  `block_archetype.bush_block` / `wall_foliage_block` in the 98 behaviour-pack
  override blocks, which carry no geometry either.
- The canonical vanilla **block state schemas** *are* in the samples
  (`metadata/vanilladata_modules/mojang-blocks.json` → `data_items[].properties`):
  slabs `minecraft:vertical_half` ∈ {bottom, top}; stairs `minecraft:corner`
  ∈ {none, inner_left, inner_right, outer_left, outer_right} + `upside_down_bit` +
  `weirdo_direction` ∈ {0,1,2,3}; walls `wall_connection_type_{n,s,e,w}` ∈
  {none, short, tall} + `wall_post_bit`; fences `minecraft:connection_{n,s,e,w}`
  (bool); fence gates `minecraft:cardinal_direction`, `open_bit`, `in_wall_bit`.

## 2. Evidence classes for the geometry we implement

| Archetype | Geometry source | Evidence class |
|---|---|---|
| Slab (top/bottom) | `minecraft:slab_type_top` box (0,8,0)-(16,16,16), bottom mirrored | **VERIFIED_OFFICIAL** (sample shape file) |
| Wall post | `minecraft:wall_up` box (4,0,4)-(12,16,12) | **VERIFIED_OFFICIAL** |
| Wall arm (per side) | `minecraft:wall_{north,south,east,west}_low|tall` boxes | **VERIFIED_OFFICIAL** |
| Fence post | `minecraft:fence` box (6,0,6)-(10,16,10) | **VERIFIED_OFFICIAL** |
| Fence rail | derived (4/16 thick, y 6..10) | **INFERRED** (no sample rail shape) |
| Stair (all variants) | standard voxel stair model (base half + step) | **INFERRED** (no sample stair shapes) |
| Plant cross | two diagonal quads | **INFERRED** (no sample plant shape) |
| Fence gate | two posts + bar | **INFERRED** |

INFERRED geometry is documented in code (`crates/bread-render/src/shape.rs`) and must be
validated against a live reference before any parity claim.

## 3. Connection state is derived, not stored

The samples' 165 wall variants are the *baked* result of a state machine we do not
implement (Bedrock stores `wall_connection_type_*` + `wall_post_bit` per block state).
BREAD instead **derives** connections from the neighbourhood at mesh time:
- a wall/fence/gate neighbour or a fully occluding cube ⇒ connection;
- the arm is *tall* (full height) when the neighbour is a solid cube, else
  14/16 tall (matching the samples' `low`/`tall` distinction);
- a wall drops its post when it continues in a straight line (two opposite,
  equal-height arms) — the samples' `_up` variants encode exactly this.

Fences connect to walls, fences, gates and solid cubes; rails are 4/16 thick.

## 4. Geometry pipeline

```
BlockTable entry (geometry string)
   → GeometrySpec (cube | box | slab | stair | wall | fence | fence_gate | cross)
   → shape::  box sets in 1/16 units (per archetype)
   → cell_geometry(): absolute world-unit boxes + plant crosses
   → face culling against neighbour geometry (exact coverage test)
   → Mesh (opaque | cutout split)
```

- `bread-resources::block_table` parses the geometry vocabulary
  (`"slab_top"`, `"stair_north_inner_left"`, `"wall"`, `"fence"`, `"cross"`, …).
  Unknown strings are **errors**, never silent fallbacks.
- `bread-render::shape` owns the box constants and their evidence comments.
- `bread-render::mesh` owns emission: per-face UVs, same-block containment
  culling, and the neighbour coverage test.

## 5. Face culling with partial geometry (correctness)

A face is hidden only when a neighbour box **fully covers** it: the face plane must
lie within the neighbour's span on the normal axis *and* the face's tangent span
must be inside the neighbour's tangent span. Consequences (all unit-tested):
- a bottom slab under a cube hides the cube's bottom face, but a cube under a
  slab does **not** hide the slab's top face (the slab's top is interior);
- a half slab next to a cube does **not** hide the cube's side face (only half
  the area is covered);
- walls, fences, plants and glass never hide neighbours' faces;
- faces inside the same block (e.g. a stair's step against its base) are culled
  by containment.

## 6. Coverage — what is NOT implemented (honest list)

| Family | Status |
|---|---|
| Cubes, custom boxes | implemented |
| Slabs (top/bottom) | implemented |
| Stairs (4 directions, upright/upside-down, inner/outer corners) | implemented, INFERRED geometry |
| Walls (post + 4 arms, connection-derived) | implemented; state table not reproduced |
| Fences (post + rails) | implemented, INFERRED rails |
| Fence gates (closed/open) | implemented, INFERRED geometry |
| Plants / cross shapes | implemented (single cross), INFERRED |
| Doors, trapdoors, panes, glass panes, lanterns, bookshelves, beds, chests, signs, banners, candles, carpets, chains, grates, rods, scaffolding, slabs-of-variants, dripstone, amethyst, copper oxidation stages, coral, kelp, seagrass, frosted ice, snow layers, scaffolding, … | **not implemented** — rendered as full cubes (documented, not silent) |
| PBR material variants (MER textures), animated/flipbook frames in world blocks | not implemented (Phase 5+) |
| Biome/grass colormap tinting | not implemented (Phase 5+) |

Vanilla blocks in the samples that carry an archetype but no implemented geometry
(stairs/slabs/walls/fences of wool/concrete, 32 + 96 + 14 + 12 blocks respectively)
are rendered as full cubes today. This is a **known visual gap**, listed in
`docs/audit/asset-inventory.md` §6.

## 7. Tests

- `bread-render::shape` unit tests pin every constant against the sample
  evidence (post box, arm reach/height, slab halves, fence post) and the
  connection rules (straight run drops the post, arms meet exactly).
- `bread-render::chunk` tests cover each archetype's mesh output (face counts,
  heights, arms reaching the neighbouring cell edge), partial-geometry culling,
  plant crosses in the cutout mesh, and that plants/walls never cull neighbours.
- `bread-render::mesh` tests cover containment culling, partial coverage, and
  boundary detection.
- Golden images: `world_320x180.png` (island with slabs/stairs/wall/fence/plant)
  and `shapes_320x180.png` (one of every archetype side by side).
- `bread-world::fixture_world` pins the shared fixture world layout.
