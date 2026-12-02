# Internet Reference Quality (Bedrock Fancy)

**Date:** 2026-11-15
**Role:** interim reference acquisition/classification. No rendering/golden/test changes.

## 1. Counts
- Documentation sources found: **11** (S1–S11; +S8 minecraft.wiki, S9/S10 official Microsoft Learn VV, S11 Bedrock Wiki) (S1–S7 in `docs/reference/minecraft-bedrock-fancy/reference-index.md`).
- Actual **image files** acquired/verified: **0** (BLOCKED — web image search unavailable; agent cannot view images; no URLs fabricated).
- Confidence of sources: A (official) = 4 (S4,S5,S9,S10); B (secondary) = 5 (S1,S2,S6,S7,S8); C = 2 (S3,S11).

## 2. Source diversity
- Official Microsoft/Minecraft Help: S4, S5. Community wiki: S1,S2,S3. Official feedback: S6. Community bug mirror: S7. No single-source reliance; still documentation-only (no images).

## 3. Shadow findings (documented)
- **Simple:** no entity ground shadows.
- **Fancy:** static **circular** entity ground shadows on blocks below entities; dynamic entity lighting; (historically clouds/see-through leaves, now separate toggles).
- **Vibrant Visuals:** directional pixelated shadows (excluded). **Ray Traced:** soft shadows (excluded).
- **General directional block/environmental shadow mapping is NOT documented as a Fancy requirement** (UNKNOWN).

## 4. BREAD shadow reassessment
- BREAD 5f directional shadow mapping (1024² ortho, opaque+cutout casters, 3×3 PCF, slope bias, receivers) is **BREAD-defined** and default **off**. Available evidence does **not** establish it as a Bedrock Fancy requirement; Fancy evidence points to **entity-only circular shadows**. Retain the isolated implementation; do **not** expand (no CSM/contact/soft shadows) without reference. A future task may add circular entity ground shadows if verified.

## 5. Suitable for future comparison
- No image is currently a matched test scene (camera/geometry/lighting/settings unknown). S1–S7 are documentation, not scenes. Matched comparison remains BLOCKED on real captures.

## 6. Missing / BLOCKED
- All Bedrock Fancy **image captures** (terrain, geometry, lighting, shadows, water, sky/fog/weather, first-person, entities, materials-transparency).
- Physical Bedrock device; physical ARM64 validation.

## 7. Classification discipline
Internet-derived references are **never** VERIFIED_BEDROCK. Bedrock parity remains **UNKNOWN**; BREAD behavior is VERIFIED_IMPLEMENTATION. No fabricated versions/modes; VV/RTX excluded as Fancy baselines.