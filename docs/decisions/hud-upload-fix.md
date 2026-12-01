# ADR-0041 — HUD upload fix and panel regression (Phase 7j)

**Date:** 2026-11-15
**Status:** ACCEPTED INCREMENT — fixed a real overlay upload skip; crafting panel visual confirmation remains open.
**Scope:** `bread-render::RenderWorld::set_ui`, UI panel golden, harness foreground capture.

---

## 1. Evidence

| Item | Class |
|---|---|
| `set_ui` equality early-return could skip changed overlays | VERIFIED_IMPLEMENTATION bug |
| Large translucent panel renders through the UI pipeline | VERIFIED_IMPLEMENTATION (golden) |
| Crafting panel visible in AVD screenshot | **NOT VERIFIED** |

---

## 2. Implementation

- Removed the `overlay == self.ui_overlay` early return in `set_ui`; every changed overlay is uploaded. This fixes the case where the panel was present in the CPU overlay but its buffers were never created.
- Added `ui_panel_320x180.png` golden with a large translucent panel.
- Added `set_ui_uploads_each_changed_overlay` unit test.
- Harness screenshot fixture now explicitly resumes the activity before capture to avoid launcher captures.

---

## 3. Validation

- **414** workspace tests (+1), **10/10** samples-gated, **33/33** goldens
  (prior 32 unchanged + ui_panel), Clippy/fmt clean.
- Clean-room APKs unchanged from Phase 7i: arm64 `b5a2d385…`, x86_64 `e1562aa2…` (test/harness-only changes after build).
- AVD harness in this environment intermittently exits the app/captures the launcher; the crafting panel visual is still not confirmed.

## 4. Limitations

1. Crafting panel visual confirmation remains open; do not treat crafting UI as visually complete.
2. Harness process-exit/launcher capture is an environment flake, not a rendering result.
3. ARM64 hardware performance and Bedrock parity remain **NOT VERIFIED**.