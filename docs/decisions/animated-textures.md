# ADR-0013 — Animated block textures (Phase 5, slice 7)

**Date:** 2026-11-14 → follow-up completed 2026-12-03
**Status:** ACCEPTED (engine + tests + goldens; Android path compiles; x86_64 APK built, installed, launched, rendered on AVD; isolated S7 scene fixture added; ARM64 hardware NOT VERIFIED)
**Scope:** Static block texture animation driven by `flipbook_textures.json`. No water/lava animation, no translucency, no atmospheric/sky changes. Fluid animation (water/lava) is validated host-side as texture animation only; no invented fluid movement/refraction/simulation.

---

## 1. Evidence

Official `textures/flipbook_textures.json` (samples v1.26.60.5):

- **83** block flipbook entries; fields: `flipbook_texture` (83), `atlas_tile` (83),
  `frames` (42), `ticks_per_frame` (72), `blend_frames` (18 — all `false`),
  `replicate` (2: `flowing_water_grey`, `flowing_lava`),
  `atlas_index` (28), `atlas_tile_variant` (27 — equal to `atlas_index` except
  `firefly_bush` which has `atlas_index: 1` and no variant).
- Frame counts vary (1, 3, 4, 12, 18–22, 32); `ticks_per_frame` ranges 1–300.
- `fire_0` has a 32-frame explicit permutation; `magma` uses 10 ticks/frame.
- Ticks omitted on 11 entries → BREAD defaults to 1 (**INFERRED**).
- `blend_frames` omitted → BREAD treats as hard-switch (**deviation from the
  community schema default of `true`; documented limitation, pending client
  verification**). No vanilla entry sets `blend_frames: true`.

See `docs/audit/flipbook-field-audit.md` for the field-by-field audit, which
distinguishes six support stages per field: parsed → semantically supported →
catalog entry accepted → variant resolved → variant actually rendered → blend
rendered. `blend_frames` is **parsed but not rendered** (hard-switch only), and
multi-variant entries > 0 are **skipped with an explicit `UnpackedVariant`
diagnosis** rather than silently animated.

The current atlas builder already slices strips into `base#0..N-1`; before this
slice, block art looked up only `base`, so strip textures fell back to `missing`.
The base-tile lookup now resolves `base → base#0`, preserving the atlas layout.

---

## 2. Field semantics and current BREAD behavior

| Field | Vanilla examples | Effect | BREAD behavior | Status |
|-------|------------------|--------|----------------|--------|
| `flipbook_texture` | `textures/blocks/water_still_grey` | Source strip PNG | Loaded + classified into frame slots | Implemented |
| `atlas_tile` | `still_water_grey` | Destination tile in the atlas | Animates `base#0` slot (variant 0) | Implemented |
| `frames` | `[16..31,0..15]` (`fire_0`) | Explicit display order (source slot indices) | Preserved explicitly; indices validated against actual strip slots; out-of-range → skipped + diagnosed | Implemented |
| `ticks_per_frame` | `2` (water), `16` (still lava), `10` (lava/magma) | Ticks each display frame is held | `frame = (tick / ticks) % order.len()`; omitted = 1 (**INFERRED**) | Implemented |
| `blend_frames` | all `false` in vanilla | Cross-fade between adjacent frames within the hold interval | **Parsed but not rendered**: explicit `true` accepted, hard-switch used (`COMMUNITY_DOCUMENTED` default conflict unresolved); omitted = hard-switch | Parsed only |
| `replicate` | `2` (flowing water/lava) | Pixel-size factor; each retained pixel expanded to N×N block | Parsed, validated power-of-two (2..16), pixelated + regenerated mips; factor > frame → skipped + diagnosed | Implemented |
| `atlas_index` / `atlas_tile_variant` | `0..7` (`bubble_column_outer`) | Texture-array index / block-variation index | Equal values required; variant 0 resolved and animated; variant > 0 skipped + diagnosed as unpacked | Variant 0 implemented |

`replicate` is treated as documented pixel-size replication (decimate then
expand), **not** fluid behavior. `blend_frames`, multi-variant rendering,
fluid animation and PBR-layer animation remain intentionally out of scope.

---

## 2a. Clock (visual timing)

- Authority: a dedicated fixed 20 Hz **visual** tick, not the simulation clock.
- No frame-rate dependence: a 60 fps and a 10 fps render loop advance the same
  number of ticks for the same elapsed real time.
- Stall handling: a single long suspension/break is clamped to a 250 ms catch-up
  cap instead of being replayed as a burst; sub-tick time is discarded on
  pause/resume via `VisualTickClock::discard_pending()`/`reset()`.
- Deterministic: `VisualTickClock` is host unit-tested (fixed rate, stall clamp,
  pause discard, reset).
- Intentional Bedrock timing differences are documented as a limitation; the
  visual clock is explicitly **not** authoritative simulation state.

---

## 3. Architecture

- `bread-resources::flipbook` parses and validates official metadata; every
  declared entry is retained (`len()` counts all 83 entries, `variant_count()`
  counts the 19 extra variants); `get()` resolves variant 0 (or the first
  declared variant when variant 0 is absent).
- `AnimationCatalog` captures each animated tile's frames **and all mip levels**
  from the CPU atlas at startup. The full atlas is not retained.
