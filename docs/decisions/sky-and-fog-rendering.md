# ADR-0009 — Sky and fog rendering (Phase 5, slice 4)

**Date:** 2026-11-14
**Status:** ACCEPTED (host tests + samples environment ingestion + goldens + AVD harness; ARM64 hardware NOT VERIFIED)
**Scope:** Phase 5 slice 4. Water and general translucent rendering are **not started**.

This slice adds a deterministic sky pass and distance fog on top of the
validated world-lighting uniform. World state remains authoritative and is
never consulted by the sky pass.

---

## 1. Sky rendering

### Representation (data, not shader constants)

`WorldLighting.sky: SkyLighting`:

```text
zenith (linear RGB) + horizon (linear RGB) + sun-glow colour (linear)
glow_intensity, glow_power
```

BREAD fixture source (`lighting.json`, sRGB hex): zenith `#5B87C8`, horizon
`#BFD7F0`, glow `#FFF2D0`, intensity 0.35, power 48. The renderer linearizes
sRGB once on the CPU. `WorldLighting::default()` uses the same values, so the
AVD and host use one path.

### Rendering

- A new `sky` pipeline draws one fullscreen triangle before world geometry.
  It has no vertex buffer, writes no depth (`depth_compare: Always`,
  `depth_write_enabled: false`), and is never fogged.
- The fragment reconstructs a world-space ray with
  `camera.inv_view_proj` and blends horizon → zenith by view elevation,
  adding a configurable sun glow and a small sun disk.
- The sky is **independent of authoritative world state** (no world/mesh
  access). It uses camera + lighting uniforms only.
- No per-scene shader variants: one pipeline, one uniform.

### Evidence

| Claim | Class |
|---|---|
| 17 `minecraft:atmosphere_settings` documents carry keyframed `sky_zenith_color`/`sky_horizon_color` plus horizon blend stops, rayleigh/mie strengths and sun-glare shape | VERIFIED_OFFICIAL |
| 3 client biomes define a fixed `minecraft:sky_color`; 88 define an atmosphere identifier | VERIFIED_IMPLEMENTATION (measured) |
| Bedrock’s atmospheric scattering equations, tonemapping and sun-disk model | **UNKNOWN** |
| BREAD’s gradient exponent (0.45), glow power, sun disk and linearization | **INFERRED / BREAD-specific** |

No Bedrock sky parity is claimed. The official atmosphere parser exists for
evidence ingestion and future validated work.

---

## 2. Fog system

### Representation

`WorldLighting.fog: FogLighting`: linear colour, start, end (world units),
density (0–1, BREAD-defined). Config lives in `lighting.json`; no fog
constants remain in shaders.

### Rendering

- Fog is applied in all four world fragment entries (classic opaque/cutout and
  PBR opaque/cutout) with one uniform-driven linear distance blend:
  `factor = clamp((dist − start)/(end − start)) × density`.
- Cutout geometry discards below alpha 0.5 **before** fog, so silhouettes are
  preserved.
- The sky pass has no fog; accidental fogging of background/UI (none exists
  yet) is impossible.
- No fog shader variants; the same pipelines handle fog on/off.
- Fog composes with sky/lighting through the same uniform and is written only
  when `WorldLighting` changes.

### Official evidence

| Claim | Class |
|---|---|
| 80 `minecraft:fog_settings` documents: `air` (14), `water` (79), `weather` (13), `lava` (6), `lava_resistance` (6), `powder_snow` (1); fields `fog_start`, `fog_end`, `fog_color`, `render_distance_type`, water `transition_fog` | VERIFIED_IMPLEMENTATION (measured) |
| `fog_start/fog_end` are world distances for `fixed` and fractions of render distance for `render` | COMMUNITY_DOCUMENTED / INFERRED from assets (air fixed 10→96 vs render 0.92→1.0); official Fogs page does not state units |
| Active fog stack, biome averaging and inheritance rules are documented | VERIFIED_OFFICIAL (Fogs page) |
| 89 client biomes reference fog identifiers (`minecraft:plains` → `minecraft:fog_plains`) | VERIFIED_IMPLEMENTATION |
| Bedrock’s exact fog curve, absorption, transition timing and biome-stack evaluation | **UNKNOWN** |

