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

/// Screen-space solid-color overlay (crosshair/hotbar). Top-left origin,
/// normalized 0..1. No bind groups; depth is ignored.
pub const UI_WGSL: &str = r#"
struct VsOut {
    @builtin(position) position: vec4<f32>,
    @location(0) color: vec4<f32>,
};

@vertex
fn vs_ui(@location(0) position: vec2<f32>, @location(1) color: vec4<f32>) -> VsOut {
    var out: VsOut;
    out.position = vec4<f32>(position.x * 2.0 - 1.0, 1.0 - position.y * 2.0, 0.0, 1.0);
    out.color = color;
    return out;
}

@fragment
fn fs_ui(in: VsOut) -> @location(0) vec4<f32> {
    return in.color;
}
"#;

/// Atlas-sampled 2D icons (hotbar item icons). Uses the shared atlas bind
/// group; positions are top-left normalized, UVs atlas-normalized.
pub const UI_ICON_WGSL: &str = r#"
@group(0) @binding(0) var atlas: texture_2d<f32>;
@group(0) @binding(1) var atlas_sampler: sampler;

struct VsOut {
    @builtin(position) position: vec4<f32>,
    @location(0) uv: vec2<f32>,
    @location(1) color: vec4<f32>,
};

@vertex
fn vs_ui_icon(
    @location(0) position: vec2<f32>,
    @location(1) uv: vec2<f32>,
    @location(2) color: vec4<f32>,
) -> VsOut {
    var out: VsOut;
    out.position = vec4<f32>(position.x * 2.0 - 1.0, 1.0 - position.y * 2.0, 0.0, 1.0);
    out.uv = uv;
    out.color = color;
    return out;
}

@fragment
fn fs_ui_icon(in: VsOut) -> @location(0) vec4<f32> {
    return textureSample(atlas, atlas_sampler, in.uv) * in.color;
}
"#;

pub const TEXTURED_WGSL: &str = r#"
struct Camera {
    view_proj: mat4x4<f32>,
    inv_view_proj: mat4x4<f32>,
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
    // rgb = sky zenith, w = sun-glow intensity.
    sky_zenith: vec4<f32>,
    // rgb = sky horizon.
    sky_horizon: vec4<f32>,
    // rgb = sun-glow colour, w = glow power.
    sky_sun_glow: vec4<f32>,
    // rgb = fog colour, w = density.
    fog_color: vec4<f32>,
    // x = fog start, y = fog end (world units).
    fog_params: vec4<f32>,
};
@group(1) @binding(1) var<uniform> lighting: Lighting;
@group(1) @binding(2) var shadow_tex: texture_depth_2d;
@group(1) @binding(3) var shadow_samp: sampler_comparison;
@group(1) @binding(4) var<uniform> light_vp: mat4x4<f32>;

const SHADOW_BIAS: f32 = 0.0015;
const SHADOW_SLOPE: f32 = 2.0;
const SHADOW_TEXEL: f32 = 1.0 / 1024.0;

fn shadow_factor(world_pos: vec3<f32>) -> f32 {
    if (light_vp[3].w < 0.5) {
        return 1.0;
    }
    let clip = light_vp * vec4<f32>(world_pos, 1.0);
    // Derivative computed unconditionally (uniform control flow).
    let slope = fwidth(clip.z);
    let uv = clip.xy * 0.5 + 0.5;
    if (uv.x < 0.0 || uv.x > 1.0 || uv.y < 0.0 || uv.y > 1.0) {
        return 1.0;
    }
    // Slope-scaled bias: steeper depth gradients get a larger bias.
    let depth = clip.z - (SHADOW_BIAS + slope * SHADOW_SLOPE);
    var sum = 0.0;
    for (var i = -1; i <= 1; i = i + 1) {
        for (var j = -1; j <= 1; j = j + 1) {
            let off = vec2<f32>(f32(i), f32(j)) * SHADOW_TEXEL;
            sum = sum + textureSampleCompare(shadow_tex, shadow_samp, uv + off, depth);
        }
    }
    return sum / 9.0;
}

@group(0) @binding(0) var t_atlas: texture_2d<f32>;
@group(0) @binding(1) var s_atlas: sampler;
@group(0) @binding(2) var t_mer: texture_2d<f32>;
@group(0) @binding(3) var t_normal: texture_2d<f32>;

