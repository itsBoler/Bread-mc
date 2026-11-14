# ADR-0018 — Player controller, collision, physics and touch (Phase 7a)

**Date:** 2026-11-14
**Status:** ACCEPTED INCREMENT — first-person movement/look/collision implemented; block interaction, inventory and HUD remain Phase 7b.
**Scope:** `bread-runtime` player/touch modules, `bread-resources` collision geometry, Android motion routing. No render pipeline or vertex change.

---

## 1. Evidence

Bedrock does not publish exact movement constants, collision ordering, or
tick integration. This slice is therefore **BREAD-defined infrastructure**;
the controller makes no Bedrock parity claim.

| Item | Class |
|---|---|
| Slab collision boxes (0..8 / 8..16) | **VERIFIED_OFFICIAL** (`slab_type_top` sample shape, mirrored) |
| Wall post `(4,0,4)-(12,16,12)` | **VERIFIED_OFFICIAL** (`wall_up` sample shape) |
| Fence post `(6,0,6)-(10,16,10)` | **VERIFIED_OFFICIAL** (`fence` sample shape) |
| Stair base/step/corner boxes | **INFERRED** (no stair geometry in samples) |
| Door/trapdoor/pane collision | **INFERRED** (same state boxes as rendering) |
| Player hitbox 0.6×1.8, eye 1.62 | Community-documented magnitudes, treated as **INFERRED** |
| Walk 4.317 b/s, gravity 28 b/s², jump 8.4 b/s | **INFERRED**, configurable |
| Tick order Y→X→Z, direct horizontal velocity | BREAD-defined determinism |
| Touch zones (42% joystick / look / jump) | BREAD-defined UX |

---

## 2. Implementation

### Collision geometry (`bread-resources`)

- `BlockDef::collision_boxes_for` now derives `Auto` collision from the
  geometry archetype: full cube, explicit box, slab, stair (shared
  `stair_boxes` used by the renderer), wall post, fence post, open gate
  (passable), and the existing state-driven specialized families.
- `bread_render::shape::stair_boxes` is now a thin wrapper over the shared
  resource definition, so render and collision cannot drift.

### Player controller (`bread-runtime::player`)

- `Player` stores feet-centre position, velocity, yaw, pitch, on-ground.
- `PlayerConfig` owns all tunables (hitbox, eye height, speed, gravity, jump,
  terminal velocity, substep size).
- `PlayerController::tick` applies look deltas, normalises move intent,
  applies gravity/jump, and integrates in bounded sub-steps.
- Each sub-step resolves Y, then X, then Z against overlapping block boxes;
  collisions clamp to the contacted face and zero that velocity component.
- `build_collision_table` resolves one box list per canonical state from the
  same registry/table used by rendering.
- `Player::forward`/`eye_position` are the single camera source.

### First-person camera and touch (`bread-runtime::game`, `bread-android`)

- `Game` owns the player and collision table; spawn is on the fixture island.
- `Game::view_projection` is a first-person camera at the player's eyes.
- `TouchInput` maps screen zones: left 42% virtual joystick, right look drag,
  bottom-right jump button; pointer roles are independent for multi-touch.
- Android drains `InputEvent::MotionEvent` into `AndroidRenderer::on_motion`;
  the frame loop applies look per frame and player ticks at a fixed 20 Hz.

---

## 3. Validation

- **282** workspace tests (+16), **10/10** samples-gated, **28/28** goldens
  unchanged; Clippy `-D warnings`, formatting clean.
- Controller tests: gravity landing, wall face stop at half width, jump
  ascent/landing, ceiling stop, slab landing at 0.5, deterministic identical
  inputs, look clamp/wrap, forward vectors, collision-table construction.
- Touch tests: joystick, accumulated/drained look, jump press/release,
  simultaneous move+look, per-role release, cancel.
- AVD (x86_64 SwiftShader): 4/4 harness pass; direct input verification moved
  `z 24.50 → 20.98` and look `yaw 0° → 27.8°`, `pitch 0° → 18.5°` with no
  crash/fatal logs.
- Clean-room reproducible APKs: arm64 `d3a1da8b…`, x86_64 `40f0c1d2…`;
  40-file BREAD-only asset audit.
- Harness screenshot capture now falls back to `adb exec-out screencap` when
  UiAutomator2 returns a black native-surface frame; the luma assertion still
  fails if both captures are black.

## 4. Limitations

1. Bedrock movement constants, acceleration/friction, auto-step, sprint,
   sneak, swimming, flying and fall damage are not implemented or verified.
2. Collision is axis-aligned box only; entity/player collisions are absent.
3. The player is not rendered (no third-person model/hand) and there is no
   block interaction, inventory or HUD (Phase 7b).
4. Fixture block-table collision for fence/wall uses post boxes without
   neighbour-derived arms; door/trapdoor/pane and stair boxes remain INFERRED.
5. Touch layout is BREAD-defined; no gamepad/keyboard bindings, no UI scaling
   options, no haptics.
6. ARM64 physical-device performance and Bedrock behavioral/visual parity
   remain **NOT VERIFIED**.
