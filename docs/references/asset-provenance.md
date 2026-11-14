# Asset provenance and licensing boundaries

**Last audited:** 2026-11-14 (Phase 5 slice 2)

BREAD separates three kinds of content. They must not be conflated.

## 1. BREAD-authored fixtures — the only content in the APK

- Source: `tests/reference/assets/fixtures/`, generated deterministically by
  `scripts/generate-fixtures.py` (Pillow drawing calls; no downloads).
- Contents: synthetic 16×16 block textures, a synthetic atlas descriptor and
  block table, two biome JSON files with invented `bread:plains` values, a
  16×16 authored colour-map ramp, authored MER/normal maps, and BREAD-authored
  normalized lighting (`lighting.json`).
- Licence: original BREAD test content; no Mojang art or data.
- Packaging: `scripts/build-android.sh` copies the whole fixtures tree into
  `assets/fixtures/`.
- Enforcement: every build runs `scripts/verify-apk-assets.sh`, which fails if
  any asset is outside `assets/fixtures/` or differs byte-for-byte from
  `tests/reference/assets/`. Last measured result: **36 files, all
  BREAD-authored, byte-identical** (Phase 5 slice 3).

## 2. Mojang Bedrock Samples — reference material, never packaged

- Source: the `bedrock-samples-main/` tree, imported into this repository's
  initial commit. `LICENSE.md`: “(c) Mojang AB. All rights reserved … subject
  to the Minecraft EULA.”
- Use: local evidence and validation only. Tests that need it skip unless
  `BREAD_SAMPLES_DIR` points at its `resource_pack/`. They only read files.
- Packaging boundary: the build script never references this tree; the APK
  audit above fails on any non-fixture asset. No Bedrock Samples image, JSON,
  sound, font or UI file ships in a BREAD APK.
- Committed goldens: rendered with BREAD fixtures only. No golden image
  contains Mojang textures. Samples-based tests do not write goldens.

## 3. Reference documentation — cited, not shipped

Official docs and schemas under `bedrock-samples-main/documentation/` and
`metadata/` inform the evidence classes in ADRs. They are cited, not copied
into runtime assets.

## Rules for future work

1. Any new bundled asset must be added under `tests/reference/assets/` and be
   BREAD-authored or explicitly licensed for redistribution.
2. The APK audit is mandatory; do not bypass it when adding assets.
3. External resource packs (user-supplied) are a separate loading path and
   must never be merged into the APK’s built-in fixtures.
4. If a future repository policy removes `bedrock-samples-main/` from version
   control, samples-gated tests continue to skip cleanly; no build depends on
   their presence.
