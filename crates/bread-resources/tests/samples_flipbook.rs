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
        lib.len(),
        83,
        "all official block flipbook entries retained"
    );
    assert_eq!(lib.variant_count(), 19, "64 tiles + 19 extra variants");
    assert!(lib.variant_count() > 0, "multi-variant tiles exist");

    let fire = lib.get("fire_0").expect("fire_0 flipbook");
    assert_eq!(fire.frames.as_ref().map(Vec::len), Some(32));
    assert_eq!(fire.ticks_per_frame, 1, "omitted ticks default (INFERRED)");

    let magma = lib.get("magma").expect("magma flipbook");
    assert_eq!(magma.ticks_per_frame, 10);

    let bubble = lib.get("bubble_column_outer").expect("bubble animation");
    assert_eq!(bubble.variant_index(), 0);
    assert_eq!(bubble.frames.as_ref().map(Vec::len), Some(32));

    let flow = lib.get("flowing_water_grey").expect("water flow");
    assert_eq!(flow.replicate_factor(), 2, "flow strip pixel-size factor");
    let lava_flow = lib.get("flowing_lava").expect("lava flow");
    assert_eq!(lava_flow.replicate_factor(), 2);
    assert_eq!(lava_flow.ticks_per_frame, 10);

    eprintln!(
        "parsed flipbooks: entries={} extra_variants={}",
        lib.len(),
        lib.variant_count()
    );
}