BREAD’s renderer fog is a normalized **linear distance blend**; it does not
implement the Bedrock fog stack or biome averaging. Official fog parsing is an
evidence path, not the runtime source.

---

## 3. Lighting integration

Sky and fog are fields of `WorldLighting`; the GPU layout grew to **10 × vec4
= 160 bytes**:

```text
sun_direction, sun_color, ambient, ambient_specular, emissive,
sky_zenith, sky_horizon, sky_sun_glow, fog_color, fog_params
```

- PBR BRDF and material channels are unchanged; all prior material-response
  tests pass with a black-sky/no-fog baseline.
- One additional draw call for the sky; **no added shader variants**.
- `RenderWorld::set_lighting` remains change-gated; sky/fog updates use the
  same 160-byte write.
- Host and Android share the same `WorldLighting`/pipeline path.

---

## 4. Deterministic validation

New goldens:

| Golden | Purpose |
|---|---|
| `sky_day_320x180.png` | default day sky |
| `sky_dusk_320x180.png` | dusk zenith/horizon/glow |
| `fog_near_320x180.png` | fog 2→12, density 0.85 |
| `fog_far_320x180.png` | fog 30→100, density 0.85 |
| `pbr_fog_320x180.png` | PBR materials through blue fog |
| `fog_cutout_320x180.png` | fog on opaque + cutout geometry |

All prior goldens were regenerated because the sky replaces the flat clear
colour; the geometry/material content is unchanged.

Suite: **205 workspace tests pass**; with `BREAD_SAMPLES_DIR`, all **9**
samples-gated tests execute (including 17 atmosphere + 80 fog documents).

Quantitative checks (all pass):

| Change | Result |
|---|---|
| Day vs dusk sky (sky-only scene) | mean diff **88.67**; identical render on repeat (deterministic) |
| Fog density 0 / 0.3 / 0.6 / 0.9 | mean diff **0.00 / 7.01 / 12.73 / 17.75** (monotonic) |
| Fog colour warm vs cool | mean diff **23.56** |
| Fog on opaque+cutout geometry | content diff **66.08**, silhouette pixel count **3345 → 3345** |
| Fog on sky-only scene | **pixel-identical** (fog never touches sky) |
| PBR material through fog | mean diff **9.00** |
| Fog + changed directional light on PBR | mean diff **115.36** |

---

## 5. Performance (measured separately)

- Sky adds exactly **1 draw call** (no vertex buffer).
- Lighting/sky/fog uniform: **160 bytes**, written only on change.
- CPU 4-section mesh and upload bytes are unchanged from ADR-0008
  (35.97 ms debug / 4.17 ms release; 343,080 upload bytes).
- AVD (x86_64, SwiftShader): harness **4/4 PASS (14 s)**; steady **5.8–7.4 fps**,
  8 draw calls (sky adds one fullscreen draw), 11,436 verts. The drop from the
  slice-3 12.6–13.9 fps is software-rasterizer fill cost for the sky/fog
  fragment work; **SwiftShader numbers are not hardware GPU performance.**
  The sky is drawn last with depth-equal so only background pixels shade.

---

## 6. Limitations

1. Sky is a BREAD gradient + glow/disk, not Bedrock atmospheric scattering;
   no sky parity is claimed.
2. No clouds, stars, moon, sun path, sky lighting probe or time-of-day
   animation.
3. Fog is a linear color blend with BREAD density; no Bedrock fog stack,
   biome averaging, transition timings, weather/water/lava fog, or
   absorption/height fog.
4. Fog ignores weather and is static per frame; it does not affect the sky.
5. Official atmosphere/fog data is parsed as evidence but not converted to
   renderer units (no official conversion exists).
6. No water or general translucent rendering; those remain deferred.
7. ARM64 hardware validation is **NOT VERIFIED**.
