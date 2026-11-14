# ADR-0008 — World-lighting foundation (Phase 5, slice 3)

**Date:** 2026-11-14
**Status:** ACCEPTED (host tests + samples lighting ingestion + goldens + AVD harness; ARM64 hardware NOT VERIFIED)
**Scope:** Phase 5 slice 3. Fog, sky rendering, water and translucency are **not started**.

This slice replaces hardcoded shader lighting with a reusable world-lighting
representation. The BRDF is unchanged (GGX/Smith-Schlick/Fresnel/Lambert);
only the light inputs move to data.

---

## 1. Architecture

### CPU data model (`bread-render::lighting`)

```text
WorldLighting
├── DirectionalLight { direction (towards light), color, intensity }
├── AmbientLight { color, intensity, specular_color }
├── sky_intensity          (official semantics, 0.1–1.0)
├── emissive_strength      (BREAD-defined multiplier)
└── emissive_desaturation  (official semantics, 0–1)
```

- `WorldLighting::from_settings` validates ranges and normalizes the sun
  direction; `to_uniform` packs five `vec4` rows (80 bytes).
- `WorldLighting::default()` is the Phase 5 slice-2 reference look, so
  existing goldens remain pixel-identical (verified: all prior goldens still
  pass unchanged).

### Resource/input split

| Layer | Responsibility |
|---|---|
| `bread-resources::lighting::parse_world_lighting` | BREAD-authored `lighting.json` → `WorldLightingSettings`; validates direction, ranges, official sky/desaturation bounds |
| `bread-resources::lighting::parse_bedrock_lighting` | official `lighting/*.json` → `BedrockLighting` (keyframes, lux, colours) for evidence ingestion only |
| `bread-render::lighting` | renderer representation + validation + GPU packing |
| WGSL | consumes the uniform; **no lighting constants remain** |
| material definitions | unchanged; MER channels unaffected |

`bread-android` loads `fixtures/lighting.json` from APK assets; `Game` stores
the resolved `WorldLighting`; `RenderWorld::set_lighting` writes the uniform
**only when the value changes**. No shader variants, no pipeline rebuilds, no
extra textures.

### GPU binding

One `Lighting` uniform at `@group(1) @binding(1)` (camera remains binding 0),
`FRAGMENT` visibility. The scene bind group is created once; lighting changes
only update the buffer contents.

### Shader changes

- Removed all hardcoded `LIGHT_DIR`, `LIGHT_COLOR`, `AMBIENT`,
  `AMBIENT_SPECULAR`, `EMISSIVE_STRENGTH` constants.
- Directional colour × intensity, ambient colour × intensity, and the
  ambient-specular stand-in now come from the uniform.
- **Official `sky.intensity` semantics implemented:** scales the indirect
  diffuse and specular terms (0.1–1.0).
- **Official `emissive.desaturation` semantics implemented:** blends albedo
  toward its luma before applying emissive (0–1).
- BRDF and material channel behaviour are otherwise unchanged.

---

## 2. Official Bedrock lighting evidence

Source: Tier-1 `bedrock-samples-main/resource_pack/lighting/*.json` (15 files)
and `documentation/Lighting.html`.

| Fact | Class |
|---|---|
| Lighting settings are JSONC files with `minecraft:lighting_settings`, namespaced identifiers, and either `directional_lights.orbital` (day/night) or direct `sun`/`moon` (static) | VERIFIED_OFFICIAL |
| Directional and ambient `illuminance` are in **lux**; ambient allowed range 0.0–5.0 | VERIFIED_OFFICIAL |
| Colours are RGB 0–255 as arrays, hex strings, or time-of-day keyframes | VERIFIED_OFFICIAL |
| `emissive.desaturation` is 0–1 and desaturates albedo for emissive colour | VERIFIED_OFFICIAL |
| `sky.intensity` is 0.1–1.0 and scales the indirect term for diffuse and specular | VERIFIED_OFFICIAL |
| Samples contain **15** documents: **2 orbital** (`global`, `end`) and **13 static**; only 3 define ambient; `global` has 9 sun illuminance keyframes, 6 moon, ambient 0.02 lx, sky 1.0, desaturation 0.0 | VERIFIED_IMPLEMENTATION (measured) |
| Bedrock’s lux-to-shader conversion, tonemapping, sky-light probe, sun/moon path integration, and exact BRDF | **UNKNOWN** |

