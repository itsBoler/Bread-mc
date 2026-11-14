# ADR-0007 — Tint correctness and actual PBR shading (Phase 5, slice 2)

**Date:** 2026-11-14
**Status:** ACCEPTED (tests + samples validation + goldens + AVD harness; ARM64 hardware NOT VERIFIED)
**Scope:** Phase 5 slice 2. Fog, sky, water, translucency and advanced lighting remain not started.
**Supersedes:** ADR-0006 §“parsed + uploaded, not sampled” for MER/normal (shaders now sample them). ADR-0006 remains the record of slice 1.

---

## 1. Colormap indexing — corrected and validated

### The rule

```
t = clamp(temperature, 0, 1)
d = clamp(downfall, 0, 1)
adjusted_downfall = d * t                 // confines lookups to the lower-left triangle
x = floor((1 - t) * (width - 1))
y = floor((1 - adjusted_downfall) * (height - 1))
```

`x` increases with decreasing temperature, `y` increases with decreasing
temperature-scaled downfall, and the bottom-right of the map is (0, 0).
Slice 1's `x = t, y = d` guess was **wrong** and has been removed, not
deprecated.

### Evidence

| Claim | Class | Basis |
|---|---|---|
| The formula above is Minecraft's biome-colour algorithm | **COMMUNITY_DOCUMENTED** | Minecraft Wiki “Biome colors” (colormap triangle, adjusted downfall = downfall × adjusted temperature, lower-left region); community tint tools implement the same |
| The official maps produce the documented biome colours under this rule | **VERIFIED_IMPLEMENTATION** | Measured 2026-11-14 against `textures/colormap/grass.png`: plains, forest, birch forest, desert, taiga, jungle, savanna, ocean all within **L1 ≤ 3** of the documented RGB triples; foliage plains/forest/desert/taiga within L1 ≤ 3 |
| This is how **Bedrock** (as opposed to Java) indexes the map | **INFERRED** | Bedrock and Java share the colormap assets and documented biome colours; no Mojang statement of the algorithm was found. Not promoted to VERIFIED_OFFICIAL. |

The rule stays explicit (`ColormapIndexing::ClimateTriangular`) and swappable
(`Identity`). Tests pin the formula, clamping, and real-map colours.

### Faces and block types (community-documented, not engine-verified)

The Wiki lists the families that receive biome colour:

- **Grass tint:** grass-block top + side overlay; short/tall grass; fern and
  large fern; potted fern; bush; sugar-cane stems; pink-petals stems;
  wildflowers stems.
- **Foliage tint:** oak, jungle, acacia, dark oak and mangrove leaves.
  Birch/spruce leaves use hard-coded overlays; swamp foliage uses its own map.
- **Exceptions:** badlands grass/foliage are hard-coded; dark forest applies a
  bit-mask/average step; biome-border colours are averaged from the 8
  neighbours.

**BREAD does not derive tint slots from Bedrock data.** Which faces of a
block receive which tint is declared per block in the BREAD block table
(`"tint": {"up": "grass", "side": "grass"}`). This stays explicitly
INFERRED/BREAD-authored until a reference render or official metadata proves
the mapping. Real grass-block top + sides are exercised in the samples-gated
test; border blending, dark-forest masking and badlands exceptions are
**not implemented** (documented limitations).

---

## 2. Actual PBR shading

### Pipeline

- Two new pipelines: `pbr-opaque` and `pbr-cutout`, sharing the existing
  vertex layout and bind group. Classic pipelines remain available for blocks
  that do not opt in.
- Blocks opt in with `"pbr": true` in the block table. PBR geometry is meshed
  into separate buckets (`opaque_pbr`, `cutout_pbr`), so one section may draw
  both classic and PBR geometry without misclassification.
- Bindings: albedo (sRGB atlas), MER (linear data atlas), normal (linear data
  atlas), one shared sampler. Classic fragment entries ignore MER/normal.
- Data atlases are built on the CPU by copying each layer image into the
  **same UV rects** as the albedo atlas (`build_data_atlas`). Tiles without a
  texture set keep neutral fallbacks: MER `(0, 0, 255, 0)`, normal
  `(128, 128, 255, 255)`. Exactly two data textures are uploaded regardless of
  the number of texture sets; per-set duplicate uploads from slice 1 were
  removed.

### Material model (BREAD-defined)

- Channels: **R = metalness, G = emissive, B = roughness, A = subsurface**
  (official texture-set documentation). Subsurface is parsed but unused.
- Direct lighting: one fixed directional key light; GGX normal distribution,
  Smith-Schlick geometry, Schlick Fresnel, Lambert diffuse; F0 = mix(0.04,
  albedo, metalness); roughness clamped to [0.04, 1].
- Normal mapping uses a cotangent frame derived from screen-space derivatives
  (no vertex tangents). Emissive adds `albedo × emissive × 2.5` (BREAD-defined
  strength; Bedrock emissive units are UNKNOWN).
- Ambient = albedo × 0.28 × (1 − metalness) **plus** a constant F0-tinted
  specular ambient (0.16, 0.18, 0.22), a stand-in for an environment probe.
  There is no IBL; without the key light’s specular lobe metals appear dark.

