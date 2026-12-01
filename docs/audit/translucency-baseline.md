# Generic Translucent Rendering Baseline — Design (Phase 5d-3 preparation)

**Date:** 2026-11-15
**Status:** PREPARATION — design + loader fixture only. The translucent pass is the next milestone; water is a separate later milestone.
**Evidence:** BREAD-defined design; no Bedrock reference. Physical ARM64 performance NOT VERIFIED.

---

## 1. Current pass state (audited)
- Passes: opaque → cutout → pbr-opaque → pbr-cutout → sky → items → HUD.
- Opaque: `depth_write=true`, `Less`, blend REPLACE.
- Cutout: `depth_write=false`, `Equal`, blend REPLACE (alpha-discard in shader).
- Sky: `Always`, no depth write.
- `BlockMaterial::Translucent` is **accepted by the loader** but currently maps to the cutout path (no blending). No translucent material, pass, or sorting exists.

## 2. Proposed generic translucent baseline
- **New material** `MATERIAL_TRANSLUCENT`: blend `SRC_ALPHA / ONE_MINUS_SRC_ALPHA`, `depth_write=false`, `depth_compare=Less`. No shader variant needed beyond alpha output (reuse `fs_cutout` without discard, or a `fs_translucent`).
- **Pass order:** after all opaque/cutout/pbr and sky, before items/HUD. Translucent must see the opaque depth buffer (depth test `Less`, no write) so opaque occludes it correctly.
- **Depth-write policy:** **off** — multiple translucent surfaces must all contribute; writing depth would drop later surfaces.
- **Blend/alpha:** straight-alpha `src.rgb*src.a + dst.rgb*(1-src.a)`; alpha accumulates for overlapping surfaces.
- **Sorting unit:** **per section**, back-to-front by camera distance (squared distance from camera to section AABB center). Rationale: chunk-center sorting is insufficient for translucent surfaces in different sections that overlap in screen space; per-section is the smallest unit that maps to a draw call. **Limitation:** translucent quads *within one section* are drawn in mesh order, not sorted — acceptable for the baseline, documented; per-quad sorting is future work.
- **Cross-chunk ordering:** sections sorted globally by distance, so cross-chunk back-to-front holds at section granularity; per-quad cross-chunk overlap remains a limitation.
- **Determinism:** sort key = `(distance², section.x, section.y, section.z)` total order; stable across runs/load orders.

## 3. Correctness constraints (before water)
- Do not change opaque/cutout depth or blend behavior.
- Overlapping translucent surfaces (different sections) must blend in back-to-front order — test with two overlapping translucent quads/cubes and a golden.
- Determinism: identical world → identical draw order → identical pixels.

## 4. Implementation blockers vs hardware blockers
- **Implementation (host/AVD-verifiable):** translucent material + pipeline, per-section translucent buffers, back-to-front section sort, translucent draw pass, overlapping-surface golden.
- **Hardware (physical ARM64 only):** overdraw/blend cost, MSAA/precision, real GPU driver behavior — **NOT VERIFIED**.

## 5. Water (separate later milestone)
- Inspect actual water assets/states first; do not assume a full cube is correct (surface should be lowered/at sea level).
- Keep water geometry, material, pass order, and world-state behavior separate from the generic baseline.

## 6. Fixture readiness (this milestone)
- `bread:translucent` fixture block added (material `translucent`, loader-accepted) so the resource path is ready; it currently renders via the cutout path until the translucent pass lands.