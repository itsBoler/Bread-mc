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
