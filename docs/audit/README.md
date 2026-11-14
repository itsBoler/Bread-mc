# BREAD — Phase 0 Audit (Index & Executive Summary)

**Date:** 2026-11-14
**Mandate:** `docs/PRD.md`, `docs/MASTER_ENGINEERING_DIRECTIVE` §19 Phase 0 / §22.
**Rule:** audit only — no existing repository files were modified. All new files live under `docs/audit/`, `docs/decisions/`, `docs/architecture/`, `docs/references/`, `docs/validation/`.

| # | Document | Deliverable covered |
|---|---|---|
| 01 | [repository-audit.md](repository-audit.md) | Repository audit |
| 02 | [environment-report.md](environment-report.md) | Environment report |
| 03 | [asset-inventory.md](asset-inventory.md) | Asset inventory |
| 04 | [../references/reference-source-inventory.md](../references/reference-source-inventory.md) | Reference source inventory |
| 05 | [risk-assessment.md](risk-assessment.md) | Technical risk assessment |
| 06 | [../validation/validation-strategy.md](../validation/validation-strategy.md) | Validation strategy (visual + behavioral) |
| 07 | [../decisions/graphics-backend-decision.md](../decisions/graphics-backend-decision.md) | Backend TDR (Vulkan vs wgpu vs alternatives) |
| 08 | [../architecture/engine-architecture.md](../architecture/engine-architecture.md) | Proposed engine architecture |
| 09 | [implementation-plan.md](implementation-plan.md) | Proposed implementation plan + first milestone |
| 10 | known-unknowns (inside `validation-strategy.md` and per-domain reference records) | Open questions with evidence classes |

## Executive summary

**What exists.** Documentation (PRD + engineering directive), Mojang's Bedrock Samples v1.26.60.5 (372 MB, format-complete-ish reference for packs), a working x86_64 KVM Android emulator + Appium harness (5/5 validation tests passing on the bundled minimal app), and a prior feasibility analysis establishing that Minecraft itself cannot run in this environment.

**What does not exist.** Any engine source code, any Rust toolchain, any Android NDK, any graphics integration, any CI, any reference-capture infrastructure. Zero lines of BREAD engine code.

**The one structural fact that shapes everything.** BREAD cannot execute Minecraft Bedrock here (arm64-only binary, x86_64 host, debug-signed APK of unknown provenance, Play Integrity present). The directive's resolution — reference research + specification-derived tests + evidence-class discipline — is adopted as binding. Visual/behavioral parity claims require Tier-1 documentation or a licensed ARM64 device; SwiftShader CI validates BREAD determinism only.

**Backend recommendation.** See `decisions/graphics-backend-decision.md` (wgpu, conditional on verified Android support — final evidence appended when research closes).

**First milestone (Phase 1 → Phase 2 gate).** A Rust workspace with the real crate boundaries, a headless engine shell that loads and validates a resource pack fixture end-to-end in unit tests, then a native android app whose Rust core initializes a wgpu surface on the AVD (x86_64) and presents a deterministic clear/triangle scene, verified by the existing Appium harness.

**Honest limits.** No claim of Bedrock parity has been or will be made from this environment alone. The APK in `tests/testdata/` stays unexecuted. Mojang assets stay out of shipped builds. Every unknown is labeled UNKNOWN, not approximated silently.

**Approval needed before Phase 1:** sign-off on the architecture (`engine-architecture.md`), the backend TDR, and `implementation-plan.md`.
