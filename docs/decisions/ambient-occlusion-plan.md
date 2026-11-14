# Phase 5 slice 6 — Ambient Occlusion implementation plan

**Date:** 2026-11-14
**Status:** PLAN ONLY — awaiting approval. No production code changed.
**Predecessor:** Phase 5 slices 1–5 accepted; sky/fog optimization is **BLOCKED ON
PHYSICAL ARM64 HARDWARE VALIDATION** and is out of scope here.

---

## 1. Why ambient occlusion is the next milestone

Phase 5's remaining items are AO, water, transparency, animated textures and
specialized block rendering. Water/transparency are explicitly deferred until
the rendering performance strategy is validated, and sky/fog optimization is
hardware-blocked. **Ambient occlusion is the next item that is neither deferred
nor dependent on unverified sky performance.**

It is also a material/lighting fidelity feature with official evidence and no
per-frame GPU cost: AO can be baked at mesh time, keeping the runtime budget
stable for simulation work.

---

## 2. Evidence

| Claim | Class | Source |
|---|---|---|
| Material instances expose `ambient_occlusion` (default **true**) and accept a float exponent | **VERIFIED_OFFICIAL** | `documentation/Blocks.html`, `metadata/json_schemas/server/common/1.26.20/Material Instance.json` |
| The exponent is applied to the AO value after lighting; AO creates shadows around/under blocks | **VERIFIED_OFFICIAL** (description), exact formula **UNKNOWN** | same |
| `blocks.json` sets `ambient_occlusion_exponent` on 36 block entries (e.g. leaves 0.8, sandstone 1.0, crying obsidian 2.0) | **VERIFIED_IMPLEMENTATION** (measured) | full scan of `resource_pack/blocks.json` |
| The classic voxel corner-occlusion kernel (side/corner neighbours, 0–3 level) is Bedrock's exact algorithm | **INFERRED** | no official kernel in samples/docs |
| Applying AO as a multiplier to the final shaded color before fog | **INFERRED / BREAD-specific** | no official combination stage documented |

No Bedrock AO parity is claimed. The feature will be explicitly labelled
INFERRED where the algorithm is chosen by BREAD.

---

## 3. Proposed data model

Add a per-block AO setting to the BREAD block table:

```json
"bread:ao_stone": {
  "geometry": "cube",
  "occlusion": "full",
  "material": "opaque",
  "textures": "face_top",
  "ambient_occlusion": true,          // or { "exponent": 0.8 }
  ...
}
```

Representation:

```text
AmbientOcclusion::Off                       // default for existing fixture entries
AmbientOcclusion::On { exponent: f32 }      // exponent validated > 0 (e.g. 0.8, 1.0, 2.0)
```

- Existing fixture blocks stay **Off** by default → all 17 existing goldens
  remain pixel-identical.
- A new fixture block (e.g. `bread:ao_stone`) opts in, with a dedicated AO
  showcase scene/golden.
- Samples-derived material tables can later set the official default (true) and
  exponents; this slice does not change the samples world.

---

## 4. AO computation

At mesh time, for each emitted face and each of its four corners:

1. Sample the three cells adjacent to that corner in the plane **in front of**
   the face: side A, side B and the corner cell.
2. Occluders are only full-opaque cube cells (`Occlusion::Full` + cube geometry).
   Glass, leaves, plants and other partial/cutout geometry do not occlude.
3. Occlusion level:
   `level = if sideA && sideB { 3 } else { sideA + sideB + corner }`.
4. Base AO: `ao = (3 − level) / 3` (0 = fully occluded corner, 1 = open).
5. Apply the material exponent (official property): `ao = ao.powf(exponent)`.
6. Bake `ao` into the existing vertex **tint alpha channel** (currently always
   255 and unused by shaders). This avoids growing the 24-byte vertex, adds no
   new attribute or pipeline, and keeps memory/bandwidth unchanged.

Shaders:
- `fs_opaque`: `albedo * tint.rgb * tint.a` before fog.
- `fs_cutout`: tint RGB for colour, texture alpha for coverage, then multiply
  colour by `tint.a`; discard before fog remains unchanged.
- PBR entries: multiply the shaded colour by `tint.a` before fog.
- Sky/fog: unchanged; fog is applied after AO.

Cross-section seams use the existing world neighbour lookups; tests must cover
adjacent sections and chunk borders. The compute is deterministic and depends
only on authoritative world state + block table.

---

## 5. Work plan

### Step 1 — Data model and parser
- `AmbientOcclusion` type in `bread-resources::block_table`; parse
  `ambient_occlusion` as `false` / `true` / `{ "exponent": f32 }`.
- Validate exponent (`> 0`, finite, reasonable upper bound).
- Thread into `BlockDef` / `BlockVisual`.
- Unit tests: off/default, boolean, exponent, invalid values.

### Step 2 — Mesh-time AO
- Add a face-corner AO sampler in `bread-render::chunk` (pure helper).
- Wire per-face corner levels into `VoxelBox` / `emit_boxes`, writing tint alpha.
- Preserve tint RGB for biome tint.
- Tests: open corner = 255, one/two/three occluders, exponent curve,
  cross-section neighbour, cutout/glass non-occluders, deterministic repeat.

### Step 3 — Shader integration
- Update the four world fragment entries to use tint alpha as AO; no new
  pipelines or vertex attributes.
- Verify vertex layout/stride unchanged (24 bytes) and tint alpha semantics
  documented.
- Confirm existing goldens are byte-identical (AO off by default).

### Step 4 — Fixture + goldens
- Add an authored AO showcase: an overhang/corner/step arrangement using a new
  `bread:ao_stone` block, plus a matching no-AO control.
- Add `ao_320x180.png` and an AO-off control golden; quantitative checks:
  corner/recessed pixels darker than exposed pixels, with exponent differences.
- Do **not** modify existing golden images.

### Step 5 — Validation gates
- Workspace tests, samples-gated tests, all goldens (existing 17 unchanged +
  new AO goldens), Clippy `-D warnings`, formatting.
- arm64 + x86_64 Android builds; APK asset audit; reproducibility hashes.
- AVD harness 4/4.
- Measure mesh-time cost (host debug/release) and vertex-byte delta (expected
  **zero**); AVD frame pacing remains software-only, not hardware performance.
- ARM64 hardware: **NOT VERIFIED**; AO is baked so no new GPU path is added,
  but device benchmarking remains future work.

---

## 6. Non-goals / explicit deferrals

- Water, general translucency, clouds, stars, additional atmospherics.
- Animated textures, specialized block rendering (later Phase 5 slices).
- Sky/cubemap/LUT optimization (hardware-blocked).
- Smooth block-light propagation, colored lighting, or directional shading
  beyond the existing lighting model.
- AO for translucent/water materials.

---

## 7. Risks and mitigations

| Risk | Mitigation |
|---|---|
| Exact Bedrock AO kernel unknown | Label INFERRED; isolate base kernel behind a helper; golden/quantitative tests; document differences |
| Reusing tint alpha could affect cutout alpha | Compute colour from tint RGB, coverage from texture alpha; add explicit cutout tests and keep existing goldens |
| Cross-section seams | Neighbour lookups through `World`; dedicated seam tests |
| Mesh CPU cost | Measure before/after; cache neighbour visual lookups if needed; AO only for opted-in blocks |
| Golden churn | Default off; existing blocks unchanged; new AO-specific goldens only |
| Performance impact on low-end devices | Baked AO has no per-frame GPU cost and unchanged vertex size; measure mesh time |

---

## 8. Approval gate

No code will be written until this plan is approved. On approval, execution
starts with Step 1 and stops at each validation gate before merging.
