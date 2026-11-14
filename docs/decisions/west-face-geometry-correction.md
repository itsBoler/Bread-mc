# ADR-0012 — West-face geometry correction (Phase 5 corrective slice)

**Date:** 2026-11-14
**Status:** ACCEPTED (geometry corrected; affected goldens regenerated and documented)
**Scope:** Corrective work only. No new rendering features, no vertex-format change,
no sky/fog changes. Sky/fog optimization remains **BLOCKED ON PHYSICAL ARM64
HARDWARE VALIDATION**.

---

## 1. Defect

`faces_def` in `bread-render::mesh` generated the **west (−X)** face with a
duplicated final corner:

```text
before: [mn0,mx1,mn2], [mn0,mx1,mx2], [mn0,mn1,mn2], [mn0,mn1,mn2]
after:  [mn0,mx1,mn2], [mn0,mx1,mx2], [mn0,mn1,mx2], [mn0,mn1,mn2]
```

The second triangle of every west face was therefore degenerate (zero area), so
half of each west face was missing. The defect is independent of AO; it was
discovered during the Slice-6 corner verification and intentionally deferred
until this corrective slice.

No vertex-format change is involved: west faces still emit 4 vertices and 2
triangles (24 bytes/vertex).

---

## 2. Tests added

In `bread-render::mesh`:

- **`all_six_faces_have_four_distinct_coplanar_corners`** — every face has four
  unique corners, each on the correct normal plane and both tangent bounds.
- **`all_six_faces_wind_outward_with_correct_uvs`** — for all six faces:
  both triangles non-degenerate, both wind outward (normal dot > 0.99), and the
  four vertices carry the expected `(u0,v0)…` UV order.
- **`face_geometry_is_translation_invariant_at_section_boundaries`** — face
  corners at a section-boundary origin differ from an interior box only by the
  exact translation; no shape drift.
- **`section_boundary_cube_keeps_all_six_faces`** (`chunk` tests) — an isolated
  cube at (15,0,15) emits 6 faces, 24 vertices and 36 indices.

Existing adjacent-face/chunk culling tests continue to pass; all 19 unaffected
goldens remain pixel-identical.

---

## 3. Golden changes — only genuinely affected images

A full golden run with the correction produced exactly three failures; all other
19 goldens passed pixel-identically. The affected goldens are the only reference
scenes whose cameras expose west faces:

| Golden | Changed pixels | Bounding box | Why |
|---|---:|---|---|
| `shapes_320x180.png` | 457 | (180,63)–(295,130) | west faces of shape-showcase blocks were half-missing |
| `lighting_sun_high_320x180.png` | 2,073 | (145,19)–(249,151) | camera looks from −X/−Z, exposing the metal/rough west faces and plinth |
| `lighting_sun_low_320x180.png` | 2,073 | (145,19)–(249,151) | same scene, different sun angle |

Pixel maxima were 255 and 200 respectively. Visual inspection shows the west
faces are now fully filled; no unrelated scene content changed. The other 19
goldens (world, tint, AO, PBR, sky/fog, ambient lighting, etc.) are unchanged.

The three images were regenerated intentionally. An accidental update-all run
was reverted; the final commit contains only these three golden files.

---

## 4. Verification

- All 22 golden tests pass with only the three corrected images updated.
- 19 prior goldens remain pixel-identical.
- Geometry tests verify all six orientations, winding, UV mapping, coplanarity,
  section-boundary translation, and six-face chunk boundary output.
- No vertex size change: `Vertex` remains 24 bytes; west faces still emit 24
  vertices/36 indices per cube. No draw-call or per-frame GPU change.
- **225 workspace tests** and **9 samples-gated tests** pass; Clippy
  `-D warnings` clean; formatting clean.
- arm64 and x86_64 builds succeed; **36-file** BREAD-only asset audit passes.
- Clean-room reproducibility: arm64 `494ad475…`, x86_64 `177d1489…`
  (warm and clean builds agree).
- AVD harness **4/4 PASS (19 s)**; 8 draw calls, 11,436 verts, 5,718 tris;
  screenshot `docs/validation/phase5-westface-avd.png` (software renderer).
- Sky/fog optimization remains hardware-blocked; no water/translucency or new
  atmospheric features were introduced.

---

## 5. Limitations

- This fix corrects only the west-face corner duplication; no other geometry
  semantics were changed.
- Normals are geometric (derived from winding), not stored per vertex; the tests
  validate the outward winding that produces them.
- AO behavior on west faces remains governed by the same full-cell face rules;
  the corrected west quad now renders both triangles.
- ARM64 hardware validation remains **NOT VERIFIED**.
