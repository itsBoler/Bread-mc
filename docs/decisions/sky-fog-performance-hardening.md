# ADR-0010 — Sky/fog performance hardening (Phase 5, slice 5)

**Date:** 2026-11-14
**Status:** ACCEPTED. Further sky/fog optimization is **BLOCKED ON PHYSICAL ARM64 HARDWARE VALIDATION** — not an unfinished implementation. The accepted production baseline remains `ac9dc50a`.
**Scope:** Performance and correctness hardening for the slice-4 sky/fog renderer. No new visual features, no water/translucency, no atmospheric scattering.

---

## 1. Regression investigated

Slice 3 (PBR, no sky/fog) measured **12.6–13.9 fps** on the AVD. Slice 4
(sky + fog) measured **5.8–7.4 fps**. This slice isolates the cause.

### Method

- Added a diagnostic `sky.enabled` switch (config, not a new pipeline) so sky
  cost can be measured independently.
- Fog can already be disabled via `density = 0` (shader early-out).
- Built four x86_64 APKs with identical code, changing only fixture lighting:
  sky off/on × fog off/on. Same emulator, same camera/world, 18 s settle, last
  8 one-second frame reports averaged.
- Host numbers come from a release-mode benchmark
  (`tests/performance.rs`) with the emulator stopped.

### AVD measurements (x86_64, SwiftShader, 720×1280)

| Configuration | Avg FPS | Avg frame ms |
|---|---|---|
| Sky off, fog off | **12.59** (11.70–13.40) | **71.13** |
| Sky off, fog on | **12.10** (9.60–13.30) | **74.61** |
| Sky on, fog off | **6.66** (6.10–7.00) | **136.63** |
| Sky on, fog on | **6.39** (5.80–6.80) | **145.85** |

Derived costs on this scene:

- **Sky pass ≈ 65.5 ms/frame** (136.63 − 71.13) with fog off;
  ≈ 71.2 ms with fog on.
- **Fog ≈ 3.5 ms/frame** without sky; ≈ 9.2 ms with sky.
- Base scene (both off) ≈ 71 ms.

**Conclusion: the regression is dominated by the fullscreen sky fragment
shader**, not fog, mesh uploads, or synchronization. Fog is ~5–6% of frame time.
The AVD scene shows sky over roughly one third of the screen; the cost is
per-fragment fill (gradient `pow` + sun glow + depth-equal test), amplified by
SwiftShader’s software rasterizer.

### Host release measurements (lavapipe, 320×180, 12 frames)

| Configuration | ms/frame |
|---|---|
| Classic, fog off | **1.46** |
| Classic, fog on | **1.64** |
| PBR, fog off | **1.10** |
| PBR, fog on | **1.23** |
| Full scene, fog off | **1.61** |
| Full scene, fog on | **1.71** |
| Sky-only (empty), sky on | **1.11** |
| Sky-only (empty), sky off | **0.25** |

Host sky cost ≈ 0.86 ms at 320×180; fog 0.10–0.18 ms. These are host
CPU/lavapipe numbers — not Android GPU or ARM64 hardware measurements.

---

## 2. Optimizations attempted / adopted

### Adopted (output-identical)

1. **Fog near-field early-out:** compare squared distance to `start²` and
   return before `sqrt`/`mix` for fragments inside the fog start.
2. **Sun-glow pow threshold:** CPU precomputes the sun-dot threshold below
   which the glow contribution is < 1e-4 (zero after 8-bit output); the shader
   skips `pow` for most sky pixels.
3. **Diagnostic `sky.enabled`:** skips the sky draw when false (default true;
   used for the isolation measurements above).

All existing goldens pass **unchanged** after these changes (17/17), so the
rendering output is preserved.

Measured effect on AVD (same fixture, sky+fog on):

- pre-optimization: **7.03 fps** / 132.78 ms
- post-optimization: **6.92 fps** / 137.53 ms
- final optimized validation build: **6.6–7.6 fps** (≈7.0 average, 130–135 ms)

**No meaningful gain beyond run-to-run noise.** The sky fragment work remains
the bottleneck.

### Evaluated and not adopted

- **`exp2/log2` instead of `pow`:** goldens passed (visually equivalent), but
  AVD measured **6.59 fps** — no improvement. Reverted to `pow` to keep the
  reference math exact.
- **Polynomial/LUT approximation of the sky gradient:** would change sky
  pixels; rejected under the “preserve output” constraint.
- **Half-resolution sky / upscale:** visual change.
- **Static-sky cache:** exact, but only helps a stationary camera; a moving
  camera would invalidate every frame and pay an extra pass/texture. Adds a
  pipeline and render target, so it is not justified as a general engine
  optimization.

No additional pipelines were added. Fog remains in the four existing world
pipelines; sky remains one pipeline.

---

## 3. Correctness preserved

- All 17 goldens pass: sky/fog images, PBR, tint, shapes, world.
- Fog still never affects sky pixels (pixel-identical sky-only test).
- Cutout silhouettes unchanged (3345 → 3345 content pixels; discard before fog).
- PBR material responses unchanged.
- Deterministic repeat renders remain identical.
- New tests: `sky.enabled` parsing, sky-disabled clear-colour path, host
  release cost breakdown.

---

## 4. Limitations / conclusions

1. Under SwiftShader, the sky pass is fundamentally fill-rate limited. Exact
   shader micro-optimizations do not recover the slice-3 frame rate.
2. **No physical ARM64 hardware measurements exist.** The regression and all
   optimizations are measured on x86_64 SwiftShader; real-device GPU behavior
   is **NOT VERIFIED**. The sky’s fullscreen fill is typically cheap on real
   mobile GPUs, but this must not be claimed without a device.
3. Changing the sky visual model (polynomial/LUT/half-res) would improve the
   software benchmark but violates the “preserve output” requirement; such a
   change needs a separate visual decision.
4. Fog cost is small; further fog optimization is not worthwhile at this
   scene’s scale.
5. A stationary-camera sky cache is possible but not generally beneficial and
   is deferred.
