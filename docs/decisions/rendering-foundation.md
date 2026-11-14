# ADR-0003 — Rendering foundation decisions (Phase 3)

**Date:** 2026-11-14
**Status:** ACCEPTED (verified: lavapipe golden + AVD cube render + 4/4 harness PASS)
**Scope:** `bread-render`, `bread-resources::atlas`, `bread-android` graphics path.
ADR-0002 remains valid (NativeActivity, FIFO, Vulkan-only, loud failure policy).

## 1. The APK ships BREAD's own fixtures — never Mojang content

`tests/reference/assets/fixtures/*.png` (face_top/face_side/face_bottom/missing,
16×16, authored by `scripts/generate-fixtures.py`, committed) + `atlas.json`.
The APK packs them from its own assets at startup through the *same* loader
code path a real resource pack uses — no special cases. Mojang content enters
only through `BREAD_SAMPLES_DIR` on dev machines for validation tests
(`samples_atlas.rs`); it is never compiled into or copied into an APK.

## 2. Atlas builder semantics (all empirically grounded in the samples)

Bedrock `terrain_texture.json` (1,367 entries, v1.26.60.5) revealed and handling:

- **Paths are extensionless** and resolve `.png` first, then `.tga` (e.g.
  `grass_side` ships only as `.tga`).
- **Flipbook strips are stored as vertical or horizontal frame stacks**
  (16×512 = 32 frames; 24×12 = 2 horizontal 12×12 frames — conduit). They are
  sliced into frames at build time (`key#N` slots).
- **Partial-frame rows/columns are dropped with a warning**, never fatal
  (16×17 `end_gateway`/`end_portal` → 16×16 + warning).
- **Duplicate sources are stored once** (297 duplicate aliases in the samples
  share rects).
- **Missing tiles are substituted** with the pack's `missing` tile (or a
  procedural 16×16 magenta/black checker as absolute last resort) and counted
  in `warnings`. 15 entries are genuinely absent in the samples (`cake`
  variants, `hanging_pale_moss`) — packs must not be rejected wholesale
  because one entry is bad; this mirrors the reference engine's missing-texture
  behavior (COMMUNITY_DOCUMENTED, e.g. Bedrock Wiki "missing texture").
  Full build: 1,367 declared → **2,128 packed slots**, 4 mip levels,
  2048², ~0.9 s.
- Packing is deterministic: shelf algorithm in declaration order, no hashing.

## 3. Texture sampling and formats

- NEAREST for mag/min/mipmap (Minecraft is pixel art; LINEAR would blur).
  `mipmap_filter` is `MipmapFilterMode::Nearest` — a distinct enum, easy to get wrong.
- `ClampToEdge` addressing (no tile bleeding at atlas edges; 2px padding additionally).
- Albedo is `Rgba8UnormSrgb` (color-managed); geometry/normal data later will not be.
- Mip levels are consumed from the atlas builder (box filter); nothing generates
  them on GPU. ASTC compression is a shipping-phase decision (offline `astcenc`).
- One vertex layout (`position` + `uv`); normals/tangents arrive with lighting
  (Phase 5) as a layout revision, not sprinkled in.

## 4. Depth and draw structure

- `Depth24Plus`, `Less` compare, `depth_write_enabled: Some(true)`.
- Single opaque pass today. Cutout (`alpha-cutout`) material exists in the
  pipeline registry and discards at 0.5 coverage — it exists to prove the
  multi-material path works before anyone needs translucency.
- **No blended translucent material exists yet, by design.** Blended paths
  bring ordering/sorting obligations; adding them silently would be a trap.
  They land in the Phase 5 transparency phase with proper back-to-front
  ordering.
- Cull: `Back`. Cube triangle winding is **derived numerically** (cross
  product vs. declared outward normal, indices flipped when needed) — no
  hand-verified winding table; a unit test asserts all 6 faces outward.

## 5. Golden regression policy (binding)