**This is not Bedrock PBR parity.** No IBL/environment reflections, shadows,
AO, subsurface, heightmap/parallax, or Bedrock emissive units. Bedrock’s exact
BRDF, light rig, tonemapping and tangent-space convention are **UNKNOWN**.

### Measured material response (lavapipe, 320×180, content pixels only)

| Comparison | Mean / max absolute RGB difference |
|---|---|
| Metalness only (same albedo/roughness; 230 → 0) | **46.93 / 105** |
| Roughness only (same albedo/metalness; 60 → 240) | **132.05 / 197** |
| Emissive only (same albedo/MER; G 255 → 0) | **60.64 / 124** |
| Normal only (same MER; flat neutral normal) | **4.98 / 23** |
| Metal vs rough dielectric (full materials) | **103.87** |
| Emissive vs rough dielectric (full materials) | **35.20** |
| Mean luma: emissive vs same material without emission | **132.71 vs 58.94** |

Metric note: comparisons are over pixels covered by geometry in either render;
“max” is the largest single-channel difference. Each isolated row changes exactly
one MER channel (or only the normal texture) with albedo and all other channels
held fixed.

Golden scene: `tests/reference/golden/pbr_320x180.png` (metal, rough,
emissive, normal-mapped blocks). GPU upload readback is byte-exact and proves
`Rgba8Unorm` (data) vs `Rgba8UnormSrgb` (albedo).

---

## 3. Asset packaging audit

- `scripts/verify-apk-assets.sh` runs on **every** `scripts/build-android.sh`
  build. It fails unless every `assets/` entry:
  1. lives under `assets/fixtures/`, and
  2. is byte-identical to `tests/reference/assets/<path>`.
- Measured result: **32 asset files**, all BREAD-authored fixtures,
  byte-identical.
- No `textures/`, `biomes/`, `sounds/`, `font/`, `ui/` or other samples paths
  are present in the APK.
- The Bedrock Samples tree (`bedrock-samples-main/`, 22,327 files,
  © Mojang AB, Minecraft EULA) is present in the repository’s initial import
  for reference only. It is **never** copied into an APK. See
  `docs/references/asset-provenance.md`.
- Committed golden images are rendered from BREAD-authored fixture textures
  only; samples-based tests never write assets or goldens.

---

## 4. Validation summary (measured 2026-11-14)

- `cargo test --workspace`: **167 passed, 0 failed**. With
  `BREAD_SAMPLES_DIR` set, all **6** samples-gated tests execute and pass.
- New tests: corrected-index formula and clamping; real-map colour checks for
  8 grass + 4 foliage biomes; real-texture grass-block tint (top + 4 sides
  tinted, bottom neutral; `grass_top` proven fully grayscale); data-atlas
  rect/pixel preservation and size validation; PBR shader entry/channel
  checks; GPU linear upload + neutral fallbacks; PBR material-response
  differences; PBR golden.
- `cargo fmt --all`; Clippy `-D warnings` clean (host workspace + Android
  ARM64 target).
- APK builds for arm64 + x86_64; asset audit passes; reproducible from a clean
  release directory (hashes in the environment report).
- AVD (x86_64, SwiftShader): harness **4/4 PASS (14 s)**; measured steady
  **11.8–14.0 fps**, 7 draw calls, 11,428 verts, 5,714 tris, 4 visible
  sections. (One earlier harness run failed only because the emulator display
  had slept: frames advanced while the screenshot was black. After
  `svc power stayon true` + wake, 4/4 passed.) Screenshot
  `docs/validation/phase5-slice2-avd.png` shows the tint A/B patch and all four
  PBR materials. SwiftShader is CPU rendering — not a hardware performance figure.
- **ARM64 hardware: NOT VERIFIED.** No physical device was available.

---

## 5. Deferred / limitations

1. Bedrock-specific colormap indexing is unproven; the rule is community
   documented + empirically matched, not Mojang-published.
2. Biome-border blending (8-neighbour average), dark-forest masking, badlands
   hard-coded colours and `grass_is_shaded` are not implemented.
3. Tint face/type assignment for real Bedrock blocks is BREAD-authored
   metadata; no official per-face tint table was found.
4. **No side-overlay compositing.** Bedrock’s grass-block side is a dirt base
   plus a tinted grass overlay. BREAD multiplies the whole side texture by the
   tint, which also tints dirt pixels. The samples test therefore demonstrates
   the tint path, not pixel-accurate grass sides.
5. Tint multiplication happens in linear space (the albedo atlas is sRGB,
   tint is linear `Unorm8`). Bedrock’s exact tint colour space is UNKNOWN.
6. PBR is a BREAD-defined model: no IBL, shadows, AO, subsurface, heightmap,
   or parity with Bedrock/Vibrant Visuals. Constant ambient specular is an
   approximation, not an environment probe.
7. Normal-map tangent convention (OpenGL +Y assumed), emissive strength and
   exact Bedrock channel usage beyond the documented MER order are UNKNOWN.
8. Translucency, fog, sky, water, and advanced lighting are not started.
