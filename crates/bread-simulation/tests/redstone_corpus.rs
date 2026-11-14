//! Behavioral corpus runner for the generic redstone power graph.
//!
//! Cases live in `tests/reference/behavioral/redstone/` with the validation
//! strategy's evidence fields. Cases currently exercise BREAD's documented
//! generic producer/conductor/consumer model; they are **spec-shape** tests,
//! not proof of vanilla Bedrock component behavior.

use std::path::Path;

use bread_core::grid::BlockPos;
use bread_simulation::{Face, FaceMask, PowerGraph, RedstoneRole};
use serde_json::Value;

fn face(name: &str) -> Face {
    match name {
        "down" => Face::Down,
        "up" => Face::Up,
        "north" => Face::North,
        "south" => Face::South,
        "west" => Face::West,
        "east" => Face::East,
        other => panic!("unknown face `{other}`"),
    }
}

fn pos(value: &Value) -> BlockPos {
    let a = value.as_array().expect("pos array");
    assert_eq!(a.len(), 3, "pos must have three components");
    BlockPos::new(
        a[0].as_i64().expect("x") as i32,
        a[1].as_i64().expect("y") as i32,
        a[2].as_i64().expect("z") as i32,
    )
}

fn role(node: &Value) -> RedstoneRole {
    let kind = node["role"].as_str().expect("role");
    match kind {
        "producer" => RedstoneRole::Producer {
            power: node["power"].as_u64().expect("power") as u8,
            faces: node["faces"]
                .as_array()
                .map(|faces| {
                    FaceMask::from_faces(
                        &faces
                            .iter()
                            .map(|f| face(f.as_str().expect("face")))
                            .collect::<Vec<_>>(),
                    )
                })
                .unwrap_or(FaceMask::ALL),
            strong_face: face(
                node.get("strong_face")
                    .and_then(Value::as_str)
                    .unwrap_or("up"),
            ),
        },
        "conductor" => RedstoneRole::Conductor,
        "insulator" => RedstoneRole::Insulator,
        "wire" => RedstoneRole::Wire,
        "consumer" => RedstoneRole::Consumer {
            min_power: node["min_power"].as_u64().expect("min_power") as u8,
        },
        other => panic!("unknown role `{other}`"),
    }
}

#[test]
fn redstone_corpus_cases_match() {
    let dir =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/reference/behavioral/redstone");
    let mut files: Vec<_> = std::fs::read_dir(&dir)
        .expect("behavioral corpus directory")
        .filter_map(Result::ok)
        .map(|e| e.path())
        .filter(|p| p.extension().is_some_and(|e| e == "json"))
        .collect();
    files.sort();
    assert!(!files.is_empty(), "no redstone corpus cases found");

    let mut cases = 0;
    for file in files {
        let source = std::fs::read_to_string(&file).expect("case readable");
        let case: Value = serde_json::from_str(&source).expect("case parses");
        assert!(case["id"].as_str().is_some_and(|s| !s.is_empty()));
        assert!(case["source"].as_str().is_some_and(|s| !s.is_empty()));
        let evidence = case["evidence_class"].as_str().expect("evidence_class");
        assert!(
            matches!(
                evidence,
                "VERIFIED_OFFICIAL"
                    | "VERIFIED_IMPLEMENTATION"
                    | "COMMUNITY_DOCUMENTED"
                    | "INFERRED"
                    | "UNKNOWN"
            ),
            "unknown evidence class `{evidence}`"
        );

        let mut graph = PowerGraph::new();
        for node in case["nodes"].as_array().expect("nodes") {
            graph.insert(pos(&node["pos"]), role(node));
        }
        let state = graph.solve();
        let expected = case["expected"].as_array().expect("expected");
        assert!(!expected.is_empty(), "case must assert at least one value");
        for assertion in expected {
            let p = pos(&assertion["pos"]);
            if let Some(level) = assertion.get("level") {
                assert_eq!(
                    state.level(p),
                    level.as_u64().expect("level") as u8,
                    "case `{}` power at {p:?}",
                    case["id"]
                );
            }
            if let Some(lit) = assertion.get("lit") {
                assert_eq!(
                    state.is_lit(p),
                    lit.as_bool().expect("lit"),
                    "case `{}` lit at {p:?}",
                    case["id"]
                );
            }
        }
        cases += 1;
    }
    assert!(cases >= 4, "expected at least four corpus cases");
    eprintln!("redstone corpus: {cases} cases passed");
}
