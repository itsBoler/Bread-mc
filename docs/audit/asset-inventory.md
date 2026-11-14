# Asset Inventory — Bedrock Samples (local copy)

**Date:** 2026-11-14 · **Audited tree:** `bedrock-samples-main/` (read-only; nothing modified)
**Identity:** Mojang Bedrock Samples, **v1.26.60.5** (`version.json`, latest = 2026-10-27). © Mojang AB — Minecraft EULA applies. Study/reference use only; **not redistributable inside a shipped BREAD APK**.
**Method:** `find`/`du`/`python3` over all 22,327 files; every `.json` parses once `//` and `/* */` comments are stripped (254 of 9,022 JSONs are JSONC and fail strict parsing).

## 1. Top-level

| Path | Files | Size (apparent) | Contents |
|---|---|---|---|
| `resource_pack/` | 18,238 | ~257 MiB | vanilla-shaped RP: textures, sounds, UI, animations, models, fogs, lighting… |
| `behavior_pack/` | 2,902 | ~3.7 MiB | 2,901 JSON (recipes, loot tables, entities, blocks, shapes, biomes, items) |
| `metadata/` | 1,159 | ~42 MiB | doc/schema generation source: `json_schemas/` (1,029), `script_modules/` (95), `doc_modules/` (20), `vanilladata_modules/`, `command_modules/`, `molang_modules/`, `engine_modules/` |
| `documentation/` | 21 HTML | ~4.5 MiB | generated fragments from `doc_modules/`; rendering-relevant: `Lighting`, `Atmospherics`, `Water`, `Color Grading and Tonemapping`, `Fogs`, `Texture Sets`, `Blocks`, `Animations` |
| root | 5 | — | README, LICENSE ("(c) Mojang AB … Minecraft EULA"), CONTRIBUTING ("PRs are not accepted"), `version.json` |

Whole-tree extensions: 9,022 JSON · 5,126 PNG · 4,761 FSB · 3,328 TGA · 29 `.lang` · 21 HTML · 18 JPG · 12 HDR · 3 OGG · 1 PDN.

## 2. License & provenance

- `LICENSE.md` verbatim: "(c) Mojang AB. All rights reserved. By downloading the files in this repository, you agree to the Minecraft End User License Agreement and that these files are subject to its terms."
- Upstream: https://github.com/Mojang/bedrock-samples (`main`; a `preview` branch tracks previews).
- **BREAD policy (binding):** samples are a reference for formats and content study; BREAD's shipped APK contains no Mojang assets. Loader development and local testing may point at this tree via configuration (`BREAD_SAMPLES_DIR`).

## 3. resource_pack — key files for BREAD

| File | Facts |
|---|---|
| `manifest.json` | `format_version 2`, "Vanilla Resource Pack", uuid `66c6e9a8-3093-462a-9c36-dbb052165822`, `min_engine_version [1,26,60]`, module `type: resources` |
| `blocks.json` | 1,352 block entries (+1 `format_version`). `textures`: 1,030 plain string, 301 face-mapped dict (174 down/side/up; 125 full 6-face; 2 seven-key), 22 with no textures (air, light_block×16, red_shrub, shelf_mushroom, straw_bed). Also `sound`, `isotropic`, `carried_textures`, `ambient_occlusion_exponent` (36). Example: `stone → "flattened_stone"`, `acacia_door` face-dict |
| `textures/terrain_texture.json` | `atlas.terrain`, `padding: 8`, `num_mip_levels: 4`; **1,367 entries** in `texture_data`; grass tiles repeat for weighted variation; overlays via `{path, overlay_color}`; paths lack extensions (e.g. `textures/blocks/grass_top`); leading `//` comment (JSONC) |
| `textures/item_texture.json` | `atlas.items`; **504 entries** |
| `textures/flipbook_textures.json` | top-level **array of 83** animated-atlas entries; combos: `{atlas_tile, flipbook_texture, ticks_per_frame}`, explicit `frames` lists, `replicate`, `atlas_index`+`atlas_tile_variant`, `blend_frames` |
| `textures/texture_list.json` | 20 sulfur/cinnabar paths — purpose undocumented in-repo |
| `models/` | **194 `.geo.json`** (190 entity, 4 block: shelf_mushroom, straw_bed) + legacy `mobs.json` |
| `animations/`, `animation_controllers/` | 143 + 73 (216 total incl. v1.0/v2 naming variants) |
| `render_controllers/` | 173 files; 2 files have a **space before `.json`** (`donkey.v4.render_controllers .json`); 1 typo `cow.v2.render_controllres.json` |
| `fogs/` | 80 `minecraft:fog_settings`: air 14 (9 `render`, 5 `fixed`), water 79, weather 13, lava 6, lava_resistance 6, powder_snow 1; fields `fog_start`/`fog_end`/`fog_color`/`render_distance_type`, water `transition_fog` |
| `lighting/` | 15 `minecraft:lighting_settings` (2 orbital, 13 static). `global.json`: orbital sun illuminance (9 keyframes) / color (9), moon (6), ambient `#FFFFFF` 0.02 lx, `sky.intensity 1.0`, `emissive.desaturation 0.0`, flash 10 lx. Official units/semantics documented in ADR-0008; no lux→renderer conversion implemented |
| `atmospherics/` | 17 `minecraft:atmosphere_settings`: keyframed `sky_zenith_color` + `sky_horizon_color` all present; rayleigh/mie/sun-glare; horizon blend stops. Exact scattering equations UNKNOWN (ADR-0009) |
| `color_grading/` | 14 `minecraft:color_grading_settings` (midtones/highlights/shadows gain/gamma/offset/saturation; tonemapper ops documented in HTML doc) |
| `water/water.json` | `minecraft:default_water`, `format_version 1.21.120`: caustics + waves parameters, particle concentrations |
| `biomes/*.client_biome.json` | **89** client biome visual defs (`fog_identifier`, `water_surface_color`, `grass_appearance`/`foliage_appearance`); legacy combined `biomes_client.json`: JSONC, **71** keys. Measured 2026-11-14: 3 biomes tint via colour maps (swamp family), 10 use fixed grass RGB, 8 fixed foliage RGB |
| `textures/colormap/` | **8** colour maps, all 256×256 PNG (`grass`, `swamp_grass`, `foliage`, `birch`, `evergreen`, `mangrove_swamp_foliage`, `swamp_foliage`, `dry_foliage`). Sampling coordinates are **UNKNOWN** in official material (ADR-0006) |
| `textures/**.texture_set.json` | **3,130** PBR descriptors (`color` + `metalness_emissive_roughness_subsurface`; 4 add `normal`; 1 uniform-array form `flame_atlas`) — 3,130 matching `*_mers.tga`; 1 orphan mers (`straw_bed_particle_mers.tga`) |
| `.lang` (texts/) | 29 files, UTF-8 **BOM on 28**; en_US 13,413 lines; `key=value`, `%s` placeholders |
| sounds/ | 4,761 `.fsb` (FSB5) + 3 `.ogg`; `sound_definitions.json` 1,851 defs (7,800 refs; **7,233 resolve** — music & nether-ambient banks are absent; reason unstated, intentional exclusion). BREAD: audio out of scope for now; FMOD/FSB decode not needed for Phase 1 |
| UI/ | 206 files incl. 12 `.hdr` Radiance panoramas (~30 MB), nineslice metadata, Aseprite sheets |

