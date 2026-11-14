# Repository Audit — BREAD

**Date:** 2026-11-14
**Scope:** entire `bread-mc` repository as committed at `fec8dbcc` plus untracked working-tree files.
**Status:** Phase 0 deliverable. No existing files were modified during the audit.

## 1. Repository identity

- Remote working tree: `/workspaces/Bread-mc` (git repo, branch `master`-style single branch).
- Only commit: `fec8dbcc Initial commit: BREAD PRD and Bedrock sample resources`.
- **No source code exists.** No Rust workspace, no Android project, no build files, no CI.
  The repository is documentation + reference assets + tooling.
- Git working tree is **not clean** (untracked, from earlier work):
  - `android-testing/` — the Android emulator UI test harness (full pipeline, see §5).
  - `docs/minecraft-apk-feasibility-analysis.md` — prior feasibility analysis (see §4).

These are user/prior-session work and are preserved untouched.

## 2. Tracked contents

| Path | Size | Nature |
|---|---|---|
| `docs/PRD.md` | ~23 KB | Product requirements document (the BREAD spec). |
| `bedrock-samples-main/` | 372 MB | Mojang Bedrock Samples, v1.26.60.5 (see `version.json`). |

## 3. Untracked contents

### 3.1 `android-testing/` — Android emulator test harness (working)

Full headless x86_64 KVM emulator + Appium 3 / uiautomator2 + pytest pipeline.
Verified by a live run on 2026-11-14T03:21 — report at `android-testing/reports/test-report.txt`: **5/5 tests PASS, exit code 0**, on the bundled minimal validation APK (`com.bread.testing`).

Strengths that transfer directly to BREAD development:

- Single-command pipeline (`scripts/run-all.sh`) with machine-readable JUnit output.
- Crash-signature logcat scanning and screenshot capture.
- Documented, measured host limits (2 vCPU, 7.8 GB RAM, SwiftShader CPU rendering, ~60–70 s cold boot).
- Harness is already parameterized for the BREAD app (`BREAD_APP_PACKAGE` / `BREAD_APP_ACTIVITY` / `BREAD_APP_APK`).

Critical limitation for BREAD: the AVD is **x86_64**. The final ARM64-only BREAD APK cannot install on it (`INSTALL_FAILED_NO_MATCHING_ABIS`, verified for the Minecraft APK on 2026-11-14). BREAD's own ARM64 builds cannot be smoke-tested on this emulator. See `environment-report.md` and `risk-assessment.md` R2/R3.

### 3.2 `docs/minecraft-apk-feasibility-analysis.md`

Prior session's verdict: **the Minecraft APK in the repo cannot be run here.** Key facts (re-verified during this audit where cheap):

- File: `android-testing/tests/testdata/minecraft-26-60.apk`, 378,816,625 bytes, SHA-256 `3a89ec95…`, package `com.mojang.minecraftpe`, versionName 1.26.60.4, versionCode 972606004.
- `native-code: arm64-v8a` ONLY; minSdk 32, targetSdk 36.
- **Signed with `CN=Debug, O=Android` — not a Mojang/Microsoft release certificate.** Provenance unknown; treated as untrusted; never executed; must never be packaged, redistributed or used as a behavioral oracle.
- Gitignored (`*.apk`), so it is not part of the committed tree.
- QEMU2 on this x86_64 host categorically refuses arm64 system images (verified once, fatal at launch; image and AVD were then deleted).
- Play-integrity/licensing components (`libpairipcore.so`, `CHECK_LICENSE`) are present in the binary.
- Minecraft has **never run** on this machine; no screenshots, no behavioral data, no reference captures exist.

The MASTER ENGINEERING DIRECTIVE (§11) resolves the strategy: direct execution of Minecraft Bedrock is **not** a prerequisite; do not block development on it; never claim Bedrock parity without direct comparative evidence.

## 4. Bedrock Samples — provenance and licensing

- `bedrock-samples-main/LICENSE.md` (verbatim, 3 lines): "(c) Mojang AB. All rights reserved. By downloading the files in this repository, you agree to the Minecraft End User License Agreement and that these files are subject to its terms."
- Source: github.com/Mojang/bedrock-samples (linked from the samples' README). These files exist to support add-on creators.
- Consequence for BREAD's architecture and distribution:
  - The samples are a **reference and study source**, and may be used for local development/testing.
  - Mojang assets must **not** be redistributed inside BREAD's shipped APK without a license that permits it. The compliant model is *user-supplied assets loaded at runtime* (BREAD ships no Mojang content), or Mojang-free placeholder assets.
  - Licensing terms are a legal question outside engineering scope; this audit records the constraint, not a legal opinion.
- The samples are **not** the vanilla game assets in a byte-complete sense: they are illustrative add-on samples. They are strong evidence for formats and conventions, weaker as a complete vanilla reference. See `asset-inventory.md` and `known-unknowns` (in `validation-strategy.md`).

## 5. What exists vs. what does not

| Capability | State |
|---|---|
| PRD / engineering directive | ✅ present (`docs/PRD.md`, `docs/MASTER_ENGINEERING_DIRECTIVE`) |
| Reference assets (Mojang samples) | ✅ present, 372 MB |
| Reference executable | ❌ cannot run here (debug-signed, arm64-only, no ARM translation); forbidden to execute |
| Rust toolchain | ❌ absent |
| Android NDK | ❌ absent |
| Android SDK + KVM x86_64 emulator | ✅ present & verified working |
| Appium harness for BREAD app | ✅ present, parameterized, 5/5 passing on validation app |
| Engine source code | ❌ none |
| Build system / CI | ❌ none |
| Reference-capture or visual-regression infrastructure | ❌ none |
| Behavioral test corpus | ❌ none |

## 6. What can be reused

1. `android-testing/` scripts and config as the canonical emulator smoke-test entry point for future BREAD builds (with the ABI caveat).
2. `android-testing/reports/env.sh`-style conventions (`~/.config/opencode/env.sh`) for SDK PATH.
3. The samples tree for format research, block/texture/model/animation study, and local loader development targets (not for shipped redistribution).
4. The PRD + directive as the requirements baseline; the feasibility analysis as the record of emulator/APK facts.

## 7. What must be created from scratch

- Rust workspace and all engine crates.
- Android application project (Gradle or raw Gradle-free pipeline — decision pending, see `implementation-plan.md`).
- Graphics backend integration.
- Reference-research database (`docs/references/`) and validation infrastructure (`docs/validation/`, `tests/reference/`).
- CI (GitHub Actions) — no workflow exists.
- Visual-regression screenshot pipeline for deterministic scenes.

## 8. Missing technical information

1. **Vanilla asset completeness**: whether the samples contain every vanilla texture/model/geometry needed for a vanilla-faithful renderer (believed incomplete; `asset-inventory.md` cross-checks counts).
2. **Runtime format details**: exact parsing rules for vanilla material definitions (`.material`), render controllers, flipbook textures, and texture_set JSON — the samples document shapes but not Mojang's loader semantics.
3. **Exact rendering behavior** of Bedrock (lighting model, AO, fog curves, tonemapping) — not published; must be approached via the Tier-1→4 source hierarchy and marked INFERRED/UNKNOWN where evidence is absent.
4. **User's own licensed ARM64 device** availability for future direct validation — unresolved; noted as the only route to ever claim VERIFIED against real hardware.
