# Sky Rendering Architecture Investigation (Phase 5, proposal)

**Date:** 2026-11-14
**Baseline:** commit `ac9dc50a` (production rendering unchanged)
**Status:** PROPOSAL ACCEPTED — **sky/fog optimization is BLOCKED ON PHYSICAL ARM64 HARDWARE VALIDATION.** No production code or goldens were changed. Cubemap (D) is the primary candidate, gradient LUT (B) the fallback; neither may be implemented until the documented hardware benchmark is run.
**Scope:** Reduce fullscreen sky fragment cost without changing the intended output.
No new atmospheric features, clouds, stars, water, or translucency.

---

## 1. Summary

The slice-5 investigation established that the sky pass, not fog, dominates the
AVD regression. This investigation decomposes that cost and compares candidate
architectures.

Key result: **a zero-arithmetic ("flat") sky still runs at only 10.9 FPS**
(SwiftShader AVD), versus 12.6 FPS with no sky at all. The fullscreen sky pass
has an irreducible ~12 ms fill/depth cost in this scene; all sky shading math
adds roughly another 60 ms. Therefore no fragment-shader rewrite can recover the
full slice-3 frame rate; the realistic ceiling for any fullscreen-based sky is
~10.9 FPS on this software renderer.

**Recommendation:** keep the analytic fullscreen sky as the production
reference. Do not rewrite it based on SwiftShader data. First obtain ARM64
hardware measurements. If the sky remains a measured bottleneck there, the
architecture worth prototyping is a **camera-independent baked sky cubemap plus
a cheap fullscreen blit**; a gradient LUT is a lower-risk fallback; geometry
domes and vertex interpolation are not recommended as the primary path without
proving sun-glow/disk fidelity.

---

## 2. Measurement methodology

All numbers below are from the reference build (`ac9dc50a`) with temporary
shader variants; the production shader and fixture were restored afterwards
(working tree clean). Probe fixtures set **sky enabled, fog disabled** so the
fog contribution is removed.

- Device: x86_64 AVD, Android 14 (API 34), SwiftShader (CPU rasterizer).
- Resolution: 720×1280.
- Scene: BREAD fixture island + PBR row, static camera.
- Procedure: install variant, start app, settle 18 s, average the last 8
  one-second `BREAD-frame` reports (`fps`, `avg_frame_ms`).
- Host reference: `cargo test --release -p bread-render --test performance --
  --nocapture`, lavapipe, 320×180, 12 frames after warm-up, no emulator running.

**Caveat:** SwiftShader is software rendering. These numbers describe the AVD,
not Android GPUs, and must not be used as hardware performance claims. ARM64
hardware performance is **NOT VERIFIED**.

### Measured cost decomposition (AVD, sky/fog isolation)

| Variant | Avg FPS | Avg frame ms |
|---|---|---|
| Sky off, fog off | **12.59** | **71.13** |
| Sky off, fog on | **12.10** | **74.61** |
| Sky on, fog off (reference) | **6.47–6.66** | **136.6–143.4** |
| Sky on, fog on | **6.39** | **145.85** |
| Sky shader, glow+disk removed | **7.67** | **120.09** |
| Sky shader, gradient `pow`→linear | **7.01** | **130.84** |
| Sky shader, flat colour (ray math removed) | **10.90** | **83.22** |
| Exact micro-optimizations (sun normalize removal, disk branch) | **6.65** | **141.60** |

Derived view of the ~72 ms sky cost:

- ~12 ms: fullscreen fill/depth/background raster even for a flat sky.
- ~23 ms: sun block (normalize/dot/glow/disk) — glow+disk removal.
- ~12 ms: gradient `pow` — linear-gradient variant.
- ~25 ms: remaining ray reconstruction, gradient mix, branch/overhead.
- The deltas overlap and are not perfectly additive; runs vary by ±0.5 FPS.

### Host release reference (lavapipe, 320×180)

| Scene | ms/frame |
|---|---|
| Classic, fog off/on | **1.46 / 1.64** |
| PBR, fog off/on | **1.10 / 1.23** |
| Full, fog off/on | **1.61 / 1.71** |
| Sky-only, sky on/off | **1.11 / 0.25** |

