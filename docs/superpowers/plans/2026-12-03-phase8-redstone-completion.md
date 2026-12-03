# Phase 8 Redstone Completion Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Complete dynamic redstone behavior for comparator (fix oscillation, scheduled updates), observer (dynamic pulses), and piston (extension/retraction chains); add integrated circuit tests, revision cache regression tests, and Android x86_64 dynamic validation.

**Architecture:** Modify `crates/bread-runtime/src/vanilla_redstone.rs` to limit comparator to one state change per step (preventing oscillation within the fixed-point loop while allowing chain propagation). Add corpus JSON test cases for subtract mode, clocks, observer-to-piston, repeated piston, independent circuits, save/load during transitions, and revision cache invalidation. No architecture rewrite — reuse existing `VanillaWireSystem`, `PowerGraph`, `Repeater`, `Observer`, `Piston` state machines.

**Tech Stack:** Rust, `bread-runtime`, `bread-simulation`, `bread-world`, corpus JSON runner

**Spec:** `docs/PRD.md` §8.1; `docs/PRD_COMPLETION.md` Phase 8; `docs/audit/phase8-ledger.md`; `docs/audit/prd-gap-analysis.md`

## Global Constraints

- Preserve existing architecture: no rewrite of PowerGraph, TickScheduler, or BlockUpdateQueue
- No speculative compiler; preserve determinism/persistence
- No fabricated Bedrock parity; label BREAD-defined behavior as COMMUNITY_DOCUMENTED or INFERRED
- ARM64 remains deferred; x86_64 Android emulator is primary target
- No arbitrary iteration caps hiding simulation defects
- Exact corpus baseline audit before adding tests

## Review Focus

1. Comparator oscillating within fixed-point loop → one-change-per-step limiting
2. Comparator subtract mode with nonzero side input where side > back (output=0)
3. Observer repeated consecutive pulses (front changes while mid-pulse)
4. Piston blocked by immovable destination (refuses to move)
5. Revision cache stale after block mutation (cache invalidation)
6. Save/load during pending comparator/observer/piston transition

---

### Task 1: Fix Comparator Oscillation

**Files:**
- Modify: `crates/bread-runtime/src/vanilla_redstone.rs:606-646` (comparator fixed-point loop)
- Test: `tests/reference/behavioral/vanilla-redstone/comparator_clock_regression.json` (new)

**Interfaces:**
- Consumes: `self.comparators: BTreeMap<BlockPos, u8>`, `scan.comparators`, `scan.graph.solve()`
- Produces: comparator block state updates, `changed` positions

- [ ] **Step 1: Add `changed_comparators: BTreeSet<BlockPos>` tracking to the fixed-point loop**

  In the comparator fixed-point loop, track which comparators already changed this step. Skip them in subsequent iterations. This prevents oscillation within a single step while allowing chains to propagate via re-scan.

- [ ] **Step 2: Add comparator_clock_regression.json corpus test**

  Comparator in subtract mode with output fed back to side input via wire. After N steps, the comparator must not oscillate unboundedly within a single step — it changes at most once per step.

- [ ] **Step 3: Run comparator regression test to verify it passes**

  Run: `cargo test -p bread-runtime --test vanilla_redstone_corpus vanilla_redstone_world_corpus`
  Expected: all corpus cases pass including comparator_clock_regression

- [ ] **Step 4: Commit**

### Task 2: Comparator Subtract Mode Tests

**Files:**
- Test: `tests/reference/behavioral/vanilla-redstone/comparator_subtract_side_greater.json` (new)
- Test: `tests/reference/behavioral/vanilla-redstone/comparator_subtract_back_greater.json` (new)

**Interfaces:**
- Consumes: corpus JSON runner, VanillaWireSystem::step()
- Produces: pass/fail on comparator subtract transfer function

- [ ] **Step 1: Add comparator_subtract_side_greater.json**

  Back=5, side=10, subtract mode → output=0. Comparator stays unpowered, wire stays off, lamp stays off.

- [ ] **Step 2: Add comparator_subtract_back_greater.json**

  Back=10, side=4, subtract mode → output=6. Comparator powers to level 6, wire gets signal 6, lamp lights (min_power=1).

- [ ] **Step 3: Run tests**

  Run: `cargo test -p bread-runtime --test vanilla_redstone_corpus vanilla_redstone_world_corpus`
  Expected: all pass

- [ ] **Step 4: Commit**

### Task 3: Observer Clock Test

**Files:**
- Test: `tests/reference/behavioral/vanilla-redstone/observer_clock.json` (new)

**Interfaces:**
- Consumes: Observer edge detection, wire feedback loop
- Produces: observer toggles on/off across steps

- [ ] **Step 1: Add observer_clock.json**

  Observer facing a wire that is powered by the observer's own back output. The observer detects the wire state change and pulses. This creates an oscillator where the observer toggles each step.

- [ ] **Step 2: Run test**

  Expected: passes with deterministic toggling behavior

