# ADR-0006 — Biome colormap tinting and PBR/MER resource pipeline (Phase 5, slice 1)

**Date:** 2026-11-14
**Status:** ACCEPTED (host tests + samples validation + lavapipe goldens + AVD harness green; ARM64 hardware NOT VERIFIED).
**Superseded in part by ADR-0007:** the colormap indexing rule and the “MER/normal parsed + uploaded, not shader-sampled” status were superseded in Phase 5 slice 2. This ADR remains the slice-1 record.
**Scope:** Phase 5 slice 1 only. Lighting, fog, sky, water, and shader-sampled PBR were **out of scope** for this slice.

This ADR records evidence classes for every claim, the chosen data/ownership model, and the
measured validation results. Terms follow the directive's hierarchy: VERIFIED_OFFICIAL >
VERIFIED_IMPLEMENTATION > COMMUNITY_DOCUMENTED > INFERRED > UNKNOWN.

---

## 1. Biome colour data — evidence

Sources inspected (Bedrock Samples v1.26.60.5, official):

| Fact | Evidence class | Source |
|---|---|---|
| Client biomes carry `minecraft:grass_appearance` / `minecraft:foliage_appearance`; `color` is either `#rrggbb` or `{"color_map": "<name>"}` | VERIFIED_OFFICIAL | `metadata/json_schemas/client/biome/*/minecraft_grass_appearance.json`, `minecraft_foliage_appearance.json`, `Grass Color Map.json`, `Foliage Color Map.json` |
| Grass maps are enumerated `grass`, `swamp_grass`; foliage maps `foliage`, `birch`, `evergreen`, `mangrove_swamp_foliage`, `swamp_foliage` (+ `dry_foliage` in the doc page) | VERIFIED_OFFICIAL | same schemas |
| Color maps live in `textures/colormap/`; the samples ship 8 maps, all 256×256 | VERIFIED_OFFICIAL + measured | directory listing + decode |
| Only 3 client biomes reference maps: `minecraft:swampland`, `minecraft:swampland_mutated`, `minecraft:mangrove_swamp`; all others use fixed RGB or no component | VERIFIED_IMPLEMENTATION (measured) | full scan of `resource_pack/biomes/` |
| Climate (`temperature`, `downfall`) comes from `behavior_pack/biomes/*.biome.json` → `minecraft:climate` | VERIFIED_OFFICIAL | server biome schema/documents |
| **The sampling coordinates of a colour map are never stated** — the docs say only “colour map … to determine colour” | **UNKNOWN** | no coordinate rule in `documentation/` or schemas |
| Bedrock grass/foliage albedo textures are grayscale masks multiplied by the biome colour at runtime | VERIFIED_IMPLEMENTATION (measured): `grass_top.png` is 100% grayscale; `grass_side.tga` opaque texels are 100% grayscale; `leaves_oak.tga` is near-grayscale | asset inspection |
| `terrain_texture.json` carries `overlay_color` on `grass_side` / `grass_carried` (`#df6827`, `#79c05a`) | VERIFIED_OFFICIAL (asset data), but that is a static overlay, not biome tinting | `resource_pack/textures/terrain_texture.json` |

### Decision: sampling rule is explicit and swappable

`ColormapIndexing::TemperatureDownfall` (default) maps `x = temperature`, `y = downfall`, both
scaled to `size-1` and rounded — the Java-Edition-style rule. **Class: INFERRED.** It is not
claimed to be Bedrock's actual rule because no official source states one. The alternative
`ColormapIndexing::Identity` (direct UV) exists so the rule can be corrected without touching
callers, mesher, or shader. The palette records which rule produced it
(`BiomePalette::indexing`).

### Separation of concerns

- **Biome identity is world state:** `bread-world::BiomeRegistry` (`BiomeId`) and
  `World::set_biome_column` / `biome_at`. Biomes survive colour-data reloads.
- **Biome colours are resource data:** `bread-resources::colormap` (`ClientBiome`, `Climate`,
  `Colormap`, `ColormapLibrary`, `BiomePalette`). No hardcoded palette in the renderer.
- `TintResolver` (`bread-render::chunk`) joins the two at mesh time: column biome → registry
  name → palette colour.

### Tint application