- Validation is explicit: static tiles, missing atlas tiles, unpacked variants
  (variant > 0), out-of-range frame indices, `replicate` larger than the frame,
  duplicate destinations, and invalid frame geometry are recorded in
  `AnimationCatalog::skipped()` with an `AnimationSkipReason` — never silently
  approximated.
- `AtlasAnimator` selects `frame = (tick / ticks_per_frame) % order.len()` and,
  only when the visible state changes, writes that frame's pixels into the
  **frame-0 atlas slot** at every mip level using `queue.write_texture`.
- `AtlasAnimator::replacing(catalog)` forces a full re-upload on the next tick,
  so a resource reload can never retain stale pixels/tile mappings from the old
  catalog.
- Mesh UVs continue to point at frame 0, so **no vertex attribute, shader,
  pipeline, draw call or mesh rebuild changes**. UVs, AO, tint, PBR, fog and
  lighting are untouched.
- The animation clock is an explicit tick supplied by the caller. Host tests use
  fixed ticks; Android advances the visual 20 Hz clock independent of simulation,
  discarding pending time on pause/resume.
- Existing fixture atlas/table/world are unchanged; the animated showcase uses a
  dedicated BREAD-authored atlas/table. Existing goldens are pixel-identical.

### Deferred (parsed, not rendered)

`blend_frames` rendering, multi-variant rendering (variants > 0), fluid
animation (water/lava), and PBR-layer animation (albedo animates, MER/normal
stay static if used).

---

## 4. Validation

- Flipbook parser unit tests: 83 entries retained, 19 variants, variant-0
  resolution, `replicate` power-of-two validation, conflicting
  `atlas_index`/`atlas_tile_variant` rejected, out-of-range/invalid ticks and
  frames rejected.
- Samples-gated parser test: all 83 official entries parse; `bubble_column_outer`
  variant 0 resolved; `flowing_water_grey`/`flowing_lava` replicate = 2;
  `still_lava` ticks = 16; `flowing_lava` ticks = 10.
- Samples-gated GPU test (real vanilla strips `water_still_grey`,
  `water_flow_grey`, `lava_still`, `lava_flow`): frame counts match actual strip
  geometry (32/32/32/16); only changed frames upload; two replicate clips convert
  on first update (10,880 bytes); ~1 s of animation never approaches a full
  atlas rewrite.
- Catalog tests: multiple independent clips with independent timing/explicit
  order; static/invalid/out-of-range/unpacked/duplicate diagnostics;
  deterministic repeated builds; blend phase without changing frame order;
  `replicate` pixelation; mip chain box filtering.
- GPU readback tests: frame-0 tile equals the selected source frame at all mips;
  no upload when the frame is unchanged; **1,360 bytes** per changed 16×16 tile
  across 4 mips; **5,440 bytes** per changed 32×32 tile across 4 mips;
  incremental uploads never approach a full-atlas write; replacement catalog
  re-uploads every clip; mismatched atlas size/mip count rejected before upload.
- Goldens: `animated_tick0_320x180.png` and `animated_tick4_320x180.png`;
  tiles change; mean diff **6.96**; repeated tick renders identical.
- No mesh rebuild, no draw-call/vertex format change (24-byte vertex).
- All 22 prior goldens unchanged; golden suite **25/25**.
- Workspace tests pass; samples-gated tests pass; Clippy/formatting clean.
- Android builds: arm64/x86_64 **compile**; x86_64 APK **built, installed,
  launched, and rendered** on the x86_64 AVD (SwiftShader software rendering).
  **40-file** BREAD-only asset audit; clean-room reproducible. The APK ships the
  isolated **S7 validation scene** (`assets/fixtures/s7/`) selected by a
  `<data_dir>/bread.scene` marker file containing `s7`, so normal gameplay and
  prior goldens are untouched.
- **APK validation: VERIFIED (x86_64 only)** — BREAD APK (`com.bread.engine`)
  built with `scripts/build-android.sh x86_64`, installed via adb, launched via
  `am start`, renderer initialized (atlas packed, PBR texture sets decoded),
  frames presented (frame counter advancing, draw calls > 0), player state
  restored. **ARM64 APK not built/installed.**
- **AVD validation: VERIFIED (x86_64 only)** — BREAD APK ran on the
  `bread_test` AVD (Pixel 5, API 34, SwiftShader), renderer bootstrapped,
  frame counter advanced (45→147+ frames), 11 draw calls, 11,436 verts,
  6,054 tris, player at spawn, no FATAL/crash/panic in logcat.
- **Physical ARM64 validation: NOT VERIFIED** — separate standing requirement;
  x86_64 AVD/SwiftShader is not hardware performance and cannot substitute for
  physical ARM64.

---

## 5. Limitations

1. Only single-variant, hard-switch animations are rendered; `blend_frames`
   rendering and multi-variant tiles (variants > 0) are parsed and deferred.
2. Fluid animations are **texture animation only** (water/lava strips validated
   host-side); no invented fluid movement, refraction, or simulation. The
   authoritative fluid simulation remains separate.
3. No PBR-layer animation.
4. `blend_frames` omitted is treated as hard-switch, a documented deviation from
   the community schema default of `true` (conflict between Blockception/Bedrock
   Wiki/Anvil vs 9minecraft unresolved).
5. Bedrock visual/behavioral parity is **UNKNOWN** (no licensed Bedrock
   reference screenshots/device comparison); no false claims made.
6. Arm64 hardware validation remains **NOT VERIFIED** (AVD/SwiftShader only;
   separate standing requirement).