## 4. behavior_pack — counts

2,901 JSON + pack icon. `manifest.json`: "Vanilla Behavior Pack", `min_engine_version [1,26,60]`, module `type: data`, depends on RP uuid.

- `recipes/` **1,892** (shaped 1,064, shapeless 591, furnace 152, brewing 70, smithing 13, trim 1)
- `loot_tables/` **309** (blocks 99, entities 122, chests 61, …) — mostly no `format_version`, some JSONC
- `entities/` **128** (`minecraft:entity`, all parse)
- `blocks/` **98** (`*.block.json` voxel-component overrides, e.g. stair/slab/wall archetypes)
- `shapes/` **218** `minecraft:voxel_shape` outline boxes
- `biomes/` **89** server-side biome defs · `items/` **79** · `spawn_rules/` **60** · `trading/` **27**

## 5. metadata/ + documentation/ (evidence for engine work)

- `metadata/vanilladata_modules/mojang-blocks.json` — 1,466 `data_items`, 161 `block_properties` entries — candidate canonical block/state list (Tier 1-ish official machine-readable data; VERIFIED_OFFICIAL for names/ids; not runtime semantics).
- `metadata/json_schemas/` 1,029 schemas (client/server/packaging) — validator for pack formats.
- `documentation/*.html` generated fragments: `Lighting`, `Atmospherics`, `Water`, `Color Grading`, `Fogs`, `Texture Sets` are the rendering-critical ones; `Blocks.html`/`Entities.html` for world/entity phases.

## 6. Voxel shape formats present in the samples (inspected 2026-11-14)

`behavior_pack/shapes/` — **218** `minecraft:voxel_shape` files:
`shape.boxes[] = {min:[x,y,z], max:[x,y,z]}` in **1/16 voxel units**, multiple
boxes per shape allowed (wall files overlap the post and arm boxes on purpose —
the engine culls the internal faces itself).

| Family | Files | Status in BREAD |
|---|---|---|
| `wall_*` (post + 4 arms, low/tall) | 165 | **implemented** — post/arm boxes taken from these files; the 165-variant *state table* is not reproduced (connections are derived from the neighbourhood, ADR-0005 §3) |
| `box_16xNx16` | 11 | generic box primitive available (`"box"` geometry) |
| `slab_type_top` | 1 | **implemented** (bottom mirrored) |
| `fence`, `fence_gate*` | 3 | post **implemented** (from the file); rails/gate bar are INFERRED |
| `composter_level_*`, `cake_bites_*`, `shelf_*`, `piglin_wall_head_*`, `bell_attachment_*`, `big_dripleaf_*`, `anvil`, `cactus`, `chest_type_single`, `grindstone`, `heavy_core`, `lectern`, `wall_head_facing_*` | 40 | **not implemented** — these blocks render as full cubes (documented gap, ADR-0005 §6) |
| stairs | **0** | the samples ship no stair geometry; BREAD's stair model is INFERRED |

