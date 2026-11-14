# ADR-0001 — APK packaging pipeline: script-only (cargo-ndk + aapt2)

**Date:** 2026-11-14
**Status:** ACCEPTED (project owner decision, 2026-11-14)

## Context

BREAD must produce an installable ARM64 APK from a Rust engine. The host is a
2 vCPU / 7.8 GB GitHub Codespaces box with no Android Studio and no Gradle
wrapper infrastructure; the full Android Gradle Plugin toolchain would
dominate the machine and the developer's time for zero runtime benefit, since
BREAD is a native-activity-style app with a thin Java/Kotlin shell at most.

## Decision

BREAD packages its APK with a **script-only pipeline**:

1. `cargo-ndk` (or `cargo build --target aarch64-linux-android` with NDK
   clang on PATH) produces `libbread.so`.
2. `aapt2 compile`/`aapt2 link` (or plain `zip` + a hand-written manifest)
   assembles the APK contents: `AndroidManifest.xml`, `lib/arm64-v8a/`, minimal
   resources, no Java/Kotlin sources in the common case.
3. `zipalign` + `apksigner` (debug key in CI/local; release keys out of tree).
4. The existing `android-testing/` harness installs and verifies the APK on
   the x86_64 AVD (x86_64 debug leg only — ARM64 is NOT VERIFIED here, see
   `docs/audit/environment-report.md`).

Gradle is excluded as a build path. If a future requirement genuinely needs
AGP (e.g. Play Feature Delivery, baseline profiles), a Gradle wrapper is added
then, as a migration with its own ADR.

## Consequences

- APK builds are reproducible on this host (no 3+ GB Gradle/Studio download,
  no daemon memory pressure).
- We own manifest correctness, JNI loading, and signing explicitly — all small,
  all testable via the harness.
- No IDE convenience layer; CI must call the scripts directly.
- Version bumping and signing are manual/scripted, not IDE-managed.
- `docs/audit/implementation-plan.md` Phase 2 references this ADR for its
  packaging step.
