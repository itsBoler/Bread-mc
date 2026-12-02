# Water Resource & Geometry Audit (Phase 5e-1 follow-up, Part B)

**Date:** 2026-11-15
**Status:** AUDIT / DESIGN ONLY — water is the next separate milestone. No water implemented.
**Evidence:** resource facts are VERIFIED_IMPLEMENTATION (inspected from the supplied pack); geometry/behavior design is BREAD-defined / INFERRED; Bedrock water parity UNKNOWN.

---

## 1. Resource inventory (supplied `bedrock-samples-main/resource_pack`)

### Blocks (`blocks.json`)
- `water`: textures `{ up: still_water_grey, down: still_water_grey, side: flowing_water_grey }`.
- `flowing_water`: same texture mapping.
- `waterlily`: separate (plant), not water body.
- No geometry/model or fluid-simulation data in `blocks.json` (textures only).

### Textures / texture sets (`textures/blocks/`)
- `water_still_grey.texture_set.json`: color `water_still_grey`, MER `water_still_grey_mers`, normal `water_still_grey_normal`.
- `water_flow.texture_set.json`: color `water_flow`, MER `water_flow_mers`.
- `water_placeholder`, `cauldron_water*` also present.
- Alpha comes from the PNG (translucent); texture sets carry no explicit alpha constant.
- MER = (metalness, emissive, roughness, subsurface); subsurface channel present for water.

### Animation
- No flipbook/mcmeta animation metadata found for water in the pack (flow is texture-based, not frame-animated here). BREAD flipbook library exists but water has no frames supplied.

### Provenance / licensing
- Assets are the project-supplied Bedrock samples; governed by `docs/asset-inventory.md` (owner-supplied, not BREAD-authored). BREAD ships only synthetic fixtures in APKs; samples are dev-only references.

## 2. What has reference evidence vs BREAD-defined
- **Reference (pack) evidence:** water block ids, face texture mapping (still up/down, flow side), MER/normal texture sets, translucency via PNG alpha.
- **BREAD-defined / INFERRED:** surface lowering, side/boundary geometry, sorting, pass integration, animation choice, any fluid behavior.
- **UNKNOWN:** exact Bedrock water surface height, flow animation timing, transparency sorting, underwater fog — no live reference.

## 3. Proposed water design (separate milestone, not implemented)
- **Geometry:** water is NOT a full cube. Top surface lowered (~14/16) when the cell above is not water; full-height sides only where adjacent to non-water; no bottom face against solid. Per-state geometry via `special_boxes`/a water geometry path (BREAD-defined).
- **Material:** dedicated water material reusing the translucent pipeline (straight alpha, depth_write off, Less); color from `water_still`/`water_flow` tiles; MER/normal optional (PBR water later). Alpha from texture.
- **Pass integration:** reuse the generic translucent pass; water sections sorted per-section back-to-front with other translucent (limitations unchanged).
- **Depth/sorting:** depth-test against opaque, no depth write; per-section order; within/cross-chunk per-quad limits documented.
- **Chunk boundaries:** side faces emitted only against non-water neighbours (needs neighbour queries, like cutout); deterministic.
- **Mesh invalidation:** water state changes mark sections dirty (existing notify_changed); flow state changes likewise.
- **Resource loading/errors:** water tiles resolved via atlas; missing tiles → substitution warning (existing path); no new deps.
- **Scope guard:** rendering only; no fluid movement/spread/gameplay unless the PRD explicitly requires it (it does not for this scope).

## 4. Blockers
- Implementation (host/AVD-verifiable): water geometry path, material, pass reuse, neighbour-aware side emission, golden.
- Hardware (physical ARM64 only): overdraw/blend/translucency performance — NOT VERIFIED.