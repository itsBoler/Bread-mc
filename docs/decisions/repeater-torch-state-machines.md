# ADR-0024 — Official-guide repeater/torch state machines (Phase 8c)

**Date:** 2026-11-14
**Status:** ACCEPTED INCREMENT — guide-derived, scheduled repeater/torch behavior with P/C-tick phasing; not wired to vanilla block states and not validated against a live Bedrock client.
**Scope:** `bread-simulation::redstone::{Repeater, RedstoneTorch}`, component corpus, redstone reference record.

---

## 1. Evidence

See `docs/references/redstone-reference.md` for the full record.

| Claim | Source | Class |
|---|---|---|
| Repeater output 15 for input ≥ 1, delay 1–4 redstone ticks, only front output | Microsoft Learn "Guide to Redstone" (2024-03-28) | **VERIFIED_OFFICIAL (guide-level)** |
| Short pulses extended / short off-pulses suppressed | Same guide | **VERIFIED_OFFICIAL (guide-level)** |
| Bedrock `repeater_delay` 0..3 = redstone ticks − 1; cardinal facing | Minecraft Wiki Bedrock block states | **COMMUNITY_DOCUMENTED** |
| P-tick (odd) read, C-tick (even) write | Minecraft Wiki Redstone mechanics/Tick | **COMMUNITY_DOCUMENTED** |
| Torch off when its support block is powered; ~1 redstone-tick delay | Microsoft Learn + community timing | **VERIFIED_OFFICIAL + COMMUNITY_DOCUMENTED** |
| Exact update ordering, torch burnout, comparators, observers, pistons, locking | — | **UNKNOWN / not implemented** |

No Java Edition behavior was assumed.

---

## 2. Implementation

### Repeater

- `Repeater::new(1..=4)`; `delay_redstone_ticks()`.
- Input is sampled on odd P-ticks; a 1+ input requests output 15, otherwise 0.
- Output writes occur on even C-ticks; the first due tick is
  `P + 2×delay − 1`.
- A transition queue implements pulse extension and short-off suppression:
  while a transition is pending, an opposite input appends the reverse
  transition one full delay after the pending one. This gives short pulses a
  minimum width of the configured delay.
- Output power is always 0 or 15.

### Torch

- Starts lit; samples its support block on P-ticks and flips after one
  redstone tick (write on the next C-tick).
- No burnout/re-ignition model.

### Corpus

- `tests/reference/behavioral/redstone-components/*.json` cases cite the
  reference record; a runner applies inputs per game tick, records output
  changes and compares expected `(tick, value)` sequences.
- Cases: repeater delay 1, delay 4, pulse extension, short-off suppression,
  torch toggle.

---

## 3. Validation

- **326** workspace tests (+8), **10/10** samples-gated, **30/30** goldens
  unchanged; Clippy `-D warnings`, formatting clean.
- Repeater unit tests cover delay, weak-input boost, pulse extension,
  short-off suppression, invalid delays and P/C phase timing.
- Torch unit test covers off/on at one redstone tick.
- Component corpus runner passes 5 evidence-tagged cases; graph corpus remains
  green.
- APK rebuilt with the new simulation code: 44-file BREAD-only audit;
  clean-room reproducible `b07d9116…` (arm64), `10eea66c…` (x86_64);
  AVD harness 4/4.

## 4. Limitations

1. State machines are standalone: no vanilla repeater/torch block states,
   placement, support checks, world updates or rendering yet.
2. No repeater locking, comparator modes, observer pulses, piston movement,
   torch burnout, quasi-connectivity or multi-component update ordering.
3. P/C phasing is a two-tick model; exact Bedrock edge-case scheduling is not
   verified.
4. No live Bedrock reference was available; "VERIFIED_OFFICIAL" applies to the
   guide's stated behavior, not to a runtime comparison.
5. ARM64 hardware performance remains **NOT VERIFIED**.
