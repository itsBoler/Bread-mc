# Flipbook field-by-field audit (`textures/flipbook_textures.json`)

**Source:** Bedrock samples v1.26.60.5 `resource_pack/textures/flipbook_textures.json`
(83 entries; 64 unique tiles + 19 extra variants).
**Evidence classes:** VERIFIED_IMPLEMENTATION, VERIFIED_BEDROCK (none),
COMMUNITY_DOCUMENTED, INFERRED/BREAD-defined, UNKNOWN, BLOCKED.

## S7 completion matrix — six-stage distinction

For every flipbook field, BREAD's support is tracked through six increasingly
narrow stages. A checkmark at a later stage implies all earlier stages, but
the reverse does **not** hold — in particular, "parsed" never implies
"rendered."

| Stage | Meaning |
|-------|---------|
| **Parsed** | The field is read from JSON without a parse error; its value is stored on `FlipbookEntry`. |
| **Semantically supported** | BREAD assigns the field a defined meaning and documents the semantics (even if the meaning is "use default / ignore"). |
| **Catalog entry accepted** | `AnimationCatalog::from_flipbooks` keeps the entry as a runnable clip (vs. skipping it with a diagnosed reason). |
| **Variant resolved** | `atlas_index`/`atlas_tile_variant` map to a single variant index used for atlas-tile lookup. |
| **Variant actually rendered** | The variant's pixels are written to the GPU atlas and visible in a frame. |
| **Blend rendered** | `blend_frames=true` produces cross-faded frame transitions (vs. hard-switch). |

---

## Per-field matrix

| Field | Parsed | Semantically supported | Catalog entry accepted | Variant resolved | Variant rendered | Blend rendered | Status / evidence class |
|-------|--------|------------------------|------------------------|------------------|------------------|----------------|-------------------------|
| `flipbook_texture` | ✅ | ✅ (source strip PNG) | ✅ | n/a | n/a | n/a | VERIFIED_IMPLEMENTATION |
| `atlas_tile` | ✅ | ✅ (destination tile key) | ✅ (variant 0) | ✅ (variant 0 / first declared) | ✅ (variant 0 only) | n/a | VERIFIED_IMPLEMENTATION |
| `frames` | ✅ | ✅ (explicit display order) | ✅ (validated indices) | n/a | n/a | n/a | VERIFIED_IMPLEMENTATION |
| `ticks_per_frame` | ✅ | ✅ (ticks per display frame) | ✅ (default 1 when omitted) | n/a | n/a | n/a | VERIFIED_IMPLEMENTATION; default INFERRED |
| `blend_frames` | ✅ | ⚠️ parsed as hard-switch default | ✅ | n/a | n/a | ❌ **NOT rendered** | Parsed only; COMMUNITY_DOCUMENTED; rendering BLOCKED |
| `replicate` | ✅ | ✅ (pixel-size factor) | ✅ (validated 2..16) | n/a | n/a | n/a | VERIFIED_IMPLEMENTATION; transform semantics INFERRED |
| `atlas_index` | ✅ | ✅ (terrain texture-array index) | ✅ (variant 0 only) | ✅ (must equal `atlas_tile_variant`) | ✅ (variant 0 only) | n/a | VERIFIED_IMPLEMENTATION (variant 0) |
| `atlas_tile_variant` | ✅ | ✅ (block variation index) | ✅ (variant 0 only) | ✅ (must equal `atlas_index`) | ✅ (variant 0 only) | n/a | VERIFIED_IMPLEMENTATION (variant 0) |

Key: ✅ = done at this stage · ❌ = not done · ⚠️ = done but with a documented caveat · n/a = not applicable to this field.

### `blend_frames` — explicitly NOT full compatibility

