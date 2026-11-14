//! Shader sources and validation.
//!
//! WGSL is the authoring format (naga-checked in unit tests — a broken
//! shader fails the build, not the device). The pipeline layouts are built
//! once in `material.rs`; this module owns only the source text.
//!
//! Four fragment entries share one vertex layout and bind group:
//!
//! - `fs_opaque` / `fs_cutout` — classic albedo (and biome tint) only.
//! - `fs_opaque_pbr` / `fs_cutout_pbr` — albedo + MER + normal.
//!
//! PBR model (BREAD's own, **not** Bedrock parity): GGX/Smith direct
//! lighting from one fixed key light, Lambert diffuse, constant ambient and
//! an emissive add. No IBL, no shadows, no subsurface, no heightmap. The
//! normal map is applied through a derivative-built cotangent frame, so no
//! per-vertex tangents are required. Channel semantics match the official
//! texture-set documentation: MER = (metalness, emissive, roughness,
//! subsurface).

pub const TEXTURED_WGSL: &str = r#"
struct Camera {
    view_proj: mat4x4<f32>,
    // World-space eye position (xyz; w unused).
    camera_pos: vec4<f32>,
};
@group(1) @binding(0) var<uniform> camera: Camera;

struct Lighting {
    // xyz = direction towards the light, w = intensity.
    sun_direction: vec4<f32>,
    // rgb = sun colour.
    sun_color: vec4<f32>,
    // rgb = ambient colour, w = ambient intensity.
    ambient: vec4<f32>,
    // rgb = ambient-specular colour, w = sky intensity (indirect scale).
    ambient_specular: vec4<f32>,
    // x = emissive strength, y = emissive desaturation.
    emissive: vec4<f32>,
};
@group(1) @binding(1) var<uniform> lighting: Lighting;

@group(0) @binding(0) var t_atlas: texture_2d<f32>;
@group(0) @binding(1) var s_atlas: sampler;
@group(0) @binding(2) var t_mer: texture_2d<f32>;
@group(0) @binding(3) var t_normal: texture_2d<f32>;

struct VertexInput {
    @location(0) position: vec3<f32>,
    @location(1) uv: vec2<f32>,
    @location(2) tint: vec4<f32>,
};
struct VertexOutput {
    @builtin(position) clip_position: vec4<f32>,
    @location(0) uv: vec2<f32>,
    @location(1) tint: vec4<f32>,
    @location(2) world_pos: vec3<f32>,
};

@vertex
fn vs_main(input: VertexInput) -> VertexOutput {
    var out: VertexOutput;
    out.clip_position = camera.view_proj * vec4<f32>(input.position, 1.0);
    out.uv = input.uv;
    // Biome tint is a per-face multiplier applied to the albedo (Bedrock's
    // grass/foliage textures are grayscale masks tinted by biome colour).
    out.tint = input.tint;
    out.world_pos = input.position;
    return out;
}

// --- classic path ---------------------------------------------------------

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

// --- PBR path -------------------------------------------------------------

const PI: f32 = 3.14159265359;

fn distribution_ggx(n_dot_h: f32, roughness: f32) -> f32 {
    let a = roughness * roughness;
    let a2 = a * a;
    let denom = n_dot_h * n_dot_h * (a2 - 1.0) + 1.0;
    return a2 / max(PI * denom * denom, 1e-6);
}

fn geometry_smith(n_dot_v: f32, n_dot_l: f32, roughness: f32) -> f32 {
    let r = roughness + 1.0;
    let k = (r * r) / 8.0;
    let gv = n_dot_v / (n_dot_v * (1.0 - k) + k);
    let gl = n_dot_l / (n_dot_l * (1.0 - k) + k);
    return gv * gl;
}

fn fresnel_schlick(v_dot_h: f32, f0: vec3<f32>) -> vec3<f32> {
    return f0 + (vec3<f32>(1.0) - f0) * pow(clamp(1.0 - v_dot_h, 0.0, 1.0), 5.0);
}

fn shade_pbr(albedo: vec3<f32>, mer: vec4<f32>, n: vec3<f32>, v: vec3<f32>) -> vec3<f32> {
    let metalness = clamp(mer.r, 0.0, 1.0);
    let emissive = clamp(mer.g, 0.0, 1.0);
    let roughness = clamp(mer.b, 0.04, 1.0);

    let l = normalize(lighting.sun_direction.xyz);
    let light_color = lighting.sun_color.rgb * lighting.sun_direction.w;
    let h = normalize(l + v);
    let n_dot_l = max(dot(n, l), 0.0);
    let n_dot_v = max(dot(n, v), 1e-4);
    let n_dot_h = max(dot(n, h), 0.0);
    let v_dot_h = max(dot(v, h), 0.0);

    let f0 = mix(vec3<f32>(0.04), albedo, metalness);
    let d = distribution_ggx(n_dot_h, roughness);
    let g = geometry_smith(n_dot_v, n_dot_l, roughness);
    let f = fresnel_schlick(v_dot_h, f0);

    let specular = (d * g * f) / max(4.0 * n_dot_v * n_dot_l, 1e-4);
    let kd = (vec3<f32>(1.0) - f) * (1.0 - metalness);
    let diffuse = kd * albedo / PI;

    let direct = (diffuse + specular) * light_color * n_dot_l;
    // Indirect terms scale with the official sky-intensity control. The
    // specular ambient is a constant environment stand-in (no IBL yet).
    let sky = lighting.ambient_specular.w;
    let ambient_diffuse =
        albedo * lighting.ambient.rgb * lighting.ambient.w * (1.0 - metalness) * sky;
    let ambient_specular =
        f0 * lighting.ambient_specular.rgb * (1.0 - roughness * 0.5) * sky;
    // Official emissive.desaturation: blend albedo toward its luma.
    let luma = dot(albedo, vec3<f32>(0.2126, 0.7152, 0.0722));
    let emissive_albedo =
        mix(albedo, vec3<f32>(luma), clamp(lighting.emissive.y, 0.0, 1.0));
    let emissive_term = emissive_albedo * emissive * lighting.emissive.x;
    return direct + ambient_diffuse + ambient_specular + emissive_term;
}