struct VertexInput {
    @location(0) position: vec3<f32>,
    @location(1) uv: vec2<f32>,
    @location(2) tint: vec4<f32>,
    @location(3) light: vec4<f32>,
};
struct VertexOutput {
    @builtin(position) clip_position: vec4<f32>,
    @location(0) uv: vec2<f32>,
    @location(1) tint: vec4<f32>,
    @location(2) world_pos: vec3<f32>,
    @location(3) light: vec2<f32>,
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
    // x = block light, y = sky light (0–1 each).
    out.light = input.light.xy;
    return out;
}

// --- sky ------------------------------------------------------------------

struct SkyOut {
    @builtin(position) clip_position: vec4<f32>,
    @location(0) ndc: vec2<f32>,
};

@vertex
fn vs_sky(@builtin(vertex_index) index: u32) -> SkyOut {
    var positions = array<vec2<f32>, 3>(
        vec2<f32>(-1.0, -1.0),
        vec2<f32>(3.0, -1.0),
        vec2<f32>(-1.0, 3.0),
    );
    var out: SkyOut;
    let ndc = positions[index];
    out.clip_position = vec4<f32>(ndc, 1.0, 1.0);
    out.ndc = ndc;
    return out;
}

@fragment
fn fs_sky(in: SkyOut) -> @location(0) vec4<f32> {
    let far = camera.inv_view_proj * vec4<f32>(in.ndc, 1.0, 1.0);
    let world = far.xyz / far.w;
    let dir = normalize(world - camera.camera_pos.xyz);

    // BREAD gradient + sun glow (a stand-in, not Bedrock scattering).
    let up = clamp(dir.y, 0.0, 1.0);
    var color = mix(lighting.sky_horizon.rgb, lighting.sky_zenith.rgb, pow(up, 0.45));
    let sun_dir = normalize(lighting.sun_direction.xyz);
    let sun_dot = max(dot(dir, sun_dir), 0.0);
    // skip the expensive pow where the contribution is below 8-bit
    var glow = 0.0;
    if (sun_dot > lighting.sky_horizon.w) {
        glow = pow(sun_dot, max(lighting.sky_sun_glow.w, 1.0))
            * lighting.sky_zenith.w;
    }
    color += lighting.sky_sun_glow.rgb * glow;
    // Small sun disk for visual orientation (BREAD visual aid).
    let disk = smoothstep(0.9990, 0.9997, sun_dot);
    color += lighting.sky_sun_glow.rgb * disk * 2.0;
    return vec4<f32>(color, 1.0);
}

// --- fog ------------------------------------------------------------------

fn apply_fog(color: vec3<f32>, world_pos: vec3<f32>) -> vec3<f32> {
    let density = clamp(lighting.fog_color.w, 0.0, 1.0);
    if (density <= 0.0) {
        return color;
    }
    let delta = world_pos - camera.camera_pos.xyz;
    let dist2 = dot(delta, delta);
    let start = lighting.fog_params.x;
    if (dist2 <= start * start) {
        return color;
    }
    let dist = sqrt(dist2);
    let span = max(lighting.fog_params.y - start, 1e-4);
    let factor = clamp((dist - start) / span, 0.0, 1.0) * density;
    return mix(color, lighting.fog_color.rgb, factor);
}

// --- classic path ---------------------------------------------------------

@fragment
fn fs_opaque(in: VertexOutput) -> @location(0) vec4<f32> {
    let base = textureSample(t_atlas, s_atlas, in.uv);
    // tint.rgb = biome tint; tint.a = baked ambient occlusion.
    // BREAD-defined block light: unlit faces keep a 0.2 ambient floor.
    let sky = in.light.y * lighting.emissive.z;
    let lit = max(in.light.x, sky);
    let light = mix(0.2, 1.0, lit);
    let color = base.rgb * in.tint.rgb * in.tint.a * light * shadow_factor(in.world_pos);
    return vec4<f32>(apply_fog(color, in.world_pos), base.a);
}

@fragment
fn fs_cutout(in: VertexOutput) -> @location(0) vec4<f32> {
    let tex = textureSample(t_atlas, s_atlas, in.uv);
    // Cutout coverage comes from the texture alpha. tint.a is AO, never
    // transparency, so it must not participate in the discard test.
    if (tex.a < 0.5) {
        discard;
    }
    let sky = in.light.y * lighting.emissive.z;
    let lit = max(in.light.x, sky);
    let light = mix(0.2, 1.0, lit);
    let color = tex.rgb * in.tint.rgb * in.tint.a * light * shadow_factor(in.world_pos);
    return vec4<f32>(apply_fog(color, in.world_pos), tex.a);
}

