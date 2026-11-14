//! Validates parsing of the official Bedrock lighting documents.
//! Skipped unless `BREAD_SAMPLES_DIR` points at the samples' `resource_pack/`.
//!
//! This is evidence ingestion only: BREAD's renderer lighting is normalized
//! and BREAD-authored (ADR-0008). No lux→renderer conversion is implemented.

use std::path::PathBuf;

use bread_resources::{BedrockDirectional, parse_bedrock_lighting};

#[test]
fn samples_lighting_documents_parse() {
    let Ok(dir) = std::env::var("BREAD_SAMPLES_DIR") else {
        eprintln!("BREAD_SAMPLES_DIR not set; skipping samples lighting test");
        return;
    };
    let lighting_dir = PathBuf::from(dir).join("lighting");
    let mut files: Vec<_> = std::fs::read_dir(&lighting_dir)
        .expect("lighting dir")
        .filter_map(Result::ok)
        .map(|e| e.path())
        .filter(|p| p.extension().and_then(|e| e.to_str()) == Some("json"))
        .collect();
    files.sort();
    assert_eq!(files.len(), 15, "samples ship 15 lighting documents");

    let mut orbital = 0;
    let mut statik = 0;
    let mut by_id = std::collections::BTreeMap::new();
    for path in &files {
        let src = std::fs::read_to_string(path).unwrap();
        let l = parse_bedrock_lighting(&src, &path.to_string_lossy()).unwrap();
        match l.directional {
            BedrockDirectional::Orbital { .. } => orbital += 1,
            BedrockDirectional::Static { .. } => statik += 1,
        }
        by_id.insert(l.identifier.clone(), l);
    }
    assert_eq!((orbital, statik), (2, 13), "orbital vs static documents");

    let global = by_id
        .get("minecraft:default_lighting")
        .expect("global lighting");
    match &global.directional {
        BedrockDirectional::Orbital { sun, moon, .. } => {
            let sun = sun.as_ref().unwrap();
            let moon = moon.as_ref().unwrap();
            assert_eq!(sun.illuminance.keyframes.len(), 9);
            assert_eq!(moon.illuminance.keyframes.len(), 6);
            // Documented sunrise/sunset keyframe colours.
            let sunrise = sun
                .color
                .keyframes
                .iter()
                .find(|(t, _)| (*t - 0.717949).abs() < 1e-5)
                .map(|(_, c)| *c)
                .expect("sunset keyframe");
            assert_eq!(sunrise, [255, 133, 133]);
        }
        _ => panic!("global lighting is orbital"),
    }
    let ambient = global.ambient.as_ref().expect("global ambient");
    assert_eq!(ambient.illuminance.at(0.0), 0.02);
    assert_eq!(ambient.color.at(0.0), [255, 255, 255]);
    assert_eq!(global.emissive_desaturation, Some(0.0));
    assert_eq!(global.sky_intensity.as_ref().unwrap().at(0.0), 1.0);
    assert_eq!(global.flash.as_ref().unwrap().illuminance, 10.0);

    let nether = by_id.get("minecraft:nether_lighting").unwrap();
    assert!(matches!(
        nether.directional,
        BedrockDirectional::Static { .. }
    ));
    assert_eq!(nether.ambient.as_ref().unwrap().illuminance.at(0.0), 0.5);

    let end = by_id.get("minecraft:end_lighting").unwrap();
    assert!(matches!(
        end.directional,
        BedrockDirectional::Orbital { .. }
    ));
    assert_eq!(end.ambient.as_ref().unwrap().illuminance.at(0.0), 0.125);

    for l in by_id.values() {
        if let Some(flash) = &l.flash {
            assert!((0.0..=100.0).contains(&flash.illuminance));
        }
    }
    eprintln!(
        "parsed 15 lighting documents ({} orbital, {} static)",
        orbital, statik
    );
}