Host sky cost ≈0.86 ms at 320×180; fog 0.10–0.18 ms. These are host/software
figures, not GPU measurements.

---

## 3. Architecture comparison

### A. Current analytic fullscreen triangle (reference)

- One pipeline, no vertex buffer, drawn last with depth-equal.
- Per pixel: ray reconstruction, gradient `pow`, sun dot/glow, disk.
- Exact visual reference; works for any camera and sky config.
- Cost: highest fragment arithmetic; measured above.

### B. Fullscreen + gradient lookup (uniform/const LUT)

Replace `pow(up, 0.45)` with a precomputed 32–128 sample table and linear
interpolation; sun block unchanged.

- **Pipelines:** none added; same fullscreen triangle/pipeline.
- **Moving camera:** fully valid.
- **Changing sky:** the gradient exponent is fixed; only horizon/zenith colours
  change (multiply after lookup), so the LUT is static.
- **Visual risk:** piecewise-linear approximation; must prove ≤1 LSB differences
  against the current goldens. 64+ samples with linear interpolation should be
  close, but must be validated, not assumed.
- **Expected gain:** removes the ~12 ms `pow` component; still keeps ray + sun
  block + fill. Best case ~7.0 FPS on this AVD scene, below the 10.9 flat-sky
  ceiling. **Not compelling on SwiftShader; potentially useful on hardware if
  `pow` is the measured bottleneck.**

### C. Geometry-based sky (dome or tessellated fullscreen grid, vertex colours)

Compute the gradient per vertex (CPU or GPU) and interpolate; keep the sun disk
analytically.

- **Pipelines:** replaces the existing sky pipeline; one sky pipeline remains,
  but adds a vertex buffer and a dome/grid mesh. (Not an additional pipeline if
  the current sky pipeline is swapped, but it is a new geometry path.)
- **Moving camera:** a world-direction dome is camera-translation-independent;
  keep it camera-centred or at infinity. Valid.
- **Changing sky:** per-vertex colours recompute on sky/lighting change; cheap.
- **Visual risk:** gradient interpolation is smooth, but the sun glow is a
  narrow lobe (~13° at power 48) and the disk is ~0.5°; a coarse mesh cannot
  represent them. Dense meshing increases vertex cost and still needs an
  analytic disk/glow or a billboard. Golden validation required.
- **Expected gain:** fragment cost approaches the flat-sky floor (~83 ms,
  10.9 FPS) only if the sun is also baked into geometry; with per-pixel sun math
  the gain is partial. High complexity for uncertain fidelity.

### D. Baked sky cubemap + fullscreen blit (recommended candidate for hardware)

Bake the full sky (gradient + glow + disk) into a cubemap (e.g. 256² or 512²
per face) whenever lighting or sky configuration changes. Each frame, draw a
fullscreen triangle that reconstructs the ray and samples the cubemap.

- **Pipelines:** one bake path (can reuse the existing analytic sky shader to
  render the six faces) plus one cheap blit pipeline; one cube render target.
  This is more machinery, but the per-frame fragment shader becomes a single
  cube sample.
- **Moving camera:** fully valid — the cubemap depends on direction and lighting,
  not camera position or orientation.
- **Changing sky:** rebake on sky/lighting changes, not per frame. A dynamic
  time-of-day would rebake each update; the trade-off must be measured. Static
  or slowly changing lighting (current BREAD) is a strong fit.
- **Visual risk:** cube-face seams and sun-disk resolution. 512² faces give
  ~0.35°/texel; keep the analytic disk in the blit if needed. Must pass goldens.
- **Expected gain:** per-frame sky cost approaches flat fill + one texture fetch
  (~85–95 ms, ~10.5–11 FPS on this AVD scene). The fill floor (12 ms over no sky)
  remains.
- **Android/ARM64:** one texture fetch per sky pixel is much cheaper than
  `pow`/glow arithmetic on real mobile GPUs; the cube is ~1.5 MiB at 256² RGBA8.
  This is the architecture most likely to help low-end devices while remaining
  visually exact.

### E. Half-resolution sky + upscale