@fragment
fn fs_translucent(in: VertexOutput) -> @location(0) vec4<f32> {
    let tex = textureSample(t_atlas, s_atlas, in.uv);
    // Straight-alpha translucent: tint.a is opacity (AO does not apply here).
    let sky = in.light.y * lighting.emissive.z;
    let lit = max(in.light.x, sky);
    let light = mix(0.2, 1.0, lit);
    let color = tex.rgb * in.tint.rgb * light * shadow_factor(in.world_pos);
    return vec4<f32>(apply_fog(color, in.world_pos), in.tint.a);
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
    let shaded = shade_pbr(albedo, mer, n, v) * in.tint.a;
    let sky = in.light.y * lighting.emissive.z;
    let lit = max(in.light.x, sky);
    let light = mix(0.2, 1.0, lit) * shadow_factor(in.world_pos);
    return vec4<f32>(apply_fog(shaded * light, in.world_pos), albedo_sample.a);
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
    let shaded = shade_pbr(albedo, mer, n, v) * in.tint.a;
    let sky = in.light.y * lighting.emissive.z;
    let lit = max(in.light.x, sky);
    let light = mix(0.2, 1.0, lit) * shadow_factor(in.world_pos);
    return vec4<f32>(apply_fog(shaded * light, in.world_pos), 1.0);
}
"#;

/// Depth-only shadow vertex shader. Self-contained light-space transform.
pub const SHADOW_WGSL: &str = r#"
@group(0) @binding(0) var<uniform> light_vp: mat4x4<f32>;

struct VsOut {
    @builtin(position) position: vec4<f32>,
};

@vertex
fn vs_shadow(@location(0) position: vec3<f32>) -> VsOut {
    var out: VsOut;
    out.position = light_vp * vec4<f32>(position, 1.0);
    return out;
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
    fn ui_wgsl_is_valid_wgsl() {
        let module = naga::front::wgsl::parse_str(UI_WGSL).expect("UI WGSL must parse");
        naga::valid::Validator::new(
            naga::valid::ValidationFlags::all(),
            naga::valid::Capabilities::all(),
        )
        .validate(&module)
        .expect("UI WGSL must validate");
        let names: Vec<_> = module
            .entry_points
            .iter()
            .map(|e| e.name.as_str())
            .collect();
        assert!(names.contains(&"vs_ui"));
        assert!(names.contains(&"fs_ui"));
    }

    #[test]
    fn ui_icon_wgsl_is_valid_wgsl() {
        let module = naga::front::wgsl::parse_str(UI_ICON_WGSL).expect("icon WGSL parses");
        naga::valid::Validator::new(
            naga::valid::ValidationFlags::all(),
            naga::valid::Capabilities::all(),
        )
        .validate(&module)
        .expect("icon WGSL validates");
        let names: Vec<_> = module
            .entry_points
            .iter()
            .map(|e| e.name.as_str())
            .collect();
        assert!(names.contains(&"vs_ui_icon"));
        assert!(names.contains(&"fs_ui_icon"));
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
            "vs_sky",
            "fs_opaque",
            "fs_cutout",
            "fs_opaque_pbr",
            "fs_cutout_pbr",
            "fs_sky",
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
    fn tint_alpha_is_ambient_occlusion_not_cutout_alpha() {
        let source = TEXTURED_WGSL;
        let opaque = source.find("fn fs_opaque(").unwrap();
        let cutout = source.find("fn fs_cutout(").unwrap();
        let pbr_o = source.find("fn fs_opaque_pbr(").unwrap();
        let pbr_c = source.find("fn fs_cutout_pbr(").unwrap();
        for (name, start, end) in [
            ("fs_opaque", opaque, cutout),
            ("fs_cutout", cutout, pbr_o),
            ("fs_opaque_pbr", pbr_o, pbr_c),
        ] {
            let body = &source[start..end];
            assert!(body.contains("in.tint.a"), "{name} applies AO");
        }
        let cutout_body = &source[cutout..pbr_o];
        assert!(
            cutout_body.contains("if (tex.a < 0.5)"),
            "texture alpha discards"
        );
        assert!(
            !cutout_body.contains("* in.tint;"),
            "cutout must not multiply coverage by tint alpha"
        );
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
            "lighting.sky_zenith",
            "lighting.sky_horizon",
            "lighting.sky_sun_glow",
            "lighting.fog_color",
            "lighting.fog_params",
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
