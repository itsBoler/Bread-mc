# ADR-0004 — World rendering decisions (Phase 4)

**Date:** 2026-11-14
**Status:** ACCEPTED (lavapipe golden + AVD fixture world + 4/4 harness PASS + samples-world host render)
Builds on ADR-0002 (NativeActivity/Fifo/Vulkan/loud-failure) and ADR-0003 (foundation).

## 1. Block/geometry classification — evidence classes, never guessing

BREAD never invents Bedrock block data. Sources, strongest first:

1. **BREAD fixture pack** (`tests/reference/assets/fixtures/block_table.json`) — synthetic
   blocks (`bread:stone/dirt/grass/slab/glass`), full geometry/occlusion/material data.
   The APK demo and golden tests use this. Fixture world = 32×32 island.
2. **Samples-derived heuristics** — `behavior_pack/blocks/*.block.json` (98 files) carry
   `internal_vanilla_data.{material, translucency, block_archetype, block_id}` for archetyped
   blocks (stairs/slabs/walls of wool+concrete etc.). These evidence exists but is unused
   this phase: **all samples blocks render as full cubes with full occlusion.** Documented
   limitation, not a measurement. Archetype-bearing block types (stair, slab, wall, fence,
   plant) are treated as full cubes **until their voxel-shape boxes are implemented** —
   the 218 `.geo.json` voxel shapes in `behavior_pack/shapes/` are the intended source and
   are NOT yet used. They are documented here so the gap is visible.
3. **Unknown blocks** — unlisted blocks resolve to `None` in `BlockArt::resolve` and are
   never rendered (counted). No silent guesses.
4. **Opacity model** — occlusion is `full|none` per block. `full` = cube-covering, suitable
   for face culling. `none` = slabs/foliage/glass/water. Golden tests exercise full-vs-glass.

## 2. Fixture world is the shared reference scene

`bread_world::fixture_world` builds the 32×32 island used identically by the lavapipe
golden, the samples-world host render, and the APK demo:
`y0..=2 stone, y=3 dirt, y=4 grass`; slab staircase at the island center; two magenta
`bread:glass` markers flanking it. Deterministic across runs and platforms. The lavapipe
golden image (`tests/reference/golden/world_320x180.png`) is the pixel baseline; the APK
screenshot shows the identical scene on SwiftShader.

## 3. Mesh pipeline ownership

`World` (authoritative) → `mesh_section` (pure, immutable) → `SectionMeshes{opaque, cutout}`
→ `MeshStore` (GPU, explicit). `Bread-render` never owns world state; `bread-world` never
sees GPU/draw calls. `MeshStore::replace_batch` drops old buffers; rebuilt sections upload
incrementally; unchanged sections are never re-uploaded.

## 4. Face culling (coverage-based, symmetric)

Faces are culled if the neighbor in the facing direction is fully occluding (`occlusion ==
full`) AND the neighbor's box covers our face's full tangent area. Box/box intersection via
axis-aligned extents (`neighbor_covers`). `on_cell_boundary` gates slab/cut-geometry faces
(e.g. slab top at y=8 interior → never culled; slab side at cell boundary → cullable).
Interior faces always emit. Proven by `chunk::tests` (adjacent full cubes cull 2 faces;
glass never culls; slab halves; section boundary culls across sections).

## 5. Samples render — real content, honest caveats

`samples_world.rs` (host-only, `BREAD_SAMPLES_DIR`) builds a `minecraft:*`-named world from
the samples' own `blocks.json` texture mappings, renders with the real 1940-tile atlas, and
asserts every sampled pixel comes from the atlas (0/57600 foreign).

**Known limitation discovered 2026-11-14:** the samples' grass/foliage textures are
**grayscale**. Vanilla tints them at runtime from `textures/colormap/grass.png` × biome
colors (`minecraft:grass_color` in client_biome JSONs). BREAD does not apply the tint yet
(Phase 5+), so the samples render's grass is correctly gray — NOT vanilla-colored. This is
documented, not hidden.

**TGA decode fix:** `image::load_from_memory` cannot decode TGA (no magic bytes); the samples
ship TGA for many color textures (grass_side, leaves, cactus…). `image_bytes_to_rgba8` now
falls back to a TGA decoder on sniff failure. Without it, ~200 color textures (including
grass_side) were silently substituted with the missing tile. This is now regression-pinned by
`samples_atlas.rs` (15 missing substitutions, all legitimate).

## 6. Frame scheduling

`bread_runtime::game::Game` drives world→mesher→renderer. APK boots → `Game::new` builds
world → `frame_update` meshes all 4 sections → `RenderWorld` uploads → FIFO vsync present.
`SectionMesher::notify_changed` marks containing + edge-adjacent sections dirty for
incremental rebuilds. Resize: zero-sized ignored; same-size no-op (idempotence, ADR-0002).

## 7. Measured on this host (SwiftShader/CPU — not device numbers)

- Initial world mesh: **~5.6–8.1 ms** (4 sections, 284,544 bytes uploaded)
- Frame: **~17 fps** (SwiftShader present-bound), ~34–49 ms/frame
- Draw: **4 visible sections → 6 draw calls** (4 opaque + 2 cutout), 10,944 verts / 5,472 tris
- Samples atlas build: **~0.9 s** (1940→2128 tiles, 2048², 4 mips)
- Lavapipe golden comparison: **1.0000 pixels within tolerance** (worst delta 0)

**No device claim travels from these numbers; physical ARM64 validation remains NOT VERIFIED.**

## 8. Reproducible APKs

`rm -rf target/<triple>/release` rebuilds → byte-identical APK sha256
(arm64 `22dc812c…`, x86_64 `644576be…`). Same Rust toolchain, same inputs.

## 9. What this is NOT

- Not Bedrock parity. Grayscale grass ≠ vanilla grass. Stairs/slabs/walls are full cubes.
  Lighting, shadows, fog, sky, water, AO: none of it.
- Not a performance target. SwiftShader numbers are environment-labeled and device-agnostic.
