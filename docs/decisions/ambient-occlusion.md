# ADR-0011 — Ambient occlusion (Phase 5, slice 6)

**Date:** 2026-11-14
**Status:** ACCEPTED (implementation + goldens + gates; ARM64 hardware NOT VERIFIED)
**Scope:** Mesh-time ambient occlusion. No water, translucency, animated textures,
block-light propagation, atmospheric changes, or sky/fog architecture changes.

---

## 1. Evidence

| Claim | Class | Source |
|---|---|---|
| Material instances expose `ambient_occlusion` (default **true**) and accept a float exponent; AO creates shadows around/under blocks and the exponent is applied to the AO value | **VERIFIED_OFFICIAL** | `documentation/Blocks.html`, `metadata/json_schemas/server/common/1.26.20/Material Instance.json` |
| `resource_pack/blocks.json` sets `ambient_occlusion_exponent` on 36 entries (leaves 0.8, sandstone 1.0, crying obsidian 2.0) | **VERIFIED_IMPLEMENTATION** (measured) | full scan |
| Bedrock’s exact corner kernel, occluder rules and final combination stage | **UNKNOWN** | no official algorithm |
| BREAD’s 3-neighbour corner kernel, level mapping, opt-in policy and tint-alpha storage | **INFERRED / BREAD-specific** | this ADR |

No Bedrock AO parity is claimed.

---

## 2. Data model and policy

`bread-resources::block_table::AmbientOcclusion`:

```text
Off                                  // default for all existing fixture blocks
On { exponent }                      // true => 1.0; number or {"exponent": f32}
```

- Exponent validated finite, `0.01..=32.0`.
- Existing fixture blocks have no AO field → **Off**, so all 17 pre-existing
  goldens remain pixel-identical.
- New fixture-only blocks opt in:
  - `bread:ao_stone` (opaque classic, exponent 2.0)
  - `bread:ao_control` (identical, AO Off)
  - `bread:ao_leaves` (alpha-cutout cube, exponent 2.0)
  - `bread:ao_pbr` (PBR metal cube, exponent 2.0)
- No blocks were added to the shared fixture world; the AVD scene is unchanged.

---

## 3. AO computation (mesh time)

For each emitted **full-cell** face:

1. Only apply when the face lies on the block cell boundary and spans the
   full cell in both tangent axes. Partial slab/stair sub-faces get AO = 255
   (documented limitation).
2. For each of the four face corners, sample the three adjacent cells in the
   layer in front of the face: side A, side B, diagonal corner.
3. A sample occludes only when it is a **full opaque cube**
   (`Occlusion::Full` + `GeometrySpec::Cube`). Glass, leaves, plants, slabs and
   other partial/cutout geometry do not occlude.
4. Level = `3` if both sides occlude, else `sideA + sideB + corner`.
5. `ao = ((3 − level) / 3) ^ exponent`; quantize to `0..255`.
6. Store per-face, per-corner AO in the **alpha channel of the existing tint
   attribute** (24-byte vertex unchanged).

The world is read across section boundaries, so seams are handled by
authoritative world state. AO is independent of mesh iteration order.

CMake-style `face_corners`/`face_axes` helpers exist in `bread-render::mesh`;
they are used by both emission and AO.

### Discovered pre-existing defect

While validating corner ordering, the west-face quad was found to duplicate its
last corner (a degenerate second triangle). Fixing it changes existing goldens
(`shapes`, `lighting_sun_*`), so it was **not** included under this slice’s
“existing goldens pixel-identical” requirement. It is recorded here for a
separate corrective slice. AO tests cover all levels and use the intact faces;
the west-face rendering bug is independent of AO.

---

## 4. Shader integration

- `tint.rgb` remains biome tint; `tint.a` is AO.
- `fs_opaque` multiplies albedo RGB by tint RGB and AO.
- `fs_cutout` discards on **texture alpha** (never tint alpha), then applies
  tint RGB and AO. Silhouettes are unchanged.
- PBR opaque/cutout multiply the shaded colour by AO before fog.
- Fog/sky logic untouched; AO is applied before fog.
- No additional vertex attributes, pipelines, or per-frame GPU work.

---

## 5. Validation

New goldens:
- `ao_on_320x180.png` — AO floor/inside-corner showcase (exponent 2.0)
- `ao_off_320x180.png` — identical geometry with AO off
- `ao_materials_320x180.png` — classic/cutout/PBR strips with AO

Measured:
- AO-on vs AO-off showcase: mean diff **3.79**, mean content luma **125.55 vs
  129.34**, **2,689** darker pixels.
- Cutout/PBR AO scene: content mean diff **3.55**, silhouette pixels identical
  (**28,351 → 28,351**), proving AO does not alter coverage.
- Mesh tests cover all 8 side/corner combinations, exponent curve, interior and
  external corners, cross-section occluders, non-occluders (glass), repeated-mesh
  determinism, and AO-disabled neutrality.
- All **17 pre-existing goldens pass pixel-identically**; total golden suite 22/22.
- CPU mesh cost (release host, 64-block floor + walls): **0.41 ms/mesh AO on vs
  0.15 ms/mesh off**; vertex/index counts identical, vertex size exactly **24 bytes**;
  zero additional draw calls.
- Workspace tests 221/221; samples-gated 9/9; Clippy `-D warnings` clean; APK
  audit 36 BREAD-authored files; reproducible builds; AVD harness in the report.

---

## 6. Limitations

1. Bedrock’s AO kernel is undocumented; BREAD’s kernel is INFERRED, not parity.
2. AO is only applied to full-cell boundary faces; slabs/stairs sub-faces and
   cross plants do not receive AO.
3. AO affects albedo/shaded colour with a final multiplier; exact Bedrock
   composition order is unknown.
4. No smooth block-light propagation, coloured light, or face dimming.
5. No AO for translucent/water materials (none rendered yet).
6. The pre-existing west-face quad defect was corrected in the separate
   ADR-0012 corrective slice; three goldens necessarily changed.
7. ARM64 hardware validation is **NOT VERIFIED**.
