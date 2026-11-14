//! Component-level redstone corpus (repeater/torch) driven by JSON cases.
//!
//! Cases cite official/community evidence in `docs/references/redstone-reference.md`.
//! They are guide-derived spec tests, not live-client parity runs.

use std::path::Path;

use bread_simulation::{RedstoneTorch, Repeater};
use serde_json::Value;

#[test]
fn redstone_component_corpus_cases_match() {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../tests/reference/behavioral/redstone-components");
    let mut files: Vec<_> = std::fs::read_dir(&dir)
        .expect("component corpus directory")
        .filter_map(Result::ok)
        .map(|e| e.path())
        .filter(|p| p.extension().is_some_and(|e| e == "json"))
        .collect();
    files.sort();
    assert!(!files.is_empty(), "no component corpus cases");

    let mut cases = 0;
    for file in files {
        let case: Value =
            serde_json::from_str(&std::fs::read_to_string(&file).expect("case readable"))
                .expect("case parses");
        assert!(case["id"].as_str().is_some_and(|s| !s.is_empty()));
        let source = case["source"].as_str().expect("source");
        assert!(!source.is_empty());
        let evidence = case["evidence_class"].as_str().expect("evidence_class");
        assert!(
            matches!(
                evidence,
                "VERIFIED_OFFICIAL" | "COMMUNITY_DOCUMENTED" | "INFERRED"
            ),
            "unexpected evidence class `{evidence}`"
        );
        let ticks = case["ticks"].as_u64().expect("ticks");
        let mut inputs = std::collections::BTreeMap::new();
        for pair in case["inputs"].as_array().expect("inputs") {
            let a = pair.as_array().expect("input pair");
            inputs.insert(a[0].as_u64().expect("tick"), a[1].clone());
        }
        let expected: Vec<(u64, Value)> = case["expected"]
            .as_array()
            .expect("expected")
            .iter()
            .map(|pair| {
                let a = pair.as_array().expect("expected pair");
                (a[0].as_u64().expect("tick"), a[1].clone())
            })
            .collect();

        let mut observed = Vec::new();
        match case["component"].as_str().expect("component") {
            "repeater" => {
                let delay = case["delay_redstone_ticks"]
                    .as_u64()
                    .expect("delay_redstone_ticks") as u8;
                let mut repeater = Repeater::new(delay).expect("valid delay");
                let mut input = 0u64;
                for tick in 0..=ticks {
                    if let Some(value) = inputs.get(&tick) {
                        input = value.as_u64().expect("repeater input");
                    }
                    if let Some(output) = repeater.tick(tick, input as u8) {
                        observed.push((tick, Value::from(output)));
                    }
                }
            }
            "torch" => {
                let mut torch = RedstoneTorch::new();
                let mut support = false;
                for tick in 0..=ticks {
                    if let Some(value) = inputs.get(&tick) {
                        support = value.as_bool().expect("torch input");
                    }
                    if let Some(lit) = torch.tick(tick, support) {
                        observed.push((tick, Value::from(lit)));
                    }
                }
            }
            other => panic!("unknown component `{other}`"),
        }
        assert_eq!(observed, expected, "case `{}` output sequence", case["id"]);
        cases += 1;
    }
    assert!(cases >= 4, "expected at least four component cases");
    eprintln!("redstone component corpus: {cases} cases passed");
}
