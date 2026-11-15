# Redstone Update-Order Research Track

**Status:** ACTIVE RESEARCH — **no Bedrock update-order parity claim**.
**Updated:** 2026-11-15
**Related:** `docs/references/redstone-reference.md`, ADR-0028, ADR-0032.

## 0. Rule

BREAD currently executes a deterministic BREAD-defined phase order. That order
must not be promoted to Bedrock behavior because it makes BREAD tests pass.
Every hypothesis below remains **UNKNOWN** until a reproducible live Bedrock
reference observation is recorded.

## 1. Current BREAD execution order

Per game tick (`VanillaWireSystem::step`):

1. scan loaded sections in `(chunk x, chunk z, section y, local y, z, x)`;
2. repeaters and torches: P-tick sampling, C-tick writes;
3. comparators: bounded fixed-point passes (16);
4. wires/lamps recompute;
5. observers detect post-update front states, then wire/lamp second pass;
6. pistons act and move blocks;
7. final wire/lamp recompute.

This is a BREAD-defined deterministic order, documented in ADR-0028.

## 2. Questions requiring a live reference

- Which components write before/after others within one game tick?
- How are same-tick neighboring updates ordered (distance, insertion, direction)?
- Are comparator chains settled in one pass or scheduled across ticks?
- Does an observer detect a block change produced later in the same tick?
- Does piston movement update observers/wires before or after head placement?
- How do repeater locking and comparator output updates interleave?
- How do updates cross chunk boundaries?
- What is the exact P-tick/C-tick read/write phase for each component in the
  target Bedrock version?

## 3. Competing hypotheses

| ID | Hypothesis | Current status |
|---|---|---|
| H1 | BREAD phase order (repeater/torch → comparator → wire → observer → piston) approximates Bedrock | INFERRED / unverified |
| H2 | Bedrock schedules all component changes as ordered block updates, with wire/consumer passes separate | COMMUNITY-conceptual / unverified |
| H3 | Comparator chains settle only on later ticks, not within one tick | INFERRED alternative / unverified |
| H4 | Observer detects only pre-existing changes at its phase, not changes produced later in the same tick | INFERRED alternative / unverified |
| H5 | Piston head placement drives an immediate neighbor update before other component phases | INFERRED alternative / unverified |
| H6 | Cross-chunk ordering is distance/direction-dependent | UNKNOWN |

No hypothesis has been selected as Bedrock truth.

## 4. Reproducible fixtures

All fixtures are canonical-state JSON or deterministic Rust scenarios:

- `tests/reference/behavioral/vanilla-redstone/wire_line.json`
- `.../repeater_delay.json`
- `.../repeater_pulse_extension` component case
- `.../repeater_locking_holds.json`
- `.../comparator_drive.json`, `comparator_side_blocks.json`
- `.../observer_pulse_on.json`, `observer_pulse_off.json`
- `.../piston_push.json`, `sticky_slime_retract.json`
- `.../combined_repeater_comparator.json`
- Engine continuation tests in `crates/bread-runtime/src/engine.rs`

## 5. Observation record template

For a live Bedrock run, record:

```text
reference_version:
edition/device:
world_seed_or_superflat:
coordinates_and_facing:
blocks_and_states:
input_sequence: [tick, action/state]
observed_transitions: [tick, block_pos, old_state, new_state]
tick_rate_and_phase_notes:
screenshot_or_video:
evidence_class: VERIFIED_OFFICIAL | COMMUNITY_DOCUMENTED | INFERRED | UNKNOWN
limitations:
```

No row may be marked directly verified without this record.

## 6. Promotion rules

1. A behavior may be promoted only with a reproducible reference record.
2. If a reference disagrees with BREAD, the corpus gets a failing case first.
3. Internal BREAD fixtures are regression tests, not Bedrock evidence.
4. Unresolved disagreements stay **UNKNOWN** and are listed here.