**No conversion from official lux/keyframes to BREAD’s normalized intensity
is implemented.** Doing so would invent a formula. The official parser exists
so evidence can be inspected and future work can add a *validated* conversion;
the renderer consumes BREAD-authored values.

---

## 3. Deterministic lighting validation

Scenes use the fixture PBR showcase (metal, rough, emissive, normal-mapped),
matched metal/rough sun-angle scenes, and a combined biome-tint + PBR block.

Goldens:

| Golden | Purpose |
|---|---|
| `lighting_sun_high_320x180.png` | default sun on metal + rough pair |
| `lighting_sun_low_320x180.png` | near-horizontal opposite sun on the same pair |
| `lighting_ambient_low_320x180.png` | ambient intensity 0.05 |
| `lighting_ambient_high_320x180.png` | ambient intensity 0.85 |
| `pbr_tinted_320x180.png` | untinted mask control vs tinted rough-dielectric PBR block |
| `pbr_320x180.png` | default lighting reference (unchanged from slice 2) |

Quantitative checks (all pass):

| Change | Measured result |
|---|---|
| Sun angle on a specular metal (same camera/scene) | mean RGB diff **134.10**, max **205** |
| Ambient intensity 0.05 → 0.85 | content luma **72.41 → 88.22** (+15.81); mean diff **15.42** |
| Sky intensity 0.2 → 1.0 (all else fixed) | content luma **70.92 → 78.50** (+7.58) |
| Emissive desaturation 0 → 1 | chroma **57.20 → 7.76**; mean diff **29.20** |
| Metal vs rough under a second sun | still differs (asserted) |
| Emissive on/off under a second sun | still differs (asserted) |
| Normal map vs flat under a second sun | still differs (asserted) |
| Combined biome tint (red vs green foliage) on PBR | mean diff **27.05**; block is in the PBR bucket |

All prior material-response tests (isolated metalness/roughness/emissive/normal)
still pass under the default lighting, proving the BRDF was preserved.

Suite result: **188 workspace tests pass**; with `BREAD_SAMPLES_DIR`, all **7**
samples-gated tests execute (including the 15-document lighting parser).

---

## 4. Performance (measured separately)

- CPU mesh build, full 4-section fixture island: **35.97 ms debug host /
  4.17 ms release host**.
- Mesh-store upload: **343,080 bytes** for 4 sections (exact).
- PBR data atlases: **131,072 bytes** (2 × 128×128 RGBA8).
- Lighting uniform: **80 bytes**, written only when lighting changes.
- Shader variants: **0 added** (still four fragment entries).
- AVD (x86_64, SwiftShader): harness **4/4 PASS (14 s)**; steady **12.6–13.9 fps**,
  7 draw calls, 11,436 verts, 5,718 tris. Logs show the resolved lighting and
  `shader_samples_pbr=true`. **SwiftShader numbers are not hardware GPU
  performance.** (An earlier harness screenshot was black while frames advanced:
  emulator display sleep, not an engine fault; after wake, 4/4 passed.)

---

## 5. Limitations

1. BREAD light units are normalized, not lux; no official conversion exists.
2. No day/night animation, orbital sun path, moon, or flash implementation;
   the representation is extensible to them.
3. No shadows, AO, sky probe, indoor exposure, or sky rendering. Ambient is a
   constant plus a constant specular environment stand-in.
4. Official `emissive.desaturation` and `sky.intensity` semantics are
   implemented, but Bedrock’s exact tonemapping and BRDF remain unknown; no
   parity is claimed.
5. Biome lighting overrides (`nether`/`end` ambient, biome lighting
   identifiers) are parsed as evidence but not applied to the renderer.
6. The combined tint+PBR path uses BREAD-authored tint slots; face assignment
   remains inferred (ADR-0007).
7. ARM64 hardware validation is **NOT VERIFIED**.
