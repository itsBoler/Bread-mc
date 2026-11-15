# ADR-0026 — Comparator, observer, repeater locking and torch burnout (Phase 8f–8h)

**Date:** 2026-11-15
**Status:** ACCEPTED INCREMENT — analog compare/subtract, observer pulses, side locking and inferred burnout are implemented in the isolated/headless simulation. Not a live-client parity claim.
**Scope:** `bread-simulation::redstone`, `bread-runtime::vanilla_redstone`, world corpus.

---

## 1. Evidence

| Behavior | Source | Class |
|---|---|---|
| Comparator outputs the back signal strength; side input compares/subtracts; mode bit | Microsoft Learn "Guide to Redstone" (2024-03-28) | **VERIFIED_OFFICIAL (guide-level)** |
| Comparator state names/properties (`unpowered/powered_comparator`, cardinal direction, output_lit_bit, output_subtract_bit) | Bedrock Samples + Microsoft Learn block-state listing | **VERIFIED_OFFICIAL (schema/listing)** |
| Repeater locked by a powered repeater/comparator pointing into its side; holds output | Minecraft Wiki Redstone Repeater (accessed 2026-11-15) | **COMMUNITY_DOCUMENTED** |
| Observer emits a short pulse from its back when the front block changes | Minecraft Wiki/community redstone docs | **COMMUNITY_DOCUMENTED** |
| Observer `minecraft:facing_direction` / `powered_bit` state names | Bedrock Samples + Microsoft Learn listing | **VERIFIED_OFFICIAL (schema)** |
| Torch burns out after >8 off transitions in 60 game ticks; wakes on update | Minecraft Wiki/community docs; Bedrock self-loop nuance | **COMMUNITY_DOCUMENTED / INFERRED** |
| Exact comparator/observer phase and update order, Bedrock burnout self-loop/wake details, comparator block entity output strength | — | **UNKNOWN / partially inferred** |

No Java Edition behavior was assumed for Bedrock-specific edge cases.

---

## 2. Implementation

### Comparator

- Registers all 32 canonical comparator states (powered/unpowered × four
  cardinal directions × lit × subtract).
- Analog transfer function: compare mode returns the back level unless the
  side is stronger (then 0); subtract returns `back - side` clamped at 0.
- Side inputs are the maximum power of the two perpendicular cells; back is
  the opposite cell. Powered comparator states drive the front only.
- Comparator chains iterate to a fixed point (bounded 16 passes) within a
  game tick; the `output_lit_bit`/powered state is written back.
- A powered comparator pointing into a repeater side locks it.

### Observer

- Registers all 12 canonical observer states (six facings × powered).
- Tracks the block state in front; on change, emits a 1-redstone-tick (2 game
  ticks) pulse from the back. Pulses are written back as `powered_bit` and feed
  the graph as a back-facing producer.
- First observation initializes the last-seen state without a spurious pulse.

### Repeater locking

- `Repeater::tick_with_lock` freezes output and discards pending transitions
  while locked; unlocking resumes sampling on the next P-tick.
- World lock detection checks powered repeater/comparator neighbors pointing
  into either side.

### Torch burnout

- Tracks off transitions in a 60-game-tick window. More than eight burns the
  torch out; further inputs are ignored.
- `wake(support_powered)` clears burnout/events and restores the inverted
  state; this API is not yet wired to world block-update notifications.

---

## 3. Validation

- **350** workspace tests (+1 burnout over the comparator/observer commit),
  **10/10** samples-gated, **30/30** goldens unchanged; Clippy/fmt clean.
- Unit tests: comparator compare/subtract truth table, comparator drive/off,
  stronger-side blocking, observer pulse timing, locking hold/resume, torch
  burnout/wake.
- World corpus now includes comparator drive/side-blocking, observer pulse
  on/off, repeater lock hold/unlock, plus wire/repeater/torch cases — all
  canonical-state and evidence-tagged.
- APK: clean-room reproducible arm64 `f831460e…`, x86_64 `6fb4d5dc…`;
  44-file BREAD-only asset audit; AVD harness 4/4.
- Renderer/Game fixture path unchanged.

## 4. Limitations

1. Comparator output strength is held in runtime state; no Bedrock block-entity
   persistence yet. Exact comparator phase/pulse edge cases are inferred.
2. Observers use a simple 2-game-tick pulse and detect post-update states;
   exact Bedrock observer update order is not verified.
3. Torch burnout is isolated (no world block-update wake wiring); Bedrock
   self-power-loop and full recovery nuances remain UNKNOWN.
4. Locking covers powered repeaters/comparators; edge timing and comparator
   lock rules are community-documented, not live-verified.
5. Wire connectivity remains horizontal-only; step-down/`up` is not modelled.
6. No pistons yet; no live Bedrock comparison; ARM64 hardware performance
   remains **NOT VERIFIED**.
