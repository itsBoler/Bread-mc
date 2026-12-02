# Dynamic Shadows — Blocker Report & Bounded Plan (Phase 5f-1)

**Date:** 2026-11-15
**Status:** BLOCKED for a single-turn implementation — requires a core render-contract change. No shadow code shipped (tree clean). Not a requirement removal; a scoping/sequencing decision per the task's "stop and report the blocker" clause.

## 1. Why this is a blocker (audited integration points)
Implementing directional shadows correctly requires changing the **shared render contract**, not just adding a utility:
1. **Shared camera bind-group layout** (`material.rs::camera_layout`, bindings 0/1) is used by **every** material pipeline (opaque/cutout/PBR/sky/translucent). Shadow sampling needs a depth texture + comparison sampler; adding them (bindings 2/3) forces every pipeline to bind a group or the draw fails.
2. **CameraUniform** is uploaded once via `set_camera(vp)`; shadow mapping needs a **light-space VP** derived from `sun.direction` (lighting) + a stabilized coverage center (camera). Threading this through the camera upload changes `set_camera`/upload flow used by all draws.
3. A **depth-only shadow pipeline** (no color target, `Depth32Float`, depth-write) and a **second render pass** before the main pass are new core structures.
4. **Receiver shaders** (`fs_opaque`/`fs_cutout`/PBR) must sample the shadow map without disturbing AO (`tint.a`), block light, or skylight, and without double-applying ambient.
5. **Stabilization** (texel-snap of the light matrix) is required to avoid shimmer; this is new matrix logic.

Doing this partially would leave the renderer half-migrated and risk the 47 goldens — exactly the "silently expanding" failure mode to avoid.

## 2. Bounded split (each independently verifiable)
- **5f-1a — Shadow resources + light matrix + depth pass (no receivers):** add `Depth32Float` 1024² shadow texture/view/comparison sampler to `RenderWorld`; compute a deterministic, texel-snapped orthographic light VP from `sun.direction` + camera; add a depth-only pipeline; render opaque+cutout casters into the shadow map. Tests: light-matrix determinism, coverage, stabilization, caster pass, fallback. Goldens: unchanged (no receiver change yet). No shared-layout change required if the shadow pass uses its own bind group.
- **5f-1b — Receiver integration:** extend the camera layout/uniform with the shadow map + light VP; sample with PCF in opaque/cutout/PBR; bias/acne/peter-panning tests; `shadows_*` goldens (lit/shadowed); translucent/water receive-only documented; disabled fallback preserved.

## 3. Risk assessment
- **Correctness risk:** medium — shared-layout change touches all pipelines; mitigated by splitting and keeping goldens green at each step.
- **Perf risk:** unknown until measured; host/AVD only; **physical ARM64 NOT VERIFIED**.
- **Fallback:** config flag + capability check; no silent black.

## 4. Recommendation
Proceed with **5f-1a** next (self-contained, no shared-layout change), then **5f-1b**. This keeps each step bounded and the renderer always green. Bedrock shadow parity remains **UNKNOWN** (no reference).