//! World-level vanilla redstone corpus (wire, repeater, torch).
//!
//! Cases use canonical Bedrock state names and are tagged with evidence.
//! They validate BREAD's state wiring/time model, not a live Bedrock client.

use std::path::Path;

use bread_core::grid::BlockPos;
use bread_runtime::{VanillaWireStates, VanillaWireSystem};
use bread_world::{StateRegistry, World};
use serde_json::Value;

fn pos(value: &Value) -> BlockPos {
    let a = value.as_array().expect("pos");
    BlockPos::new(
        a[0].as_i64().expect("x") as i32,
        a[1].as_i64().expect("y") as i32,
        a[2].as_i64().expect("z") as i32,
    )
}

#[test]
fn vanilla_redstone_world_corpus() {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../tests/reference/behavioral/vanilla-redstone");
    let mut files: Vec<_> = std::fs::read_dir(&dir)
        .expect("vanilla redstone corpus directory")
        .filter_map(Result::ok)
        .map(|e| e.path())
        .filter(|p| p.extension().is_some_and(|e| e == "json"))
        .collect();
    files.sort();
    assert!(!files.is_empty(), "no vanilla redstone cases");

    let mut cases = 0;
    for file in files {
        let case: Value =
            serde_json::from_str(&std::fs::read_to_string(&file).expect("case readable"))
                .expect("case parses");
        assert!(case["id"].as_str().is_some_and(|s| !s.is_empty()));
        assert!(case["source"].as_str().is_some_and(|s| !s.is_empty()));
        let evidence = case["evidence_class"].as_str().expect("evidence_class");
        assert!(
            matches!(
                evidence,
                "VERIFIED_OFFICIAL" | "COMMUNITY_DOCUMENTED" | "INFERRED"
            ),
            "unexpected evidence class `{evidence}`"
        );

        let mut registry = StateRegistry::new();
        registry.register("minecraft:air").unwrap();
        registry.register("minecraft:stone").unwrap();
        let states = VanillaWireStates::register(&mut registry).unwrap();
        let air = states.air();
        let mut system = VanillaWireSystem::new(states);
        let mut world = World::new(air);
        for block in case["blocks"].as_array().expect("blocks") {
            let name = block["state"].as_str().expect("state");
            let id = registry.find(name).unwrap_or_else(|| {
                panic!("case `{}` references unknown state `{name}`", case["id"])
            });
            world.set_block(pos(&block["pos"]), id).unwrap();
        }
        let steps = case["steps"].as_u64().expect("steps");
        let mut events: Vec<(u64, Vec<(BlockPos, bread_world::StateId)>)> = Vec::new();
        if let Some(list) = case.get("events").and_then(Value::as_array) {
            for event in list {
                let tick = event["tick"].as_u64().expect("event tick");
                let mut blocks = Vec::new();
                for block in event["blocks"].as_array().expect("event blocks") {
                    let name = block["state"].as_str().expect("event state");
                    let id = registry.find(name).unwrap_or_else(|| {
                        panic!(
                            "case `{}` event references unknown state `{name}`",
                            case["id"]
                        )
                    });
                    blocks.push((pos(&block["pos"]), id));
                }
                events.push((tick, blocks));
            }
        }
        for tick in 1..=steps {
            for (event_tick, blocks) in &events {
                if *event_tick == tick {
                    for (at, state) in blocks {
                        world.set_block(*at, *state).unwrap();
                    }
                }
            }
            system.step(&mut world);
        }
        for expected in case["expected"].as_array().expect("expected") {
            let name = expected["state"].as_str().expect("state");
            let id = registry
                .find(name)
                .unwrap_or_else(|| panic!("case `{}` expects unknown state `{name}`", case["id"]));
            let at = pos(&expected["pos"]);
            assert_eq!(
                world.get_block(at),
                id,
                "case `{}` state at {at:?}",
                case["id"]
            );
        }
        cases += 1;
    }
    assert!(cases >= 3, "expected at least three vanilla cases");
    eprintln!("vanilla redstone corpus: {cases} cases passed");
}

/// Determinism: the same initial state and tick sequence always produces the
/// identical final world state. Runs wire_line twice through independent
/// system instances and compares every block.
#[test]
fn vanilla_redstone_determinism() {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../tests/reference/behavioral/vanilla-redstone");
    let case: Value = serde_json::from_str(
        &std::fs::read_to_string(dir.join("wire_line.json")).expect("case readable"),
    )
    .expect("case parses");

    fn build_world(
        registry: &mut StateRegistry,
        states: &VanillaWireStates,
        case: &Value,
    ) -> World {
        let mut world = World::new(states.air());
        for block in case["blocks"].as_array().expect("blocks") {
            let name = block["state"].as_str().expect("state");
            let id = registry.find(name).unwrap();
            world.set_block(pos(&block["pos"]), id).unwrap();
        }
        world
    }

    let run = |steps: u64| -> World {
        let mut registry = StateRegistry::new();
        registry.register("minecraft:air").unwrap();
        registry.register("minecraft:stone").unwrap();
        let states = VanillaWireStates::register(&mut registry).unwrap();
        let mut system = VanillaWireSystem::new(states.clone());
        let mut world = build_world(&mut registry, &states, &case);
        for _ in 0..steps {
            system.step(&mut world);
        }
        world
    };

    let a = run(3);
    let b = run(3);

    // Compare every block position in a bounded region.
    for x in -2..=6 {
        for y in 0..=2 {
            for z in -2..=2 {
                let pa = a.get_block(BlockPos::new(x, y, z));
                let pb = b.get_block(BlockPos::new(x, y, z));
                assert_eq!(
                    pa, pb,
                    "determinism mismatch at {x},{y},{z}: {pa:?} vs {pb:?}"
                );
            }
        }
    }
    eprintln!("vanilla redstone determinism: pass");
}