Canonical vanilla block-state schemas are available in
`metadata/vanilladata_modules/mojang-blocks.json` (`data_items[].properties`):
slabs `vertical_half`, stairs `corner`/`upside_down_bit`/`weirdo_direction`,
walls `wall_connection_type_*`/`wall_post_bit`, fences `connection_*`, fence
gates `cardinal_direction`/`open_bit`/`in_wall_bit`.

## 7. Loader-critical observations (design inputs)

1. **JSONC is mandatory**: 254 files (UI 169, entities 51, items 11, animations 4, loot_tables 4, render_controllers 3+2, textures/flipbook/terrain/item 3, spawn_rules 4, trading 2, particles 1, animation_controllers 1, `biomes_client.json` 1) require comment stripping before `serde_json`.
1a. **Tile storage is mostly uniform, but not everywhere** (verified by full scan 2026-11-14): 1,262× 16×16, 33× 32×32, 1× 64×64; **56 non-square entries — all are frame strips**: vertical 16-wide strips of 32×16/48×16/64×16/…/1024×16 (e.g. `fire_0` 16×512 = 32 frames) and **one horizontal strip** (`conduit` 24×12 = 2 frames of 12×12). Two tiles are 16×17 (`end_gateway`, `end_portal`) with a stray row — cropped with warnings. **15 entries are genuinely missing** (the `cake` variants + `hanging_pale_moss`) and are substituted with the pack's `missing` tile + warning. 32-wide strips exist (e.g. `water_flow` 32×1024 = 32 frames of 32×32).
1b. **Missing tiles must be substituted, not fatal** — the samples cannot satisfy a strict loader as-is. Full build result: 1,367 declared → 2,128 unique slots, 0.9 s.

2. **Naming variants to glob**: `*.animation(.v1.0).json`, `*.anim(s).json`, `*.entity.json`/`*.v1.0.entity.json`/`*.entity.v1.0.json`, `*.render_controllers.json` (+ 2 with space before extension + 1 typo'd), `*.client_biome.json` vs `*.biome.json`, `*.fog_setting.json`, `*.texture_set.json`.
2a. **`texture_data` specs have three shapes** (verified by parsing the real samples): a plain string path; an array of string-or-`{path, overlay_color}`-object frames (repetition is semantic weighting, e.g. grass); and a **bare single object** `{path, overlay_color}` with no array wrapper (`grass_carried`). Loaders must accept all three.
3. **No material/shader definitions ship in the pack.** Material names referenced (`entity_alphatest`, `armor*`, `particles_alpha`, `horse`, …) are engine-internal. **BREAD cannot resolve Bedrock materials from this repo** — material system design must be documented as UNKNOWN-by-evidence until a Tier-1 doc or device confirms; visual transliteration must not be guessed silently.
4. **PBR `.texture_set.json` + MER TGA flow exists for 3,130 textures** — Bedrock renders with PBR on platforms that support it (Android does). Channel semantics are VERIFIED_OFFICIAL from `documentation/Texture Sets.html`: **R=metalness, G=emissive, B=roughness**, 4th=subsurface (ADR-0006). BREAD parses/validates/decodes them into MER/normal data atlases and the PBR pipelines sample them (ADR-0007). The BRDF is BREAD-defined, not Bedrock parity. **None of these samples assets are packaged in the APK** (`scripts/verify-apk-assets.sh`; `docs/references/asset-provenance.md`).
5. **Missing assets are normal**: texture_list.json unused in-pack; `forcefield_atlas.png` unreferenced; oracle none. Loader must tolerate and diagnose, not fail hard.
6. **Layout/orientation caveat**: terrain tiles are authored assuming Minecraft's UV conventions; orientation math (V-flip for Vulkan vs GL) must be pinned in the atlas builder with tests.
7. **Multi-frame textures**: 258 `texture_data` entries have repeating grass-style frames; flipbook drives UV animation. Animation tick rates (`ticks_per_frame`) feed engine animation timing.
8. **128 behavior `entities` vs 170 RP entity models + 194 geo files** — RP/BP entity mapping needed for any future entity rendering; irrelevant for Phase 1–4.
9. **Fonts/lang**: not required for engine phases; keep out of loader scope initially.
10. **FSB/FMOD**: out of scope; record as known-absent audio pipeline.

## 8. Coverage verdict (honest)

- **Formats**: RP/BP formats are thoroughly represented for Phases 1–6 needs (blocks, textures, atlases, geometry, fogs, lighting, water, color grading, biomes).
- **Completeness vs vanilla**: not guaranteed — samples are illustrative. Whether all vanilla blocks/models are here (e.g. specialized geometry for all 1,352 blocks) is **unknown**; expect gaps; loader must diagnose them, and BREAD's vanilla coverage claims must be measured against this inventory, not assumed.
- **Semantics**: zero runtime behavior evidence lives in this tree (no tick order, no signal rules, no AO kernel). It constrains *appearance inputs*; behavior evidence lives in Tier-1 docs/Tier-3 implementations (`reference-source-inventory.md`).
