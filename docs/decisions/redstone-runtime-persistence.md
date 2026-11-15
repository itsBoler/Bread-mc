# ADR-0032 — Redstone runtime and scheduler persistence (`BREADSIM1`, Phase 8l)

**Date:** 2026-11-15
**Status:** ACCEPTED INCREMENT — in-flight redstone timers and queued updates now survive engine save/restore and resume deterministically.
**Scope:** `bread-simulation` state snapshots, `bread-runtime::simulation_state` container, `bread-runtime::vanilla_redstone` runtime codec, engine save/restore.

---

## 1. Evidence

Persistence behavior is BREAD-defined; Bedrock's save format and timer
serialization are not published.

| Item | Classification |
|---|---|
| `BREADSIM1` container format | BREAD-defined |
| Runtime timer/pulse fields persisted | VERIFIED_IMPLEMENTATION |
| Continuation equivalence after restore | VERIFIED_IMPLEMENTATION (tests) |
| Bedrock save-format compatibility | UNKNOWN / not attempted |

---

## 2. Persisted state

### Container

`BREADSIM1`:

```
magic "BREADSIM" · version · world_len · world bytes · sim_len · sim bytes
```

Raw `BREADW01` snapshots remain accepted by `Engine::restore_world` for
backward compatibility; they reset runtime queues/timers/tick to zero.

### Simulation blob

- scheduler tick;
- pending block-update queue entries (`fire_tick`, insertion `sequence`, pos,
  kind) and `next_sequence`;
- `block_updates_processed` / `redstone_changes` counters;
- optional redstone runtime bytes.

### Redstone runtime blob

- repeaters: facing/delay, machine delay/output/last-sampled, ordered pending
  transitions `(due, output)`;
- torches: attachment, lit/last-support, pending transition, off-event window,
  burned-out flag;
- comparators: runtime analog output level per position;
- observers: facing, last-seen front state, powered, pulse deadline;
- pistons: facing/sticky, extended, pending action deadline/value;
- redstone tick counter.

Encoding is deterministic (block-position order), versioned and validated for
truncation, duplicate positions, invalid faces/delays/outputs, sequence
collisions and trailing bytes.

---

## 3. Intentionally reconstructed

- World block states and entity store come from the nested `BREADW01` v2 blob.
- Wire/lamp power is recomputed from restored component states on the next
  tick.
- Chunk streamer state resets (authoritative world chunks persist).
- Scheduler accumulator/wall-clock remainder resets; only the tick counter is
  authoritative.
- `Game`/Android player snapshot (`BREADP01`) is separate and currently does
  not include a world simulation snapshot.

---

## 4. Deterministic continuation tests

For each case, an uninterrupted engine and a save/restored engine are advanced
the same number of ticks and compared block-for-block:

- 4-redstone-tick repeater scheduled but not yet fired;
- torch pending off transition;
- active observer pulse;
- pending piston action;
- analog comparator output (12) feeding a wire/lamp;
- seven queued neighbour updates from a block edit.

All pass; subsequent `RunSummary` tick/update counters match.

---

## 5. Validation

- **382** workspace tests (+14), **10/10** samples-gated, **30/30** goldens
  unchanged; Clippy/fmt clean.
- Runtime codec round-trip/corruption tests; queue snapshot/sequence tests;
  scheduler tick restore test.
- APK: clean-room reproducible arm64 `29e5a49b…`, x86_64 `51849b10…`;
  44-file audit; AVD harness 4/4.

## 6. Limitations

1. Runtime snapshots are engine-only; Android's `BREADP01` player save does not
   yet include a world/simulation snapshot.
2. Tick rate is not stored in the container; restore uses the current engine
   configuration.
3. Chunk streamer state is reconstructed/reset rather than persisted.
4. No Bedrock save-format compatibility or live-client timer comparison.
5. ARM64 hardware performance remains **NOT VERIFIED**.