/// Save/load: redstone runtime state (timers, pulses) survives snapshot
/// restore. Runs a repeater circuit for 2 ticks, saves, restores into a new
/// system, runs 2 more ticks, and compares against an uninterrupted run.
#[test]
fn vanilla_redstone_save_load_runtime() {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../tests/reference/behavioral/vanilla-redstone");
    let case: Value = serde_json::from_str(
        &std::fs::read_to_string(dir.join("repeater_delay.json")).expect("case readable"),
    )
    .expect("case parses");

    fn build(
        steps: u64,
        case: &Value,
    ) -> (World, VanillaWireSystem) {
        let mut registry = StateRegistry::new();
        registry.register("minecraft:air").unwrap();
        registry.register("minecraft:stone").unwrap();
        let states = VanillaWireStates::register(&mut registry).unwrap();
        let air = states.air();
        let mut system = VanillaWireSystem::new(states.clone());
        let mut world = World::new(air);
        for block in case["blocks"].as_array().expect("blocks") {
            let name = block["state"].as_str().expect("state");
            let id = registry.find(name).unwrap();
            world.set_block(pos(&block["pos"]), id).unwrap();
        }
        for _ in 0..steps {
            system.step(&mut world);
        }
        (world, system)
    }

    // Uninterrupted run: 4 ticks.
    let (world_a, _) = build(4, &case);

    // Run 2 ticks, save runtime, restore into new system, run 2 more ticks.
    let (_world_b, system_b) = build(2, &case);
    let saved = system_b.encode_runtime();
    let mut registry2 = StateRegistry::new();
    registry2.register("minecraft:air").unwrap();
    registry2.register("minecraft:stone").unwrap();
    let states2 = VanillaWireStates::register(&mut registry2).unwrap();
    let air2 = states2.air();
    let mut system_c = VanillaWireSystem::new(states2.clone());
    let mut world_c = World::new(air2);
    for block in case["blocks"].as_array().expect("blocks") {
        let name = block["state"].as_str().expect("state");
        let id = registry2.find(name).unwrap();
        world_c.set_block(pos(&block["pos"]), id).unwrap();
    }
    system_c.restore_runtime(&saved).expect("restore redstone runtime");
    for _ in 0..2 {
        system_c.step(&mut world_c);
    }

    // Compare every block position in a bounded region.
    for x in -2..=6 {
        for y in 0..=2 {
            for z in -2..=2 {
                let pa = world_a.get_block(BlockPos::new(x, y, z));
                let pb = world_c.get_block(BlockPos::new(x, y, z));
                assert_eq!(
                    pa, pb,
                    "save/load mismatch at {x},{y},{z}: {pa:?} vs {pb:?}"
                );
            }
        }
    }
    eprintln!("vanilla redstone save/load: pass");
}

/// Performance: measure per-step cost of a large redstone circuit (long wire
/// run with repeaters) to establish a baseline. Not a pass/fail test; reports
/// timing via eprintln.
#[test]
fn vanilla_redstone_performance_baseline() {
    use std::time::Instant;

    let mut registry = StateRegistry::new();
    registry.register("minecraft:air").unwrap();
    registry.register("minecraft:stone").unwrap();
    let states = VanillaWireStates::register(&mut registry).unwrap();
    let air = states.air();
    let mut system = VanillaWireSystem::new(states.clone());
    let mut world = World::new(air);

    // Build a long wire: source at [0], 64 wires at [1..64], lamp at [65].
    world
        .set_block(
            BlockPos::new(0, 1, 0),
            registry.find("minecraft:redstone_block").unwrap(),
        )
        .unwrap();
    for x in 1..=64 {
        world
            .set_block(
                BlockPos::new(x, 1, 0),
                registry
                    .find("minecraft:redstone_wire[redstone_east=none,redstone_north=none,redstone_signal=0,redstone_south=none,redstone_west=none]")
                    .unwrap(),
            )
            .unwrap();
    }
    world
        .set_block(
            BlockPos::new(65, 1, 0),
            registry.find("minecraft:redstone_lamp").unwrap(),
        )
        .unwrap();

    // Warm-up step.
    system.step(&mut world);

    let start = Instant::now();
    let iterations = 100;
    for _ in 0..iterations {
        system.step(&mut world);
    }
    let elapsed = start.elapsed();
    let per_step_ns = elapsed.as_nanos() / iterations as u128;
    eprintln!(
        "vanilla redstone perf: {iterations} steps on 64-wire circuit in {} ms ({} ns/step)",
        elapsed.as_millis(),
        per_step_ns
    );
}