- Golden image: `tests/reference/golden/cube_320x180.png`, rendered by
  `crates/bread-render/tests/golden_cube.rs` on the host's **Lavapipe**
  (llvmpipe) Vulkan driver — installed via `mesa-vulkan-drivers` (CI does too).
- Deterministic scene: fixed camera (`look_at`), fixed cube, fixed clear —
  **no animation anywhere in the regression path**.
- Tolerance: per-channel |Δ| ≤ 8/255 for ≥ 99.5% of pixels (covers sRGB
  rounding noise across Mesa builds). Regeneration only via explicit
  `BREAD_UPDATE_GOLDEN=1`, then inspect the image before committing.
- Lavapipe is the *BREAD-determinism reference*, not a Bedrock reference and
  not SwiftShader; environment is labeled wherever the image is shown.
- Golden misses run with a hard failure and regeneration instructions —
  never auto-update.

## 6. Headless vs on-screen: one renderer, two entry points

`RendererCore::headless()` (no surface; Vulkan; RGBA8 output) for golden
tests/CI; `RendererCore::with_surface()` + `SurfaceRenderer` for Android.
Both share `draw_scene()` verbatim — the golden test exercises the same
pipeline, atlas and mesh code as the device; no separate "test renderer".

## 7. Scene aspect handling

The fixture scene is authored with an `aspect` parameter: golden renders at
16:9, the AVD at 720×1144 (portrait) — same world, same FOV, different
projection aspect. On-device the cube fills the frame; this is expected and
is not a bug.

## 8. Measured (SwiftShader/CPU — not device numbers)

Cube scene on the AVD (API 34, SwiftShader): ~15–17 fps, ~57 ms/frame,
avg EMA; triangle-only Phase 2 scene: ~38 fps. SwiftShader's CPU rasterizer
is the bottleneck (depth + texture fill). No device claim travels from
these numbers; physical ARM64 validation remains **NOT VERIFIED**.

## 9. API notes (wgpu 30 vs ≤29, verified against 30.0.2 sources)

- `get_current_texture() -> CurrentSurfaceTexture` (Success/Suboptimal/
  Timeout/Occluded/Outdated/Lost/Validation); presentation is `Queue::present`.
- `map_async` is callback-based; wait with `Device::poll(PollType::Wait { … })`.
- `SurfaceConfiguration` carries `color_space` (`Auto` here) + `view_formats`.
- `PipelineLayoutDescriptor::bind_group_layouts` takes `Option<&BindGroupLayout>`
  elements; `push_constant_ranges` replaced by `immediate_size: 0`.
- Vertex buffer list is `Option<VertexBufferLayout>`; `DEPTH` attachment
  state fields are `Option<bool>`/`Option<CompareFunction>`.
- `ndk` needs explicit `rwh_06` feature for the raw-window-handle 0.6 impl.
- `PollType::Wait { submission_index, timeout }` — both `Option`.
- `write_texture` does **not** require 256-byte row alignment (only
  buffer↔texture copies do), so 16-px tile rows are legal.

## 10. Lifecycle and ownership (explicit, by rule)

`Mesh` (CPU) → `Mesh::to_gpu` → `MeshBuffers` (GPU) → owned by `GpuScene` →
owned by `AndroidRenderer` (on-screen) / dropped after render (headless).
Textures: `AtlasImage` (CPU) → `Texture2D` (GPU) → owned by `AtlasUpload` →
scene holds its bind group. Depth texture is recreated on every resize.
Diagnostics counter is a plain struct, no globals. Nothing leaks into any
other subsystem's memory.

## 11. Resize idempotence

Same-size `WindowResized` events (observed on boot on the AVD) are no-ops —
no reconfigure, no depth recreation.

## 12. What this is NOT

- Not the game renderer. No chunks, no palette, no block models, no
  lighting/fog/sky/water/AO.
- No Bedrock visual parity claims. The fixture cube proves the *pipeline*;
  Bedrock fidelity is measured in later phases against the Tier-1..4 sources
  with evidence classes.
- No performance claim anywhere outside a device.
