//! Shader sources and validation.
//!
//! WGSL is the authoring format (naga-checked in unit tests — a broken
//! shader fails the build, not the device). The pipeline layouts are built
//! once in `material.rs`; this module owns only the source text.

pub const TEXTURED_WGSL: &str = r#"
struct Camera {
    view_proj: mat4x4<f32>,
};
@group(1) @binding(0) var<uniform> camera: Camera;

@group(0) @binding(0) var t_atlas: texture_2d<f32>;
@group(0) @binding(1) var s_atlas: sampler;

struct VertexInput {
    @location(0) position: vec3<f32>,
    @location(1) uv: vec2<f32>,
    @location(2) tint: vec4<f32>,
};
struct VertexOutput {
    @builtin(position) clip_position: vec4<f32>,
    @location(0) uv: vec2<f32>,
    @location(1) tint: vec4<f32>,
};

@vertex
fn vs_main(input: VertexInput) -> VertexOutput {
    var out: VertexOutput;
    out.clip_position = camera.view_proj * vec4<f32>(input.position, 1.0);
    out.uv = input.uv;
    // Biome tint is a per-face multiplier applied to the albedo (Bedrock's
    // grass/foliage textures are grayscale masks tinted by biome colour).
    out.tint = input.tint;
    return out;
}

@fragment
fn fs_opaque(in: VertexOutput) -> @location(0) vec4<f32> {
    let base = textureSample(t_atlas, s_atlas, in.uv);
    return vec4<f32>(base.rgb * in.tint.rgb, base.a);
}

@fragment
fn fs_cutout(in: VertexOutput) -> @location(0) vec4<f32> {
    let color = textureSample(t_atlas, s_atlas, in.uv) * in.tint;
    // Cutout threshold for alpha-tested foliage/leaves (Bedrock-like behavior):
    // fragments below the threshold are discarded entirely (no blending).
    if (color.a < 0.5) {
        discard;
    }
    return color;
}
"#;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn textured_wgsl_is_valid_wgsl() {
        let module = naga::front::wgsl::parse_str(TEXTURED_WGSL).expect("WGSL must parse");
        naga::valid::Validator::new(
            naga::valid::ValidationFlags::all(),
            naga::valid::Capabilities::all(),
        )
        .validate(&module)
        .expect("WGSL must validate");
    }

    #[test]
    fn textured_wgsl_has_dual_fragment_entries() {
        let module = naga::front::wgsl::parse_str(TEXTURED_WGSL).unwrap();
        let names: Vec<_> = module
            .entry_points
            .iter()
            .map(|e| e.name.as_str())
            .collect();
        assert!(names.contains(&"vs_main"));
        assert!(names.contains(&"fs_opaque"));
        assert!(names.contains(&"fs_cutout"));
    }
}
