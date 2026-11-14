//! Samples-gated validation of official fog + atmosphere documents.
//! Skipped unless `BREAD_SAMPLES_DIR` points at the samples' `resource_pack/`.

use std::path::PathBuf;

use bread_resources::{FogRenderDistance, parse_atmosphere_settings, parse_fog_definition};

#[test]
fn samples_fog_documents_parse_with_documented_ranges() {
    let Ok(dir) = std::env::var("BREAD_SAMPLES_DIR") else {
        eprintln!("BREAD_SAMPLES_DIR not set; skipping samples fog test");
        return;
    };
    let root = PathBuf::from(dir).join("fogs");
    let mut files: Vec<_> = std::fs::read_dir(&root)
        .expect("fogs dir")
        .filter_map(Result::ok)
        .map(|e| e.path())
        .filter(|p| p.extension().and_then(|e| e.to_str()) == Some("json"))
        .collect();
    files.sort();
    assert_eq!(files.len(), 80, "samples ship 80 fog documents");

    let mut air = 0;
    let mut water = 0;
    let mut weather = 0;
    let mut render_air = 0;
    let mut fixed_air = 0;
    for path in &files {
        let src = std::fs::read_to_string(path).unwrap();
        let fog = parse_fog_definition(&src, &path.to_string_lossy()).unwrap();
        if let Some(d) = fog.distances.get("air") {
            air += 1;
            assert!(d.end >= d.start);
            assert!(d.color.r > 0 || d.color.g > 0 || d.color.b > 0);
            match d.render_distance_type {
                FogRenderDistance::Render => render_air += 1,
                FogRenderDistance::Fixed => fixed_air += 1,
            }
        }
        if fog.distances.contains_key("water") {
            water += 1;
        }
        if fog.distances.contains_key("weather") {
            weather += 1;
        }
    }
    assert_eq!((air, render_air, fixed_air), (14, 9, 5), "air fog types");
    assert_eq!(water, 79, "water fog documents");
    assert_eq!(weather, 13, "weather fog documents");
    eprintln!(
        "parsed 80 fog docs: air={air} (render={render_air}, fixed={fixed_air}), water={water}, weather={weather}"
    );
}

#[test]
fn samples_atmosphere_documents_parse() {
    let Ok(dir) = std::env::var("BREAD_SAMPLES_DIR") else {
        eprintln!("BREAD_SAMPLES_DIR not set; skipping samples atmosphere test");
        return;
    };
    let root = PathBuf::from(dir).join("atmospherics");
    let mut files: Vec<_> = std::fs::read_dir(&root)
        .expect("atmospherics dir")
        .filter_map(Result::ok)
        .map(|e| e.path())
        .filter(|p| p.extension().and_then(|e| e.to_str()) == Some("json"))
        .collect();
    files.sort();
    assert_eq!(files.len(), 17, "samples ship 17 atmosphere documents");
    let mut default = None;
    for path in &files {
        let src = std::fs::read_to_string(path).unwrap();
        let a = parse_atmosphere_settings(&src, &path.to_string_lossy()).unwrap();
        assert!(!a.zenith_color.keyframes.is_empty());
        assert!(!a.horizon_color.keyframes.is_empty());
        if a.identifier == "minecraft:default_atmospherics" {
            default = Some(a);
        }
    }
    let d = default.expect("default atmosphere");
    assert!(d.rayleigh_strength.is_some());
    assert!(d.horizon_start.is_some());
    eprintln!("parsed 17 atmosphere docs");
}
