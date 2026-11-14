# Validation Strategy — BREAD

**Date:** 2026-11-14
**Status:** Phase 0 deliverable. Defines *how* BREAD will know what it knows. Complements `reference-source-inventory.md` (what evidence exists) and `graphics-backend-decision.md` (what we render with).

## 0. Ground rule

There is no runnable Minecraft Bedrock in this environment and none may be executed from the debug-signed APK in the repository. Therefore **no visual or behavioral parity claim may be made without Tier-1..4 evidence plus, where possible, a deterministic test.** Visual similarity is not parity; an implementation that runs is not an implementation that behaves like Bedrock.

## 1. Two independent validation axes

### 1.1 Visual (rendering) validation

Goal: compare BREAD's *rendering output* against what Bedrock observably does — or, where unverifiable, against documented specification and assets, with the gap explicitly recorded.

**Infrastructure (to build in the validation tooling phase):**

1. **Deterministic test scenes** — a fixed camera, fixed world, fixed lighting configuration, fixed animation time; scene definitions in a data file (e.g. `tests/reference/scenes/*.scene.json`) so a scene renders identically on every run and every machine.
2. **Headless offscreen rendering golden tests** — render to texture/to PNG at fixed resolution, hash or pixel-diff against checked-in references.
   - On the Codespace: SwiftShader software rendering — deterministic within SwiftShader versions, but **not representative of mobile GPUs**. CI golden images must be generated once (on one known backend) and treated as *BREAD-determinism references*, not as "Bedrock-golden" references.
   - BREAD-determinism reference images: committed under `tests/reference/visual/golden/` (or LFS if size demands).
3. **Bedrock-comparison references** — only enter the repo if captured on a licensed device with documented version/config. Until then this directory stays empty and the absence is recorded, never papered over.
4. **Metrics** (multi-metric, per directive §13.4): pixel diff (exact/tolerance), structural similarity, color-distribution checks, edge comparison, artifact detection (banding, NaNs). No single score gates a scene.
5. **Asset-based validation** — for textures: UV orientation/face mapping checks against the samples (e.g. does BREAD place the grass top on +Y); for geometry: vertex-set comparison against parsed `.geo.json`; for animation: UV-frame timing checks. These are executable unit tests and need no emulator.
6. **Specification-based validation** — every visual system records its *expected behavior source* (doc URL / samples path / unknown) alongside the implementation. Unsupported characteristics are listed in `known-unknowns.md`.

**Known hard limits:** lighting/AO/fog/tonemapping internals are not published; treat Bedrock screenshots as "unavailable", not "approximation license". BREAD's lighting work (Phase 5) starts from evidence or is labeled INFERRED.

### 1.2 Behavioral (simulation) validation

Goal: BREAD's world/simulation semantics match Bedrock semantics, with every claim classified.

**Infrastructure:**

1. **Specification-derived golden tests** — from Tier 1/2 documentation (e.g. block ticking, scheduled updates, redstone component behavior per component docs). Format: `tests/reference/behavioral/<area>/<case>.json` with `expected`, `source` (URL + date), `evidence_class`, `version`.
2. **Deterministic simulation harness** — a headless runner driving the BREAD tick scheduler N ticks on a fixed world and asserting the resulting block states (e.g. repeater delays, torch burnout, observer flank detection). No rendering, no Android.
3. **Cross-implementation comparison** — for claims where Cloudburst/Nukkit encode a specific behavior and it is corroborated by Tier 1/2, use them as a *check* (e.g. redstone update order discrepancies get documented, not silently copied). Disagreements are recorded as INFERRED with both sources cited.
4. **Regression corpus** — every fixed behavioral bug becomes a corpus entry before the fix merges.
5. **Redstone test scenarios** — phased: fan-out, delay lines, torches on/off (5-tick? evidence-needed), quasi-connectivity analogs (Bedrock differs from Java — evidence required), piston behavior, observer front/back. All INFERRED/UNKNOWN until corroborated; promoted only with evidence, never by implementation convenience.

**Known hard limits:** update *ordering* and tick *phase* details are undocumented; without a runnable reference, early redstone tests are spec-shape tests, not proof. Document this loudly in every report (directive §12 hierarchy explicitly allows no shortcut).

## 2. Evidence bookkeeping

Every claim lives in a reference record (`docs/references/<domain>-reference.md`) with: feature id, edition/version, source, class, expected behavior, limitations, related module, related tests. Unsupported claims are recorded as UNKNOWN with the question stated, not deleted.

## 3. What runs where (test pyramid)

