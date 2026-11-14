//! Samples-gated validation of official flipbook animation metadata.
use std::path::PathBuf;

use bread_resources::FlipbookLibrary;

#[test]
fn samples_flipbook_metadata_parses() {
    let Ok(dir) = std::env::var("BREAD_SAMPLES_DIR") else {
        eprintln!("BREAD_SAMPLES_DIR not set; skipping samples flipbook test");
        return;
    };
    let path = PathBuf::from(dir).join("textures/flipbook_textures.json");
    let src = std::fs::read_to_string(&path).unwrap();
    let lib = FlipbookLibrary::from_str(&src, &path.to_string_lossy()).unwrap();
    assert_eq!(
        lib.len() + lib.variant_count(),
        83,
        "83 official block flipbook entries (variants counted separately)"
    );
    assert!(lib.variant_count() > 0, "multi-variant tiles exist");

    let fire = lib.get("fire_0").expect("fire_0 flipbook");
    assert_eq!(fire.frames.as_ref().map(Vec::len), Some(32));
    assert_eq!(fire.ticks_per_frame, 1, "omitted ticks default (INFERRED)");

    let magma = lib.get("magma").expect("magma flipbook");
    assert_eq!(magma.ticks_per_frame, 10);

    eprintln!(
        "parsed flipbooks: unique={} variants={}",
        lib.len(),
        lib.variant_count()
    );
}
