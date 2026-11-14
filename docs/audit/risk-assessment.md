# Technical Risk Assessment — BREAD

**Date:** 2026-11-14 · **Method:** direct inspection + prior feasibility analysis + subagent research (asset inventory, backend comparison — see companion docs).
Risks are rated likelihood × impact, each with a mitigation or an honest "no mitigation available here".

## R1 — No reference executable available (critical, permanent in this env)

- **Evidence:** debug-signed APK (untrusted), arm64-only, host is x86_64 KVM, QEMU2 refuses arm64 guests, Play Integrity present. Minecraft has never run here.
- **Impact:** visual/behavioral parity can never be *directly* verified in this environment; all parity-adjacent claims remain INFERRED/COMMUNITY_DOCUMENTED/UNKNOWN unless a licensed ARM64 device enters the loop.
- **Mitigation:** directive §11/§12 source hierarchy; spec-derived tests; evidence-class discipline (`validation-strategy.md`); request user's ARM64 device or ARM64 cloud runner for periodic verification. **No claim of direct validation without it.**

## R2 — BREAD ARM64 APK cannot be installed on the Codespace emulator

- **Likelihood:** certain (same NO_MATCHING_ABIS wall verified for Minecraft).
- **Impact:** no on-device smoke test of the real deliverable from here; GPU performance unverifiable; only x86_64 (SwiftShader) functional testing + user-device testing.
- **Mitigation:** dual-ABI debug builds (arm64-v8a for devices, x86_64 for AVD), clearly labeled in CI; device testing as a release gate. Document that x86_64 AVD results validate correctness-of-startup, not performance.

## R3 — Host resource ceiling (2 vCPU, 7.8 GB RAM, no swap, 13 GB disk)

- **Impact:** full Android Studio/Gradle builds are off the table; emulator + heavy build + A/B testing coexist poorly; disk budget constrains NDK (~2.5 GB) + Rust + artifacts.
- **Mitigation:** minimal Gradle (or Gradle-free native build via script), single ABI per local build, SDK-lean toolchain (no Studio), `cargo ndk` or direct clang driver; disk hygiene for APKs/reports; consider cloud ARM64 for heavy work.

## R4 — Rust toolchain and NDK absent

- **Impact:** Phase 1 cannot produce *any* native binary until `rustup` + `aarch64-linux-android` + NDK are installed.
- **Mitigation:** bootstrap script pinned to versions; network fetches over HTTPS; NDK via `sdkmanager`. ~10 minutes, low risk. (Install only in Phase 1, after plan approval.)

## R5 — Samples ≠ vanilla (asset & behavior incompleteness)

- **Impact:** loaders built against samples may mis-handle vanilla-only blocks (e.g. specialized geometry, extra mapping files, vanilla-only entity models). Behavior "verified" against samples can diverge from vanilla.
- **Mitigation:** design loader around formats, not sample instances; inventory-driven coverage matrix (`asset-inventory.md`); runtime error diagnostics listing missing keys; vanilla coverage gaps logged as UNKNOWN; samples kept out of shipped APK (EULA).

## R6 — Licensing / asset redistribution

- **Impact:** shipping Mojang textures/models in BREAD would violate sample-repo terms/Minecraft EULA; debug-signed APK in repo must never be redistributed.
- **Mitigation:** BREAD loads user-supplied assets at runtime; repo keeps samples for study only; ship zero Mojang-derived assets; legal review before any public release.

## R7 — Graphics backend choice and driver variance

- **Impact:** wrong backend = rewrite; driver bugs on mobile GPUs (tile-based TBDR) cause artifacts invisible in SwiftShader.
- **Mitigation:** documented TDR (`decisions/graphics-backend-decision.md`) comparing wgpu vs ash/Vulkan with evidence; deterministic scenes run on the x86_64 SwiftShader CI *and* at least one ARM64 device before any parity claim.

## R8 — Update-ordering determinism under parallelism

- **Impact:** parallel tick/meshUpdate without order preservation → nondeterministic simulation, irreproducible bugs.
- **Mitigation:** single-threaded deterministic tick core with explicit phase model; parallelism only in provably independent stages (meshing, palette decode); simulation tests assert stable ordering.

## R9 — Scope/fidelity creep

- **Impact:** "high fidelity" is unbounded; menus/gameplay creep before engine foundation.
- **Mitigation:** directive phase order enforced; per-phase DoD with tests; no gameplay until world+render foundations are real.

## R10 — SwiftShader ≠ mobile GPU

- **Impact:** perf numbers from CI misleading; rendering bugs (precision, half-float, TBDR sync) appear only on devices.
- **Mitigation:** never report CI numbers as device performance; label all visual results with environment; device pass required for release/parity gates.

## R11 — Resource format drift across Bedrock versions

- **Impact:** loaders keyed to 1.26.60 samples may break on other versions; sample semantics drift.
- **Mitigation:** version-aware loading; record observed format versions; keep loader tolerant (diagnostics over hard failures where safe); pin test fixtures to samples v1.26.60.5.

## R12 — single-off feasibility doc drift

- **Impact:** `minecraft-apk-feasibility-analysis.md` and this report can diverge from reality (SDK paths, disk, emulator state change).
- **Mitigation:** dated observations, re-verify at phase gates; environment-report.md is the living record.

## Risk register summary

| ID | Risk | Severity | Status/Mitigation |
|---|---|---|---|
| R1 | No reference executable | Critical | accepted; evidence-hierarchy strategy |
| R2 | ARM64 APK uninstallable on AVD | High | dual-ABI dev builds; device gate |
| R3 | Host ceilings | High | minimal toolchain discipline |
| R4 | Rust/NDK absent | Medium | bootstrap in Phase 1 |
| R5 | Samples ≠ vanilla | Medium | format-driven loaders + diagnostics |
| R6 | Licensing | High | user-supplied assets model |
| R7 | Backend/driver variance | Medium | TDR + device testing |
| R8 | Determinism loss | Medium | phased scheduler, ST core |
| R9 | Scope creep | Medium | phase gates |
| R10 | SwiftShader ≠ device | Medium | environment labeling |
| R11 | Format drift | Low | version pinning, diagnostics |
| R12 | Doc drift | Low | re-verify per gate |