| Layer | Where | Speed | Gates |
|---|---|---|---|
| Rust unit tests (engine logic, no GPU) | any Linux host | ms | every PR |
| Headless data tests (palette/registry/geo/UV/Atlas builds) | Linux host + CI | ms–s | every PR |
| Asset validation vs samples | dev machines with samples present | s | every PR (samples path configurable) |
| Deterministic golden-image regression (SwiftShader) | CI (or dev box) | s | merges touching render code |
| Android smoke test (app installs, starts, frames present, logcat clean) | Codespace AVD (x86_64 build) | ~2 min | Phase 2+ |
| ARM64 device pass (real GPU) | user's device / cloud ARM64 | manual | release gates; parity claims |
| Behavioral corpus | Linux host + CI | ms | every PR |

## 4. Honesty gates (binding)

- Reports must state **environment** (x86_64 SwiftShader vs ARM64 device) for every visual result.
- "VERIFIED against Bedrock" is a status only reachable on Tier-1 docs or a licensed device run; everything else is INFERRED/UNKNOWN/COMMUNITY_DOCUMENTED.
- No golden image may be silently regenerated; updates to goldens require explicit review noting *why* the change is correct.

## 5. Deliverable checklists per phase (validation artifacts)

- Phase 1: harness skeleton + record format + first format-level asset tests (registry/palette).
- Phase 2: x86_64 AVD smoke test green; frame counter present; logcat crash scan wired in.
- Phase 3: first deterministic scene (textured fullscreen quad → then cube) with golden image; camera unit tests.
- Phase 4: chunk scene goldens; frustum culling property tests (visible-set correctness).
- Phase 5 slice 1: biome-tint golden (`tint_320x180.png`: untinted vs grass-tinted vs
  foliage-tinted masks), colormap/palette unit tests, samples-gated validation of all 8 real
  colour maps + all client biomes + all 3,130 texture sets, byte-exact GPU readback proving
  MER/normal stay linear, and an AVD log assertion that PBR is resident but not shader-sampled.
- Phase 5 slice 2: corrected colormap-index tests (formula, clamping, 8 grass + 4
  foliage real-map colours); real-samples grass-block tint test; PBR data-atlas
  pixel/rect tests; GPU linear readback + neutral fallbacks; independent
  metal/rough/emissive/normal response measurements; PBR golden; mandatory APK
  asset-provenance audit.
- Phase 5 slice 3: matched sun-angle goldens, ambient-low/high goldens, combined
  tint+PBR golden; quantitative sun-angle/ambient/sky-intensity/emissive-desaturation
  checks; BRDF preservation under a second light; samples-gated ingestion of all 15
  official lighting documents; separate CPU-mesh and upload-byte measurements.
- Phase 5 slice 4: day/dusk sky goldens, near/far fog goldens, PBR-through-fog and
  cutout-fog goldens; quantitative sky determinism, fog density monotonicity, fog-colour,
  fog-geometry, sky-unaffected-by-fog and fog+lighting checks; samples-gated ingestion of
  17 atmosphere + 80 fog documents.
- Phase 5 slice 5: host release cost breakdown (`tests/performance.rs`) for sky-only,
  classic, PBR, and fog on/off; AVD isolation builds toggling `sky.enabled` and fog
  density; golden suite unchanged (output-preserving optimizations); regression
  evidence and rejected optimizations recorded in ADR-0010.
- Phase 5 hardware readiness: `docs/validation/arm64-benchmark-readiness.md` defines four
  sky/fog benchmark variants, a physical-device harness (`scripts/bench-arm64-device.sh`),
  CPU-vs-GPU metric separation, and pre-registered decision gates. **No ARM64 hardware
  results exist yet; performance remains NOT VERIFIED.**
- Phase 5 slice 6: AO corner-level/exponent tests, internal/external corners, cross-section
  seams, non-occluder and determinism tests; AO-on/off and classic/cutout/PBR goldens;
  prior goldens unchanged; mesh CPU cost and vertex-size/draw-count checks.
- Phase 5 corrective: six-face corner/UV/winding tests (both triangles), coplanarity,
  section-boundary translation invariance, and a boundary-cube face-count test; only
  goldens showing the corrected west faces are regenerated (documented).
- Phase 5 slice 7: official flipbook parser (83 entries), base-frame atlas resolution,
  deterministic frame selection, GPU frame-slot readback, no-upload-on-same-frame,
  animation goldens at two ticks and a static/unchanged golden suite.
- Phase 6 foundation: canonical state-name/order tests, collision metadata validation,
  block-update queue ordering, and deterministic engine neighbour scheduling/processing.
- Phase 6b/6c: snapshot round-trip/byte-identical/corruption tests, chunk lifecycle and
  eviction determinism, entity ordering/lifecycle, event queue ordering.
- Phase 5 later: specialized blocks; water/translucency blocked; each decision carries
  an evidence class.
- Phase 6+: behavioral corpus seeded from Tier-1 block docs; world-engine golden saves.
- Phase 9: redstone corpus with per-case evidence records.