Bedrock's grayscale masks mean tint is `albedo × biome_colour`, applied **per face**. Which
faces take a tint is block-specific and declared in the block table (`"tint": "grass"` or
`{"up": "grass", "side": "foliage"}`, plus `dry_foliage`). The renderer never guesses.

Implementation: `Vertex` gains `tint: [u8;4]` (attribute 2, `Unorm8x4`; stride 20 → 24).
`fs_opaque` multiplies `base.rgb * tint.rgb`; `fs_cutout` multiplies the whole sample by
tint. No new pipeline, no shader variant, no extra draw — the existing opaque/cutout paths
remain separate. Faces without a tint use `NO_TINT = white`.

Fixture demonstration: `bread:grass_tinted` (grayscale mask, grass tint on the top face) and
`bread:leaves` (grayscale mask, foliage tint on all faces) placed on the fixture island.
The authored fixture colour map is a dry→lush chromatic ramp so the tint is visibly distinct
from the untinted control in the golden and on the AVD.

---

## 2. PBR/MER resource pipeline — evidence

| Fact | Evidence class | Source |
|---|---|---|
| Texture sets are JSON files `*.texture_set.json` with `color`, `metalness_emissive_roughness[_subsurface]`, `normal`, `heightmap` layers | VERIFIED_OFFICIAL | `documentation/Texture Sets.html` |
| MER channels are **R = metalness, G = emissive, B = roughness**; the 4th channel is subsurface | VERIFIED_OFFICIAL | same document; schema (`color` layer = array/hex/name) |
| Layer values may be a texture name, uniform array, or hex string | VERIFIED_OFFICIAL | same document |
| The samples ship **3,130** texture sets: every one has `color` and a MER layer (3,129 by texture name + 1 uniform array); **4** carry normal maps; **0** carry heightmaps | VERIFIED_IMPLEMENTATION (measured 2026-11-14) | full recursive scan |
| Sets reference **6,263** unique images; colour is `.png`, MER/normal are `.tga` (TGA has no magic bytes — decoder fallback already existed from Phase 4) | VERIFIED_IMPLEMENTATION (measured) | full resolution scan via `TextureSet::validate` |
| `stone_mers` ≈ (0, 0, 185) and `glass_mers` = (89, 0, 0) — consistent with matte dielectric vs. metallic smooth | VERIFIED_IMPLEMENTATION (sanity check, not proof of semantics) | pixel inspection |
| Actual Bedrock shader use of MER/normal (lighting model, energy conservation, emissive units, subsurface behavior) | **UNKNOWN** — not implemented | — |

### CPU vs GPU split

- `bread-resources::texture_set` parses/validates and **decodes** layers into
  `LoadedTextureSet { color, mer, normal, heightmap }` of `CpuImage`s. Uniform layers become
  1×1 images so downstream sees one representation. No GPU types cross this boundary.
- `bread-render::material_resources` owns GPU uploads. `MaterialResources::upload_set`
  uploads data layers as **`Rgba8Unorm`** (never sRGB); albedo compatibility is preserved by
  keeping colour in the existing sRGB atlas. Textures are content-addressed (FNV-1a over
  dimensions + pixels): identical images are uploaded once and reused across sets, and no
  shader is recompiled or pipeline recreated.
- `shader_samples_pbr()` returns **false**. The MER/normal textures are resident but **not
  bound to any pipeline**; the classic pipelines still bind only camera + atlas. The APK log
  prints `shader_samples_pbr=false` explicitly.

`Threading/ownership:` `bread-runtime::Game` holds decoded CPU sets in `GameAssets` /
`Game::pbr_sets`; `bread-android` owns `MaterialResources` next to `RendererCore`. The
authoritative world never references either.

---

## 3. Material representation

- CPU: `LoadedTextureSet` (+ `CpuImage`, `MerChannel`, `MER_CHANNELS`) is the reusable
  material description. It is what a future material/shader system consumes.
- GPU: `MaterialTextureSet` indexes content-addressed `Texture2D`s by layer; `MaterialResources`
  owns them. No second albedo texture is created.
- Opaque and alpha-cutout remain separate pipelines/entries (`opaque-textured`,
  `alpha-cutout`). No translucent path is added in this slice.

---

## 4. Validation evidence (measured, 2026-11-14)

- `cargo test --workspace`: **156 passed, 0 failed** (host).
- With `BREAD_SAMPLES_DIR=…/resource_pack`: the same 156 pass **and** the four samples-gated
  tests execute (not skip): `samples_atlas`, `samples_biomes` (2 tests), `samples_world`.