// Derive the shading normal from screen-space derivatives: geometric normal
// from world-position derivatives, cotangent frame from UV derivatives.
fn shading_normal(in: VertexOutput, v: vec3<f32>) -> vec3<f32> {
    let dp1 = dpdx(in.world_pos);
    let dp2 = dpdy(in.world_pos);
    var n = normalize(cross(dp1, dp2));
    if (dot(n, v) < 0.0) {
        n = -n;
    }

    let duv1 = dpdx(in.uv);
    let duv2 = dpdy(in.uv);
    let dp2perp = cross(dp2, n);
    let dp1perp = cross(n, dp1);
    let t = dp2perp * duv1.x + dp1perp * duv2.x;
    let b = dp2perp * duv1.y + dp1perp * duv2.y;
    let invmax = inverseSqrt(max(dot(t, t), dot(b, b)) + 1e-12);
    let tangent = t * invmax;
    let bitangent = b * invmax;

    let nm = textureSample(t_normal, s_atlas, in.uv).xyz * 2.0 - vec3<f32>(1.0);
    return normalize(tangent * nm.x + bitangent * nm.y + n * nm.z);
}

@fragment
fn fs_opaque_pbr(in: VertexOutput) -> @location(0) vec4<f32> {
    let albedo_sample = textureSample(t_atlas, s_atlas, in.uv);
    let albedo = albedo_sample.rgb * in.tint.rgb;
    let mer = textureSample(t_mer, s_atlas, in.uv);
    let v = normalize(camera.camera_pos.xyz - in.world_pos);
    let n = shading_normal(in, v);
    return vec4<f32>(shade_pbr(albedo, mer, n, v), albedo_sample.a);
}

@fragment
fn fs_cutout_pbr(in: VertexOutput) -> @location(0) vec4<f32> {
    let albedo_sample = textureSample(t_atlas, s_atlas, in.uv);
    let albedo = albedo_sample.rgb * in.tint.rgb;
    if (albedo_sample.a < 0.5) {
        discard;
    }
    let mer = textureSample(t_mer, s_atlas, in.uv);
    let v = normalize(camera.camera_pos.xyz - in.world_pos);
    let n = shading_normal(in, v);
    return vec4<f32>(shade_pbr(albedo, mer, n, v), 1.0);
}
"#;

#[cfg(test)]
mod tests {
    use super::*;

    fn module() -> naga::Module {
        naga::front::wgsl::parse_str(TEXTURED_WGSL).expect("WGSL must parse")
    }

    #[test]
    fn textured_wgsl_is_valid_wgsl() {
        let module = module();
        naga::valid::Validator::new(
            naga::valid::ValidationFlags::all(),
            naga::valid::Capabilities::all(),
        )
        .validate(&module)
        .expect("WGSL must validate");
    }

    #[test]
    fn textured_wgsl_has_all_fragment_entries() {
        let module = module();
        let names: Vec<_> = module
            .entry_points
            .iter()
            .map(|e| e.name.as_str())
            .collect();
        for expected in [
            "vs_main",
            "fs_opaque",
            "fs_cutout",
            "fs_opaque_pbr",
            "fs_cutout_pbr",
        ] {
            assert!(names.contains(&expected), "missing entry point {expected}");
        }
    }

    #[test]
    fn pbr_entries_sample_mer_and_normal() {
        let source = TEXTURED_WGSL;
        for entry in ["fs_opaque_pbr", "fs_cutout_pbr"] {
            let body_start = source.find(entry).expect("entry present");
            let body = &source[body_start..];
            assert!(body.contains("textureSample(t_mer"), "{entry} samples MER");
            assert!(
                body.contains("shading_normal"),
                "{entry} applies the normal map"
            );
            assert!(body.contains("shade_pbr"), "{entry} runs the BRDF");
        }
        assert!(source.contains("mer.r"), "metalness comes from R");
        assert!(source.contains("mer.g"), "emissive comes from G");
        assert!(source.contains("mer.b"), "roughness comes from B");
    }

    #[test]
    fn lighting_is_uniform_data_not_hardcoded() {
        let source = TEXTURED_WGSL;
        assert!(source.contains("@group(1) @binding(1) var<uniform> lighting"));
        for field in [
            "lighting.sun_direction",
            "lighting.sun_color",
            "lighting.ambient",
            "lighting.ambient_specular",
            "lighting.emissive",
        ] {
            assert!(source.contains(field), "shader reads {field}");
        }
        for forbidden in ["const LIGHT_DIR", "const LIGHT_COLOR", "const AMBIENT"] {
            assert!(
                !source.contains(forbidden),
                "lighting must not be hardcoded: {forbidden}"
            );
        }
    }
}