- **Parsed:** ✅ read and stored on `FlipbookEntry.blend_frames`.
- **Semantically supported:** ⚠️ BREAD treats it as a hard-switch default; omitted or explicit values do not change rendering.
- **Catalog entry accepted:** ✅ clips are still created.
- **Blend rendered:** ❌ **NOT rendered.** Every clip uses hard-switch frame selection (`frame = (tick / ticks_per_frame) % order.len()`); no cross-fade between adjacent frames is ever produced.
- **Rationale:** the community default is conflicted (Blockception / Bedrock Wiki / Anvil say `true`; 9minecraft says `false`), and **no vanilla entry sets `blend_frames: true`** (all 18 are `false`). BREAD therefore does not promote omitted `blend_frames` to a rendering behavior. Explicit `true` is accepted but ignored at render time. Rendering it is deferred pending client verification.

This means **`blend_frames=true` must not be represented anywhere as full compatibility.** It is parsed, accepted, and hard-switched.

### Multi-variant entries — explicitly reported, not silent

- `atlas_index` / `atlas_tile_variant` are parsed and must agree when both present (conflicting values → parse error).
- `variant_index()` resolves to `atlas_tile_variant` else `atlas_index` else 0.
- **Variant 0:** resolved and rendered (the atlas packs the first declared texture variant).
- **Variant > 0:** the catalog entry is **not** accepted as a runnable clip; it is skipped with reason `UnpackedVariant` and recorded in `AnimationCatalog::skipped()`. The skip is explicit and diagnosed — never silently animated from the wrong pixels.

### Entries BREAD skips (and why), from the 83 official entries

| atlas_tile | variant | Skip reason | Stage reached |
|------------|---------|-------------|---------------|
| every 1-frame tile (no `frames`, single-slot strip) | 0 | `Static` | parsed + accepted as catalog input, then skipped (no animation) |
| `bubble_column_outer` | 1..7 | `UnpackedVariant` | parsed + variant resolved, but not accepted as a clip |
| `bubble_column_up_top` | 1..3 | `UnpackedVariant` | parsed + variant resolved, but not accepted as a clip |
| kelp/seagrass entries referencing absent PNGs | 0 | `MissingTile` | parsed; atlas tile missing → skipped |

## Validation status

- **APK validation:** VERIFIED (x86_64 only) — BREAD APK (`com.bread.engine`)
  built with `scripts/build-android.sh x86_64`, installed via adb, launched via
  `am start`, renderer initialized (atlas packed, PBR texture sets decoded),
  frames presented (frame counter advancing, draw calls > 0), player state
  restored. **ARM64 APK not built/installed.**
- **AVD validation:** VERIFIED (x86_64 only) — BREAD APK ran on the
  `bread_test` AVD (Pixel 5, API 34, SwiftShader), renderer bootstrapped,
  frame counter advanced (45→147+ frames), 11 draw calls, 11,436 verts,
  6,054 tris, player at spawn, no FATAL/crash/panic in logcat.
- **Physical ARM64 validation:** NOT VERIFIED — separate standing requirement;
  x86_64 AVD/SwiftShader is not hardware performance and cannot substitute for
  physical ARM64.
- Host (x86_64) validation: VERIFIED — parser/catalog/GPU unit tests, samples-gated GPU tests on real vanilla water/lava strips, golden pairs, workspace tests, Clippy/fmt all pass.

## Required tests / work (tracked in ADR-0013)

- [x] Parser: 83 entries, 19 variants, variant-0 resolution, replicate validation, conflicting index/variant rejected.
- [x] Samples-gated: `bubble_column_outer` variant 0, `flowing_water_grey`/`flowing_lava` replicate = 2, `still_lava` ticks = 16, `flowing_lava` ticks = 10.
- [x] GPU (samples): real `water_still_grey`/`water_flow_grey`/`lava_still`/`lava_flow` strips; frame counts match geometry; incremental upload; no full-atlas rewrite.
- [ ] `blend_frames` rendering (blocked on community-default conflict + client verification).
- [ ] Variant > 0 rendering (blocked on atlas multi-variant packing).
- [ ] Fluid movement/refraction/simulation (out of scope; texture animation only).
