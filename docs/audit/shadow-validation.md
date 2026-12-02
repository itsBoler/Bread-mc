# Shadow Validation & Bias Audit (Phase 5f-1d)

**Date:** 2026-11-15
**Evidence:** VERIFIED_IMPLEMENTATION (BREAD-defined); Bedrock shadow parity **UNKNOWN**; physical ARM64 **NOT VERIFIED**. All perf = host AMD EPYC 7763 (x86_64, Codespace), **Lavapipe software rendering** — not Android GPU results.

## 1. Dedicated goldens (shadows enabled)
- `shadow_acne_flat_320x180.png` — acne on a horizontal receiver (floor + wall).
- `shadow_peterpan_thin_320x180.png` — peter-panning on a thin post.
- `shadow_pcf_edge_320x180.png` — PCF near a coverage transition.
- `shadow_sloped_320x180.png` — sloped/vertical self-shadowing (stairs).
- `translucent_shadows_320x180.png` — translucent receive-only (5f-1c).
Shadows default **off** → all prior goldens unchanged.

## 2. Bias audit
- Formula: `bias = 0.0015 + 2.0 · fwidth(clip.z)`.
- `clip.z` is the **orthographic light-space depth** in `[0,1]` (wgpu `orthographic_rh`), exactly the value the comparison sampler tests (`LessEqual` vs `clip.z - bias`). Correct coordinate.
- `fwidth` computed unconditionally (uniform control flow) to keep derivatives valid.
- **Normal-offset (PBR):** not added — no demonstrated correctness gain over slope-scaled bias in the supported scenes; adding it would be speculative. Kept as an open, evidence-gated item.
- Limitations: constant base + slope may still over/under-bias extreme slopes; acne/peter-panning goldens are visual references, not exhaustive.

## 3. Recompute terminology (distinct)
- **Block-light recompute** = `recompute_region` (3×3 flood) on block edits.
- **Skylight recompute** = `recompute_skylight_region` (per-column sky access + horizontal) on edits/loads.
- **Shadow-map render** = per-frame depth pass into the 1024² map (not a "recompute" of light; no incremental cache). The earlier "per-edit full box recompute" referred to **block/skylight light recompute**, not shadows.

## 4. Performance decomposition (host software, release)
`RECV_COST` (shadows off → on, overhead):
- opaque 320×180: 1.48 → 5.08 (+3.60); 640×360: 4.34 → 10.84 (+6.50)
- cutout 320×180: 4.14 → 10.24 (+6.10); 640×360: 10.60 → 26.38 (+15.79)
- pbr 320×180: 3.18 → 4.75 (+1.57); 640×360: 7.26 → 13.11 (+5.86)
- translucent 320×180: 6.54 → 15.94 (+9.40)
PCF 3×3, shadow tex 1024² Depth32Float (4 MB). Caster draws = opaque+cutout sections. **Not Android GPU / not physical ARM64.**

## 5. Artifacts
- Eliminated (by slope bias): most acne in supported scenes.
- Remaining: extreme-slope over/under-bias, thin-geometry peter-pan, PCF-edge softening — documented, not fully eliminated.