- New deterministic tests:
  - colormap: RGB/map parsing, hex validation, texel/UV nearest sampling, climate indexing,
    palette resolution, missing-map loud failure, white defaults — 7 unit tests.
  - texture sets: layer forms (name/array/hex), missing colour, resolution failures, CPU
    decode (PNG), uniform→1×1, MER channel count, channel order, shipped APK fixture —
    10 unit tests.
  - tint application: per-face tint in the mesher (`biome_tint_is_applied_to_declared_faces_only`)
    and golden `tint_320x180.png`: an untinted copy of the same mask (`bread:mask`),
    grass-tinted `bread:grass_tinted`, and foliage-tinted `bread:leaves` side by side.
  - **pre-existing bug found and fixed:** plant cross quads emitted full-atlas `0..1` UVs
    (sampling unrelated tiles) instead of their declared tile rect; crosses now sample the
    tile and take the block's tint. Regression test `plant_crosses_sample_their_tile_not_the_whole_atlas`.
    `shapes_320x180.png` and `world_320x180.png` were regenerated for this fix; the shape
    golden now shows a correctly textured green plant instead of an atlas-sampled smear.
  - PBR GPU: byte-exact readback of MER/normal (proves no gamma conversion), `Rgba8Unorm`
    for data vs `Rgba8UnormSrgb` for albedo, content dedupe (2nd upload = 0 uploaded /
    2 reused), malformed-image rejection — 2 GPU tests + 2 unit tests.
- Gates: `cargo fmt --all`; `cargo clippy --workspace --all-targets -- -D warnings` (host)
  and `cargo clippy -p bread-android --target aarch64-linux-android -- -D warnings` — clean.
- APK: `./scripts/build-android.sh` (both ABIs) succeeds; rebuild after deleting
  `target/{aarch64,x86_64}-linux-android/release` produced identical SHA-256
  (arm64 `645dcce5…`, x86_64 `a662ed09…`).
- AVD (x86_64, SwiftShader): APK installs, NativeActivity starts, harness
  `tests/test_bread_engine.py` **4/4 PASS** (21 s). Measured 14.9–17.0 fps, 6 draw calls,
  11,388 verts, 5,694 tris, 4 visible sections (SwiftShader CPU rendering — **not** a
  hardware performance figure). Log evidence: `biome palette resolved … grass=Rgb{198,228,108},
  foliage=Rgb{94,140,58}, colormaps=1`; `PBR texture set resident … uploaded=2, reused=0`;
  `PBR resources uploaded …, shader_samples_pbr=false`. Screenshot:
  `docs/validation/phase5-slice1-avd.png`.
- **ARM64 hardware: NOT VERIFIED.** No physical ARM64 device was available. SwiftShader
  numbers are not hardware performance.

---

## 5. Limitations and unsupported formats (explicit)

1. Colormap indexing is INFERRED; only 3 real biomes use maps in the samples, so a wrong
   rule would be invisible for most biomes. Swappable by design.
2. Which faces of a *real* Bedrock block take biome tint is not derivable from texture sets;
   tint slots are declared by BREAD's block table. Only fixture blocks exercise tinting;
   the samples world does not yet map real blocks to tint slots.
3. `grass_is_shaded` is parsed but not applied (no shading/lighting model in this slice).
4. MER/normal/heightmap are parsed, validated, decoded, and uploaded — **not sampled by any
   shader**. No metalness/roughness/emissive/normal lighting is implemented or claimed.
   No golden image can demonstrate PBR shading yet; claiming otherwise would be false.
5. Unsupported layer behavior not implemented: subsurface scattering, heightmap parallax,
   emissive strength units, texture-set merge rules across packs (resource-stack behaviour).
6. No translucent material path exists yet (deliberate; later phase).
7. Only one fixture texture set is shipped in the APK (`fixtures/pbr/face_top.texture_set.json`);
   real packs load through the same parser but are not bundled (EULA).
8. Mipmaps for data textures are not generated (nearest, single level). The samples' textures
   are 16×16 so this is not observable today.

---

## 6. Deferred (must not start until this slice passes gates)

Lighting (including using MER), fog, sky, water, translucency, and any full-PBR shading claim.
