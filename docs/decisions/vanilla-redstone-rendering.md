# ADR-0035 — In-world vanilla redstone component rendering (Phase 8o)

**Date:** 2026-11-15
**Status:** ACCEPTED INCREMENT — canonical redstone states render through the real mesh path with BREAD fixture textures.
**Scope:** render golden and inline BREAD-authored block-table definitions.

---

## 1. Evidence

| Item | Class |
|---|---|
| Canonical redstone state names/properties | VERIFIED_OFFICIAL (Bedrock Samples schemas) |
| BREAD fixture textures and cube/cross shapes for components | BREAD-authored visual stand-ins |
| Vanilla component geometry/models/materials | UNKNOWN / not implemented |
| Bedrock pictorial parity | NOT CLAIMED |

---

## 2. Implementation

- A golden test builds a block table for vanilla wire, torch, redstone block,
  repeaters, comparators, observer, piston/head and lamps using BREAD fixture
  textures (wire cross; remaining components cube stand-ins).
- The world uses canonical vanilla states (wire signal/connections, powered
  repeater/comparator bits, observer facing/powered, piston facing/head).
- Rendering goes through the normal `BlockTable` → `BlockArt` →
  `SectionMesher` → `RenderWorld` path; no parallel renderer.
- `vanilla_redstone_320x180.png` is the visual regression reference.

---

## 3. Validation

- **388** workspace tests (+1), **10/10** samples-gated, **31/31 goldens**
  (prior 30 unchanged); Clippy/fmt clean.
- AVD harness 4/4; APK hashes unchanged (`2d1010ac…` / `bb5525c4…`) because the
  change is test/golden-only; 44-file asset audit.

## 4. Limitations

1. Component geometry/models are BREAD cube/cross stand-ins, not vanilla
   models; repeater/comparator/observer/piston visuals are not distinguishable
   beyond their textures.
2. No dynamic component texture variants, orientation transforms, piston arm
   animation, torch attachment models or wire vertical shape rendering.
3. No in-game vanilla component block table/asset pack integration; this is a
   rendering-path regression scene.
4. Bedrock visual parity remains **NOT VERIFIED**; ARM64 hardware performance
   remains **NOT VERIFIED**.
