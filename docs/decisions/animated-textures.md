# ADR-0013 — Animated block textures (Phase 5, slice 7)

**Date:** 2026-11-14
**Status:** ACCEPTED (engine + tests + goldens; Android path compiles; ARM64 hardware NOT VERIFIED)
**Scope:** Static block texture animation. No water/lava animation, no translucency,
no atmospheric/sky changes.

---

## 1. Evidence

Official `textures/flipbook_textures.json` (samples v1.26.60.5):

- **83** block flipbook entries; fields: `flipbook_texture` (83), `atlas_tile` (83),
  `frames` (42), `ticks_per_frame` (72), `blend_frames` (18), `replicate` (2),
  `atlas_index` (28), `atlas_tile_variant` (27).
- Frame counts vary (1, 3, 4, 12, 18–22, 32); `ticks_per_frame` ranges 1–300.
- `fire_0` has a 32-frame explicit permutation; `magma` uses 10 ticks/frame.
- Ticks omitted on 11 entries → BREAD defaults to 1 (**INFERRED**).

The current atlas builder already slices strips into `base#0..N-1`; before this
slice, block art looked up only `base`, so strip textures fell back to `missing`.
The base-tile lookup now resolves `base → base#0`, preserving the atlas layout.

---

## 2. Architecture

- `bread-resources::flipbook` parses official metadata (frames order,
  ticks/frame, blend/replicate/variant fields retained for future work).
- `AnimationCatalog` captures each animated tile's frames **and all mip levels**
  from the CPU atlas at startup. The full atlas is not retained.
- `AtlasAnimator` selects `frame = (tick / ticks_per_frame) % frame_order.len()`
  and, only when the frame changes, writes that frame's pixels into the
  **frame-0 atlas slot** at every mip level using `queue.write_texture`.
- Mesh UVs continue to point at frame 0, so **no vertex attribute, shader,
  pipeline, draw call or mesh rebuild changes**. UVs, AO, tint, PBR, fog and
  lighting are untouched.
- The animation clock is an explicit tick supplied by the caller. Host tests use
  fixed ticks; Android advances a visual 20 Hz clock independent of simulation.
- Existing fixture atlas/table/world are unchanged; the animated showcase uses a
  dedicated BREAD-authored atlas/table. Existing 22 goldens are pixel-identical.

### Deferred (parsed, not rendered)

`blend_frames`, `replicate`, multi-variant tiles (`atlas_index`/
`atlas_tile_variant`), fluid animation (water/lava), and PBR-layer animation
(albedo animates, MER/normal stay static if used).

---

## 3. Validation

- Samples parser: **83** entries (unique + variants), `fire_0` 32 frames,
  `magma` ticks=10, blend/replicate fields.
- Deterministic frame selection: ticks 0→frame0, 2→frame1, 4→frame2, 8→frame0.
- GPU readback: frame-0 tile equals the selected source frame; no upload when
  the frame is unchanged; **1,360 bytes** uploaded per changed 16×16 tile across
  4 mips.
- Goldens: `animated_tick0_320x180.png` and `animated_tick4_320x180.png`;
  tiles change red→green; mean diff **6.96**; repeated tick renders identical.
- No mesh rebuild, no draw-call/vertex format change (24-byte vertex).
- All 22 prior goldens unchanged; golden suite **25/25**.
- Workspace tests **235/235**; samples-gated **10/10** including the flipbook
  parser; Clippy/formatting clean.
- Android builds: arm64/x86_64 succeed; **40-file** BREAD-only asset audit;
  clean-room reproducible (arm64 `d922eee4…`, x86_64 `47a7c8af…`).
- AVD harness **4/4 PASS (18 s)**; 8 draw calls, 11,436 verts, 5,718 tris.
  Animation is not placed in the AVD fixture scene (prior visuals unchanged);
  engine path and host goldens validate the feature. SwiftShader is not hardware
  performance; **ARM64 hardware NOT VERIFIED**.

---

## 4. Limitations

1. Only single-variant, hard-switch animations are rendered; blend/replicate and
   multi-variant atlas tiles are parsed and deferred.
2. The APK fixture atlas does not include the animated showcase tile (to keep all
   prior goldens and AVD visuals unchanged); the engine path is host-validated and
   ready for resource packs that provide animation strips.
3. Fluid animations are not enabled (water/lava remain out of scope).
4. No PBR-layer animation.
5. Arm64 hardware validation remains **NOT VERIFIED**.
