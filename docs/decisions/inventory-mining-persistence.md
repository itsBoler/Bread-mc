# ADR-0030 — Hotbar stacks, held breaking/drops and player persistence (Phase 7c)

**Date:** 2026-11-15
**Status:** ACCEPTED INCREMENT — first playable survival-ish interaction loop; no Bedrock timing/tool parity claim.
**Scope:** `bread-runtime` inventory/mining/player-state, HUD count digits, Android content-rect touch mapping + app-private persistence.

---

## 1. Evidence

| Item | Source | Class |
|---|---|---|
| Block hardness metadata | BREAD block table / samples-derived definitions | **VERIFIED_IMPLEMENTATION** |
| Break time = `max(0.05s, hardness × 0.25s)` | BREAD-defined | **INFERRED** |
| Stack max 64 / hotbar count model | Community/vanilla-observed convention; BREAD implementation | **COMMUNITY_DOCUMENTED / INFERRED** |
| Dropping a broken block directly into the hotbar | BREAD simplification | **BREAD-defined** |
| `BREADP01` player/hotbar persistence layout | BREAD format | **BREAD-defined** |
| Touch coordinates are activity-content-relative | Android platform behavior; fixed via `content_rect` | **VERIFIED_IMPLEMENTATION** |
| Bedrock break timing/tools/drop entities/crafting UI | Not implemented | **UNKNOWN** |

---

## 2. Implementation

### Inventory stacks

- `ItemStack { state, count }`, max 64.
- `Inventory` stores nine optional stacks; `add_item` fills matching stacks then
  empty slots and returns leftovers.
- Placement consumes one item from the selected stack; empty stacks clear.
- HUD draws 3×5 bitmap digits for counts > 1 and retains deterministic
  pseudo-item colours (icons remain placeholders).

### Held breaking and drops

- `MiningProgress` tracks the current target and elapsed time; changing target
  or releasing resets it.
- Hardness is resolved once per state id from the block table.
- Hardness 0 breaks on the first tick; otherwise BREAD-defined seconds.
- Completed breaks clear the block, notify the mesher, sync redstone, and add
  the broken state to the hotbar (lost with a warning when full).
- Touch break tracks a held pointer (`break_held`) and is sampled on each fixed
  simulation tick; placement remains one-shot.

### Player persistence

- `BREADP01` stores player position/velocity/yaw/pitch/on-ground, selected
  slot, and nine stacks by canonical state name + count.
- Decode validates magic/version, finite values, slot range, counts and known
  states; truncated/corrupt files are rejected.
- Android restores from `app.internal_data_path()/bread_player.dat` at renderer
  bootstrap and saves on pause/destroy.
- Touch zones now use `AndroidApp::content_rect()` so MotionEvent coordinates
  align with the content area (fixes hotbar taps under a status bar).

---

## 3. Validation

- **366** workspace tests (+7 over the redstone baseline), **10/10**
  samples-gated, **30/30** goldens unchanged; Clippy/fmt clean.
- Stack fill/consume/leftover tests, mining reset/completion/timing tests,
  `BREADP01` round-trip/corruption tests.
- AVD x86_64: harness 4/4; hotbar tap selected slot 5; pause wrote
  `bread_player.dat` with selected byte 5; force-stop/relaunch restored the
  slot and log confirmed `player state restored`; HUD stack counts visible.
- Clean-room reproducible APKs: arm64 `6c124858…`, x86_64 `4a703a4b…`;
  44-file BREAD-only asset audit.

## 4. Limitations

1. Item icons are placeholder colours, not texture/model icons.
2. No item entities, tools/durability, correct Bedrock break times, block drops
   tables, or tool requirements.
3. No crafting UI/data, inventory drag/drop, or hotbar scrolling.
4. No first-person hand/held-item rendering.
5. Player persistence is BREAD-specific and does not read/write Bedrock saves.
6. Dropped blocks go directly to the hotbar; a full hotbar loses the drop.
7. Cut/copy/paste remains unverified; Bedrock parity and ARM64 hardware
   performance remain **NOT VERIFIED**.
