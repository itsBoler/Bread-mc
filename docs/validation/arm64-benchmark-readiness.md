# ARM64 hardware benchmark readiness

**Date:** 2026-11-14
**Production reference:** `ac9dc50a` (rendering unchanged; proposal `2590e168`)
**Status:** READY — **no physical ARM64 hardware is available in this environment.
No device results exist. ARM64 hardware performance is NOT VERIFIED.**

This document prepares a reproducible physical-device benchmark for the sky/fog
performance question. It does not change production rendering and must not be
used to claim hardware performance until run on real ARM64 hardware.

---

## 1. Benchmark variants (same rendering code, different fixture profile)

Built by `scripts/build-bench-variants.sh` (restores the fixture on exit):

| Variant | Sky | Fog | Purpose |
|---|---|---|---|
| `reference` | on | on | production-like baseline |
| `sky_only` | on | off | isolates sky cost |
| `fog_only` | off | on | isolates fog cost |
| `baseline` | off | off | scene/platform baseline |

The variants change only `tests/reference/assets/fixtures/lighting.json`
(`sky.enabled`, `fog.density`) and are packaged through the normal build/asset
audit pipeline. The standard production build is untouched.

Command:

```bash
scripts/build-bench-variants.sh arm64
```

Measured arm64 APK hashes (2026-11-14, current tree):

| Variant | sha256 |
|---|---|
| reference | `681deb2154baa2354df8fb71d9dad58e6b3ce8a4a274c811a0d3c157c69ce131` |
| sky_only | `fc1a73d734ae9be6f7b40740e08dbd51ce75d8c92e346d0b6aa8d21c6da922c4` |
| fog_only | `8851e4dde0c6198d8c20db788fbeb4f4c2c02cc23317af09a02133b39ba5fc80` |
| baseline | `3177eaa6f35f031940c14ceb80d9e398355587f1c348f696c229dff35c44933f` |

`reference` matches the standard production arm64 APK hash
(`681deb21…`), confirming the variant builder did not alter rendering.

---

## 2. Scene coverage (classic + PBR)

All variants use the same deterministic fixture world and camera:

- 32×32 island: classic geometry (slabs, stairs, walls, fences, plants, tinted
  grass/leaves) and four authored PBR materials (metal, rough, emissive,
  normal-mapped) plus a combined tint+PBR block.
- Classic cluster: roughly x 1–13, z 3–13.
- PBR row: x 18–22, z 18–20 on the island.
- Camera: eye `(30.5, 9.5, 28.5)` → target `(18.0, 4.5, 15.0)`, 55° vertical FOV.
- Renderer: wgpu Vulkan, opaque + cutout paths, sky pass last (depth-equal),
  uniform-driven distance fog.
- Resolution: device native (reported by the harness); the AVD used 720×1280.

Do not change the fixture/camera for comparisons; all four variants share them.

---

## 3. Metrics and instrumentation

| Metric | Source | Meaning / caveat |
|---|---|---|
| CPU frame pacing | `BREAD-frame: frame report` (`fps`, `avg_frame_ms`) | Engine CPU-side interval; **not GPU execution time** |
| Draw calls / verts / tris | same report | scene workload sanity |
| Initial mesh work | `initial world meshes uploaded` (`mesh_ms`, `bytes_uploaded`, `sections_rebuilt`) | CPU meshing + upload on first frame |
| Lighting profile | `world lighting applied` | confirms sky/fog toggle actually took effect |
| Renderer/backend | `wgpu adapter acquired` | adapter name, backend (expect Vulkan), driver |
| Memory | `dumpsys meminfo com.bread.engine` (TOTAL PSS) | whole-process memory |
| GPU time | **Not exposed by BREAD** | must come from Perfetto GPU counters or Android GPU Inspector; see §4 |

`avg_frame_ms` is a frame-interval metric, not a GPU timestamp. Never relabel it
as GPU time. Do not use SwiftShader/AVD numbers to fill hardware fields.

---

## 4. GPU timing (optional, device-dependent)

BREAD has no GPU timestamp queries. On devices where reliable tooling is
available, capture GPU execution time separately and record the tool + trace:

- **Perfetto**: record a trace with the `gfx`/GPU frequency and counter tracks
  supported by the device, run the same 30 s benchmark window, and report the
  GPU busy/frame interval metric (name and units from the tool).
- **Android GPU Inspector**: capture a Vulkan frame; report GPU frame duration
  and the command buffer/pipeline under test.
- **Vendor tools** (Adreno/Mali profilers) are acceptable if the metric is stated.

If neither is available or reliable: report **GPU time: NOT MEASURED**. That is
an acceptable outcome; inventing or inferring GPU time is not.

---

## 5. Procedure

Prerequisites: physical ARM64 device, `adb` access, unlocked screen, no battery
saver, stable network state, device not charging if thermally sensitive.

For each variant, three runs:

```bash
scripts/build-bench-variants.sh arm64          # once
scripts/bench-arm64-device.sh \
  --apk out/bench-reference-arm64-debug.apk \
  --seconds 30 --out out/benchmarks/reference-run1
# repeat for sky_only, fog_only, baseline; 3 runs each
```

The harness:

1. refuses non-arm64 devices (verified: x86_64 emulator is rejected);
2. installs the APK, keeps the screen awake, launches the app;
3. waits 12 s warm-up, clears logcat, measures a 30 s steady-state window;
4. captures startup logs, frame logs, `dumpsys meminfo`, and a screenshot;
5. writes a Markdown report with device/SoC/GPU/backend/resolution/APK hash,
   CPU frame statistics, mesh timing, draw counts and PSS;
6. prints `GPU execution time: NOT MEASURED` unless external GPU data is added.

Between runs: force-stop, cool if needed, re-check screen/brightness and battery
state. Discard runs with thermal throttling or background updates; record why.

---

## 6. Reporting and decision gates

Report per variant (median of 3 runs):

- CPU frame pacing (avg/min/max), FPS;
- GPU time if measured, with tool/method;
- draw calls, verts, tris;
- initial mesh time and uploaded bytes;
- PSS;
- device/GPU/backend/resolution/OS/fingerprint;
- APK sha256 and lighting profile.

**Pre-registered gate for any sky optimization prototype:**

1. The sky-enabled vs sky-disabled difference must be **consistent across 3
   runs** on the target ARM64 device and represent a material share of the frame
   budget (define the threshold from the measured budget; do not use AVD data).
2. If GPU time is unavailable, the CPU frame pacing difference alone may justify
   *investigation*, not adoption.
3. Any prototype must pass all 17 goldens without visual regression and be
   benchmarked on the same device/config.
4. Cubemap baking (Architecture D) is the primary candidate; a gradient LUT
   (Architecture B) is the fallback. No implementation is approved by this
   document.

---

## 7. Separation from software-renderer data

Existing AVD figures (SwiftShader x86_64) are recorded in ADR-0010/0011 and are
**software-renderer measurements only**. They may be used to explain expected
cost structure, not hardware performance. Hardware reports must include the
backend and adapter from `wgpu adapter acquired`; do not compare AVD FPS with
device FPS.

## 8. Balanced-engine metrics for future hardware runs

In addition to sky/fog, every hardware run records:
- draw calls, vertices/triangles (rendering workload);
- initial CPU mesh time and uploaded bytes (CPU/chunk budget);
- process PSS (memory budget);
- renderer/backend and device thermal context.

These are not a redstone-simulation budget; that remains a future phase after
the rendering performance strategy is validated. No water, general translucency,
clouds, stars, or further atmospheric features are introduced here.