- [ ] **Step 3: Commit**

### Task 4: Observer-to-Piston Circuit Test

**Files:**
- Test: `tests/reference/behavioral/vanilla-redstone/observer_to_piston.json` (new)

**Interfaces:**
- Consumes: Observer pulse → wire → piston power input
- Produces: piston extends when observer detects change

- [ ] **Step 1: Add observer_to_piston.json**

  Observer detects a block change in front, pulses from back through wire to power a piston. Piston extends after 4-game-tick delay.

- [ ] **Step 2: Run test**

  Expected: passes

- [ ] **Step 3: Commit**

### Task 5: Repeated Piston Activation Test

**Files:**
- Test: `tests/reference/behavioral/vanilla-redstone/repeated_piston.json` (new)

**Interfaces:**
- Consumes: Piston extend/retract cycle with redstone block toggling
- Produces: piston extends and retracts across multiple power cycles

- [ ] **Step 1: Add repeated_piston.json**

  Redstone block powers piston → extends. Remove redstone block → piston retracts. Repeat for second cycle.

- [ ] **Step 2: Run test**

  Expected: passes

- [ ] **Step 3: Commit**

### Task 6: Integrated Circuit Tests

**Files:**
- Test: `tests/reference/behavioral/vanilla-redstone/comparator_controlled_repeater.json` (new)
- Test: `tests/reference/behavioral/vanilla-redstone/multiple_independent_circuits.json` (new)
- Test: `tests/reference/behavioral/vanilla-redstone/save_load_during_transition.json` (new)

**Interfaces:**
- Consumes: Combined component interactions
- Produces: deterministic circuit behavior

- [ ] **Step 1: Add comparator_controlled_repeater.json**

  Comparator output controls repeater locking/unlocking. When comparator output is high, repeater locks and holds output.

- [ ] **Step 2: Add multiple_independent_circuits.json**

  Two separate redstone circuits operating simultaneously without interference.

- [ ] **Step 3: Add save_load_during_transition.json**

  Run circuit for N steps, save runtime, restore, continue. Verify restored state matches uninterrupted run during pending transitions (observer pulse mid-pulse, piston mid-extension).

- [ ] **Step 4: Run all tests**

  Expected: all pass

- [ ] **Step 5: Commit**

### Task 7: Revision Cache Regression Tests

**Files:**
- Test: Add unit tests in `crates/bread-runtime/src/vanilla_redstone.rs` test module
- Test: Corpus test for cache invalidation (new JSON)

**Interfaces:**
- Consumes: `VanillaWireSystem::scan_if_dirty()`, `World::revision()`
- Produces: proof that cache is invalidated on block changes and reused when unchanged

- [ ] **Step 1: Add unit test: cache_reused_when_world_unchanged**

  Step twice with no block changes between. Verify `scan_if_dirty` returns cached result (last_revision unchanged).

- [ ] **Step 2: Add unit test: cache_invalidated_on_block_change**

  Step, change a block, step again. Verify `scan_if_dirty` re-scans (revision changed).

- [ ] **Step 3: Add unit test: cache_invalidated_on_component_state_write**

  Step, change a component's state (e.g., comparator lit bit), step again. Verify re-scan.

- [ ] **Step 4: Run unit tests**

  Expected: all pass

- [ ] **Step 5: Commit**

### Task 8: Android x86_64 Dynamic Circuit Validation

**Files:**
- No code changes; validation on existing AVD

**Interfaces:**
- Consumes: BREAD APK on x86_64 AVD (`bread_test`, API 34, SwiftShader)
- Produces: logcat evidence of dynamic circuit behavior

- [ ] **Step 1: Build and install APK on x86_64 AVD**

  Use `scripts/build-android.sh x86_64`, `adb install`, `am start`

- [ ] **Step 2: Place dynamic circuit (observer → piston or comparator clock) in-world**

  Place blocks via in-game interaction or pre-configured world

- [ ] **Step 3: Collect logcat evidence**

  Capture state transitions: component detection → scheduled update → simulation → mesh invalidation → rendered result

- [ ] **Step 4: Document results**

  Record actual ticks, state changes, and rendering evidence

### Task 9: Full Verification and Documentation

**Files:**
- Modify: `docs/PRD_COMPLETION.md` (Phase 8 matrix)
- Modify: `docs/audit/phase8-ledger.md` (if needed)

**Interfaces:**
- Consumes: all test results, performance measurements
- Produces: updated documentation

- [ ] **Step 1: Run full workspace tests, goldens, clippy -D warnings, fmt**

  Expected: all pass, clean

- [ ] **Step 2: Measure before/after performance (host x86_64)**

  64-wire circuit, idle world, dynamic circuit

- [ ] **Step 3: Update PRD_COMPLETION.md Phase 8 matrix**

  Reflect completed dynamic behavior, corpus count, category reconciliation

- [ ] **Step 4: Commit all changes**