- Renders sky at reduced resolution; visual risk (banding, blurred sun disk),
  extra target/blit, pipeline cost. **Rejected** under the no-visual-regression
  constraint.

### F. CPU precompute/upload

- Compute sky on CPU each frame and upload; avoids fragment math but adds
  CPU cost and CPU→GPU transfer/synchronization. Contradicts the Android target
  and CPU/GPU separation. **Rejected.**

---

## 4. Visual fidelity analysis

- **Gradient LUT:** error is controlled by table density and interpolation;
  must be validated with a zero/near-zero golden diff. It cannot fix the sun
  block, which is the larger measured component.
- **Geometry dome:** gradient fidelity is good with moderate tessellation, but
  sun-glow/disk fidelity requires either dense geometry (expensive) or analytic
  fragment math (partial savings). Vertex interpolation can also band on a
  smooth sky at 8-bit if tessellation is too coarse.
- **Cubemap:** resolution determines sun-disk quality; 512² faces are
  approximately 0.35° per texel. Gradient is low-frequency and safe. Seamless
  cube sampling must be verified. A golden suite (day/dusk/fog scenes) can
  confirm exactness within the established 8-bit tolerance.
- **Half-res/CPU:** inherently lossy or architecture-inappropriate.

No visual change should be accepted merely to improve a SwiftShader benchmark.

---

## 5. Expected impact and technical limitations

| Architecture | New pipelines/targets | Moving camera | Dynamic lighting | AVD ceiling (this scene) | Visual risk |
|---|---|---|---|---|---|
| A current | none (reference) | yes | yes | 6.5 FPS | none |
| B gradient LUT | none | yes | yes (colours only) | ~7.0 FPS | low–medium |
| C dome/vertex | replaces sky; +vertex buffer | yes | yes | ~10–11 FPS if sun baked; less otherwise | medium–high |
| D cubemap blit | +blit pipeline, +cube target, bake path | yes | rebake on change | ~10.5–11 FPS | medium |
| E half-res | +target/blit | yes | yes | potentially high | high (rejected) |
| F CPU upload | CPU path + transfer | yes | yes | unknown/likely worse | high (rejected) |

Limits:
- The ~12 ms fullscreen fill/depth floor cannot be removed while a sky is drawn.
- SwiftShader’s `pow`/fill behavior is not representative of mobile GPUs.
- Real hardware counters (GPU time, bandwidth, thermal) are unavailable; no
  ARM64 device exists in this environment.
- A cubemap bake adds state and rebake cost that may not pay off under frequent
  lighting updates.
- Any candidate must preserve all 17 goldens (or be proven within the accepted
  tolerance) and pass the AVD harness.

---

## 6. Recommendation

1. **Keep the analytic fullscreen sky in production** as the reference baseline.
   The measured regression is a SwiftShader fill/arithmetic cost; no evidence
   shows it is a problem on ARM64 hardware. No production code change is
   proposed now.
2. **Acquire ARM64 hardware measurements first** (GPU frame time / frame pacing)
   with sky on/off and fog on/off. SwiftShader must not be used to justify a
   rewrite.
3. If hardware profiling confirms the sky is a bottleneck, prototype
   **architecture D (cubemap bake + fullscreen blit)**:
   - bake on sky/lighting changes, not camera movement;
   - 512² faces, RGBA8, seamless sampling;
   - retain the analytic sun disk if cube resolution blurs it;
   - validate against all sky/fog/PBR goldens before considering adoption;
   - measure on the ARM64 device, not the AVD.
4. If hardware profiling instead shows `pow` specifically dominates, a
   **gradient LUT (B)** is the lower-risk fallback; its AVD ceiling is modest.
5. Do **not** adopt static-camera-only caching, half-resolution sky, CPU
   precompute, or a geometry dome without demonstrated visual equivalence.
6. Stop after the investigation; do not start water/translucency or new
   atmospheric features until this proposal is reviewed.

**Benchmark readiness:** the reproducible physical-ARM64 protocol, variant APKs,
metric definitions and decision gates are in
`docs/validation/arm64-benchmark-readiness.md`.

**Deliverable status:** investigation and proposal only; production rendering,
goldens, and commit `ac9dc50a` remain unchanged.
