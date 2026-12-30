// Shared DAO math for the gamma and linear HDR frames.
const PI: f32 = 3.14159274;

struct Lit {
    diffuse: vec3<f32>,
    specular: vec3<f32>,
};

// The highlight counts only where the surface faces the light, including N.L == 0.
fn blinn_phong_light(n: vec3<f32>, v: vec3<f32>, l: vec3<f32>, colour: vec3<f32>, exponent: f32) -> Lit {
    var out: Lit;
    let n_dot_l = dot(n, l);
    if (n_dot_l >= 0.0) {
        let h = normalize(v + l);
        out.diffuse = n_dot_l * colour;
        out.specular = pow(max(dot(n, h), 0.0), exponent) * colour;
    } else {
        out.diffuse = vec3<f32>(0.0);
        out.specular = vec3<f32>(0.0);
    }
    return out;
}

struct PbrSurface {
    diffuse: vec3<f32>,
    f0: vec3<f32>,
    roughness: f32,
};

fn metallic_roughness(color: vec3<f32>, metallic: f32, roughness: f32) -> PbrSurface {
    return PbrSurface(color * (1.0 - metallic), mix(vec3<f32>(0.04), color, metallic), clamp(roughness, 0.12, 1.0));
}

// The linear irradiance of a light register. Authored registers hold gamma-encoded root amplitudes, negative for a light
// that darkens; the extra figure lights are already linear. The game's light is what a white matte surface facing it
// sends back, which is the irradiance over pi.
fn pbr_incident(color: vec3<f32>, linear: bool) -> vec3<f32> {
    return PI * select(sign(color) * srgb_to_linear_extended(abs(color)), color, linear);
}

// The reflectance at a grazing angle. It is 1 for every real material. The darkest ones reflect 2 percent seen straight
// on, so less than that stands for a place in shadow, whose edge fades with it (Lagarde and de Rousiers, "Moving
// Frostbite to Physically Based Rendering", 2014). Otherwise black in a map turns white at the edge against a lamp.
fn grazing_reflectance(f0: vec3<f32>) -> f32 {
    return saturate(50.0 * dot(f0, vec3<f32>(1.0 / 3.0)));
}

// The glTF metallic-roughness highlight of a light: GGX, height-correlated Smith visibility and Schlick Fresnel. The
// diffuse is not worked out by light: the game adds its lights' roots before the transfer, where they strengthen each
// other, so a surface lit one light at a time comes out darker than its neighbours. The callers use the game's sum.
fn pbr_specular(n: vec3<f32>, v: vec3<f32>, l: vec3<f32>, color: vec3<f32>, surface: PbrSurface) -> vec3<f32> {
    let nl = max(dot(n, l), 0.0);
    if (nl <= 0.0) {
        return vec3<f32>(0.0);
    }
    let h = (v + l) * inverseSqrt(max(dot(v + l, v + l), 0.000001));
    let nv = max(dot(n, v), 0.0001);
    let nh = saturate(dot(n, h));
    let vh = saturate(dot(v, h));
    let alpha = surface.roughness * surface.roughness;
    let a2 = alpha * alpha;
    let denom = (1.0 - nh * nh) + nh * nh * a2;
    let distribution = a2 / (PI * denom * denom);
    let visibility = 0.5 / (nl * sqrt(nv * nv * (1.0 - a2) + a2) + nv * sqrt(nl * nl * (1.0 - a2) + a2));
    let fresnel = mix(surface.f0, vec3<f32>(grazing_reflectance(surface.f0)), pow(1.0 - vh, 5.0));
    return color * nl * fresnel * distribution * visibility;
}

// The mip of the room probe's authored chain that stands for a roughness.
fn pbr_reflection_mip(roughness: f32, levels: u32) -> f32 {
    return roughness * (2.0 - roughness) * f32(levels - 1u);
}

// Ambient and reflected light. `env` is linear. The caller samples it, as SPIR-V cannot pass a bindless texture on.
fn pbr_indirect(surface: PbrSurface, ao: f32, nv: f32, ambient: vec3<f32>, env: vec3<f32>) -> vec3<f32> {
    let roughness = surface.roughness;
    // Karis's analytic fit of the integrated GGX BRDF, returning the scale and bias on F0.
    let r = mix(vec4<f32>(1.0, 0.0425, 1.04, -0.04), vec4<f32>(0.0, 0.015, 0.468, -0.018), roughness);
    let a004 = min(r.x * r.x, exp2(-9.28 * nv)) * r.x + r.y;
    let ab = vec2<f32>(-1.04, 1.04) * a004 + r.zw;
    let specular = clamp(surface.f0 * ab.x + ab.y * grazing_reflectance(surface.f0), vec3<f32>(0.0), vec3<f32>(1.0));
    return ao * (ambient * surface.diffuse * (1.0 - specular) + env * specular);
}

// How deep an authored height map is from black to white, as a share of the width of its picture (docs/PBR.md).
const HEIGHT_DEPTH: f32 = 0.055;

// How much of the room's reflection reaches a baked surface. The probe is taken in the open and knows nothing of what
// stands around the surface, so a dark corner would shine with the light of the whole room. The light that falls here,
// against what the probe has on average on this side (`room`, its last mip), stands for how open the place is. Both are
// the radiance of a white matte surface. A mirror shows one spot of the room, which this says nothing about.
fn pbr_reflection_share(roughness: f32, light: vec3<f32>, room: vec3<f32>) -> f32 {
    let luma = vec3<f32>(0.2126, 0.7152, 0.0722);
    let share = saturate(dot(light, luma) / max(dot(room, luma), 0.000001));
    return mix(1.0, share, smoothstep(0.1, 0.3, roughness));
}

fn half_lambert_squared(n_dot_l: f32) -> f32 {
    let h = n_dot_l * 0.5 + 0.5;
    return saturate(h * h);
}

// IEC 61966-2-1 transfer for hardware *Srgb textures and the sRGB display/swapchain boundary.
fn iec_linear_to_srgb(c: vec3<f32>) -> vec3<f32> {
    let encoded = 1.055 * pow(max(c, vec3<f32>(0.0)), vec3<f32>(1.0 / 2.4)) - 0.055;
    return select(encoded, 12.92 * c, c <= vec3<f32>(0.0031308));
}

fn iec_srgb_to_linear(c: vec3<f32>) -> vec3<f32> {
    let decoded = pow(max((c + 0.055) / 1.055, vec3<f32>(0.0)), vec3<f32>(2.4));
    return select(decoded, c / 12.92, c <= vec3<f32>(0.04045));
}

// Pure power-law γ=2.2 working transfer so `albedo * lightmap` stays scale-invariant into deep
// shadows (`(a^2.2 * L^2.2)^(1/2.2) == a * L`) without IEC sRGB's 12.92 linear-toe crush.
const WORKING_GAMMA: f32 = 2.2;
const INV_WORKING_GAMMA: f32 = 1.0 / 2.2;

fn linear_to_srgb_extended(c: vec3<f32>) -> vec3<f32> {
    return pow(max(c, vec3<f32>(0.0)), vec3<f32>(INV_WORKING_GAMMA));
}

fn srgb_to_linear_extended(c: vec3<f32>) -> vec3<f32> {
    return pow(max(c, vec3<f32>(0.0)), vec3<f32>(WORKING_GAMMA));
}

// Reject NaN and infinity per channel before blending. Check the exponent bits
// directly so this also works with fast floating-point comparisons.
fn vfx_finite(c: vec4<f32>) -> vec4<f32> {
    let exponent = vec4<u32>(0x7f800000u);
    return select(c, vec4<f32>(0.0), (bitcast<vec4<u32>>(c) & exponent) == exponent);
}

// Sprite, Chunky and both reticle paths share this output. Preserve over-white
// tints, but keep even malformed inputs finite in half precision (128^2.2 < 65504).
fn vfx_output(rgb: vec3<f32>, alpha: f32) -> vec4<f32> {
    let c = vfx_finite(vec4<f32>(rgb, alpha));
    let colour = clamp(c.rgb, vec3<f32>(0.0), vec3<f32>(128.0));
    @if(VFX_AUTHORED)
    return vec4<f32>(colour, saturate(c.a));
    @else
    return vec4<f32>(srgb_to_linear_extended(colour), saturate(c.a));
}

// Outputs working-linear HDR normally, or authored γ=2.2 when blending in the composite pass
// (`VFX_AUTHORED`, used by `FadeoutGeometry` / `FadeoutGeometry2` / `Occluder` so faded meshes
// match vanilla DX9 blending).
fn authored_or_linear_output(colour: vec3<f32>, alpha: f32) -> vec4<f32> {
    @if(VFX_AUTHORED) {
        return vec4<f32>(linear_to_srgb_extended(colour), saturate(alpha));
    }
    @else {
        return vec4<f32>(colour, saturate(alpha));
    }
}

@if(ENHANCED_RELIEF)
fn dao_enhanced_relief() -> bool {
    return true;
}
@else
fn dao_enhanced_relief() -> bool {
    return false;
}

@if(ENHANCED_RELIEF)
fn authored_relief(relief: f32) -> f32 {
    return pow(max(relief, 0.0), INV_WORKING_GAMMA);
}
@else
fn authored_relief(relief: f32) -> f32 {
    return 1.0;
}

// Blends a working-linear HDR colour toward an authored γ=2.2 target in authored space,
// preserving HDR headroom above white through the blend.
fn mix_toward_authored(colour_lin: vec3<f32>, target_auth: vec3<f32>, t: f32) -> vec3<f32> {
    return srgb_to_linear_extended(mix(linear_to_srgb_extended(colour_lin), target_auth, t));
}

// The game blends fog in authored γ=2.2 space. The transfer keeps values above white through the blend.
fn mix_hdr_fog(colour: vec3<f32>, fog_auth: vec3<f32>, kept: f32) -> vec3<f32> {
    return mix_toward_authored(colour, fog_auth, 1.0 - kept);
}

// A scene's fog, a row of the shared buffer the level's families bind (render/material/scene_fog.rs): mml_vFogParams,
// the authored colour with the intensity squared in w, then x one less the cap and y 1 where the scene has fog.
struct SceneFog {
    colour: vec4<f32>,
    params: vec4<f32>,
};

// Applies scene fog directly in authored γ=2.2 space (zero pow() calls), clamping below zero
// to match linear_to_srgb_extended before blending toward fog.colour.rgb.
fn fog_authored(colour_auth: vec3<f32>, to_eye: vec3<f32>, fog: SceneFog) -> vec3<f32> {
    if (fog.params.y > 0.0) {
        let d2 = dot(to_eye, to_eye);
        let kept = max(min(exp(-d2 * fog.colour.w), 1.0), fog.params.x);
        return mix(fog.colour.rgb, max(colour_auth, vec3<f32>(0.0)), kept);
    }
    return colour_auth;
}

fn apply_scene_fog(colour: vec3<f32>, to_eye: vec3<f32>, fog: SceneFog) -> vec3<f32> {
    return apply_fog(colour, to_eye, fog.colour, fog.params);
}

fn apply_fog(colour: vec3<f32>, to_eye: vec3<f32>, fog_colour: vec4<f32>, fog_params: vec4<f32>) -> vec3<f32> {
    if (fog_params.y > 0.0) {
        let d2 = dot(to_eye, to_eye);
        let kept = max(min(exp(-d2 * fog_colour.w), 1.0), fog_params.x);
        return mix_hdr_fog(colour, fog_colour.rgb, kept);
    }
    return colour;
}

// Shared GPU point-light record (32 bytes, matching Rust `SceneLight` / `CharacterLightData`).
struct SceneLight {
    pos_reach: vec4<f32>,
    color: vec4<f32>,
};

// Dynamic point-light list shared by static meshes, terrain, trees, and VFX meshes.
struct DynamicLights {
    count: vec4<u32>,
    lights: array<SceneLight>,
};

// Cosine squared over the reach from an already-clamped light distance `d = max(length(to_light), 0.001)`.
fn lamp_falloff_dist(d: f32, reach: f32) -> f32 {
    let fall = cos(saturate(d / reach) * PI * 0.5);
    return fall * fall;
}

// Cosine squared over the reach, with the same near-light distance floor as DX9.
fn lamp_falloff(to_light: vec3<f32>, reach: f32) -> f32 {
    return lamp_falloff_dist(max(length(to_light), 0.001), reach);
}

// Smoothstep rim falloff from `mml_vFalloffParams.zw` (`falloff_z` = width, `falloff_w` = strength).
fn rim_falloff(n_dot_v: f32, falloff_z: f32, falloff_w: f32) -> f32 {
    let start = 1.0 - falloff_z;
    let s = saturate(((1.0 - n_dot_v) - start) / max(falloff_z, 1.0e-5));
    return s * s * (3.0 - 2.0 * s) * falloff_w;
}

// Jimenez (2014) Interleaved Gradient Noise for banding-free per-pixel dithering/rotation.
fn interleaved_gradient_noise(pixel: vec2<f32>) -> f32 {
    return fract(52.9829189 * fract(dot(pixel, vec2<f32>(0.06711056, 0.00583715))));
}

// D3DCMPFUNC 26..33 against quantized 8-bit alpha; an absent test always passes.
fn alpha_test_discard(alpha: f32, params: vec4<f32>) -> bool {
    if (params.z == 0.0) {
        return false;
    }
    let a = u32(round(saturate(alpha) * 255.0));
    let r = u32(round(params.y * 255.0));
    let function = u32(params.x);
    var passes = true;
    if (function == 26u) {
        passes = false;
    } else if (function == 27u) {
        passes = a < r;
    } else if (function == 28u) {
        passes = a == r;
    } else if (function == 29u) {
        passes = a <= r;
    } else if (function == 30u) {
        passes = a > r;
    } else if (function == 31u) {
        passes = a != r;
    } else if (function == 32u) {
        passes = a >= r;
    }
    return !passes;
}

// DXT5nm stores tangent x in alpha and y in green. Do not normalize the unpacked vector.
fn unpack_dx9_normal(texel: vec4<f32>) -> vec3<f32> {
    let x = texel.a * 2.0 - 1.0;
    let y = texel.g * 2.0 - 1.0;
    return vec3<f32>(x, y, sqrt(max(1.0 - x * x - y * y, 0.0)));
}

// A PBR normal map's texel in the game's layout (NormalLayout): 0 the game's own, 1 and 2 X in red, 1 with green up.
fn pbr_normal_texel(texel: vec4<f32>, stored: f32) -> vec4<f32> {
    if (stored < 0.5) {
        return texel;
    }
    return vec4<f32>(0.0, select(texel.g, 1.0 - texel.g, stored < 1.5), 0.0, texel.r);
}

fn frame_colour(colour: vec3<f32>) -> vec3<f32> {
    return max(colour, vec3<f32>(0.0));
}

// Applies CPU-precomputed working-linear `tint_divide` factors (`frame_space::tint_divide_factors`):
// `factors.rgb = 1 / srgb_to_linear_scalar(safe(1 - tint.rgb))`, `factors.a = max(1 - tint.a, 0)^2.2`.
fn tint_divide(colour: vec3<f32>, factors: vec4<f32>) -> vec3<f32> {
    return frame_colour(colour * factors.rgb) * factors.a;
}

// Bevy world axes to the original game's axes.
fn game_axes(v: vec3<f32>) -> vec3<f32> {
    return vec3<f32>(v.x, -v.z, v.y);
}

// Inverse of `game_axes`: DAO (x, -z, y) back to Bevy world axes (x, y, z).
fn bevy_axes(g: vec3<f32>) -> vec3<f32> {
    return vec3<f32>(g.x, g.z, -g.y);
}

// Baked-lightmap & ambient-probe normal-map relief (from DAOElgaraShaders bake.hlsl).
// Shapes flat baked lightmaps and per-vertex SH probes by how much the normal map tilts
// toward overhead / sunward light, keeping flat surfaces at 1.0 to preserve authored brightness.
@if(ENHANCED_RELIEF)
fn dao_relief_factor(mapped_bevy: vec3<f32>, flat_bevy: vec3<f32>, sun_dir_bevy: vec3<f32>, has_sun: bool) -> f32 {
    let mapped = normalize(game_axes(mapped_bevy));
    let flat = normalize(game_axes(flat_bevy));
    let to_sun = select(vec3<f32>(0.0), game_axes(-sun_dir_bevy), has_sun);
    let light = normalize(vec3<f32>(to_sun.xy * 0.6, 1.0));
    let relief = dot(mapped - flat, light);
    return clamp(1.0 + 0.85 * relief, 0.45, 1.7);
}
@else
fn dao_relief_factor(mapped_bevy: vec3<f32>, flat_bevy: vec3<f32>, sun_dir_bevy: vec3<f32>, has_sun: bool) -> f32 {
    return 1.0;
}

// Geometric specular anti-aliasing (Tokuyoshi & Kaplanyan 2019).
// Widens Blinn-Phong specular lobes where screen-space normal derivatives indicate sub-pixel
// curvature, eliminating shimmering fireflies on grazing stone floors and armor bevels.
@if(ENHANCED_RELIEF)
fn dao_calmed_exponent(exponent: f32, n: vec3<f32>) -> f32 {
    let dndx = dpdx(n);
    let dndy = dpdy(n);
    let variance = min(0.18, 0.25 * (dot(dndx, dndx) + dot(dndy, dndy)));
    let alpha2 = 2.0 / (exponent + 2.0);
    let filtered = clamp(alpha2 + variance, 2.0 / 258.0, 1.0);
    return max(2.0 / filtered - 2.0, 1.0);
}
@else
fn dao_calmed_exponent(exponent: f32, n: vec3<f32>) -> f32 {
    return exponent;
}

// View-dependent sun translucency for thin foliage (leaves, fronds, bushes, grass).
// Illuminated only where unshadowed (`shadow`) and viewed toward or backlit by the sun.
@if(ENHANCED_RELIEF)
fn dao_foliage_translucency(
    geometric: vec3<f32>,
    to_eye: vec3<f32>,
    to_sun: vec3<f32>,
    sun_authored: vec3<f32>,
    shadow: f32,
) -> vec3<f32> {
    let v = normalize(to_eye);
    let back_l = normalize(to_sun + geometric * 0.35);
    let view_trans = pow(saturate(dot(v, -back_l)), 3.0) * 0.50;
    let wrap_trans = saturate(dot(-geometric, to_sun)) * 0.22;
    return sun_authored * (shadow * (view_trans + wrap_trans)) * vec3<f32>(1.12, 1.05, 0.72);
}
@else
fn dao_foliage_translucency(
    geometric: vec3<f32>,
    to_eye: vec3<f32>,
    to_sun: vec3<f32>,
    sun_authored: vec3<f32>,
    shadow: f32,
) -> vec3<f32> {
    return vec3<f32>(0.0);
}

// Pre-integrated warm red-shifted skin subsurface wrap smoothly bridging the N.L == 0 terminator.
@if(ENHANCED_RELIEF)
fn dao_skin_subsurface(n_dot_l: f32, scatter_width: f32) -> vec3<f32> {
    let wrap_band = smoothstep(-0.32, 0.04, n_dot_l) * (1.0 - smoothstep(0.0, 0.42, n_dot_l));
    return wrap_band * vec3<f32>(0.22, 0.068, 0.028) * saturate(0.5 + 0.5 * scatter_width);
}
@else
fn dao_skin_subsurface(n_dot_l: f32, scatter_width: f32) -> vec3<f32> {
    return vec3<f32>(0.0);
}

// Subtle wet clearcoat sheen on blood-splattered character skin, armor, and weapons.
@if(ENHANCED_RELIEF)
fn dao_gore_wet_sheen(
    wetness: f32,
    n: vec3<f32>,
    v: vec3<f32>,
    env_authored: vec3<f32>,
    irradiance: vec3<f32>,
) -> vec3<f32> {
    if (wetness <= 0.01) {
        return vec3<f32>(0.0);
    }
    let fresnel = pow(1.0 - saturate(dot(n, v)), 3.0);
    let env_lin = srgb_to_linear_extended(max(env_authored, vec3<f32>(0.0)));
    let luma_gate = saturate(dot(irradiance, vec3<f32>(0.2126, 0.7152, 0.0722)) * 2.5);
    let tint = mix(vec3<f32>(0.42, 0.07, 0.05), vec3<f32>(1.0, 0.86, 0.84), fresnel);
    return (env_lin * 0.45 + vec3<f32>(0.08) * luma_gate) * tint * ((0.18 + 0.82 * fresnel) * wetness * 0.35);
}
@else
fn dao_gore_wet_sheen(
    wetness: f32,
    n: vec3<f32>,
    v: vec3<f32>,
    env_authored: vec3<f32>,
    irradiance: vec3<f32>,
) -> vec3<f32> {
    return vec3<f32>(0.0);
}

// Derivative-sharpened cutout coverage for hardware Alpha-to-Coverage (A2C).
// Rescales the alpha ramp to 1 screen pixel around `threshold` while clamping the slope
// so alpha == 0.0 never bleeds dark border texels and alpha == 1.0 stays 100% solid.
fn sharpen_cutout_alpha_fw(alpha: f32, threshold: f32, fw: f32) -> f32 {
    let t = clamp(threshold, 0.004, 0.996);
    let max_slope = max(min(t, 1.0 - t) * 1.95, 1e-4);
    let slope = clamp(fw, 1e-4, max_slope);
    return saturate((alpha - t) / slope + 0.5);
}

fn sharpen_cutout_alpha(alpha: f32, threshold: f32) -> f32 {
    return sharpen_cutout_alpha_fw(alpha, threshold, fwidth(alpha));
}

// Returns true when `alpha_test` is an active D3DCMP_GREATER (30) or D3DCMP_GREATEREQUAL (32) test
// suitable for Alpha-to-Coverage sharpening.
fn alpha_test_is_greater(params: vec4<f32>) -> bool {
    if (params.z == 0.0) {
        return false;
    }
    let function = u32(params.x);
    return function == 30u || function == 32u;
}

// Alpha-test discard decision for `A2C_PREPASS_CORE` prepasses: keeps only fully covered interior
// pixels (`>= 0.99`) when sharpening a `GREATER`/`GREATEREQUAL` cutout, otherwise falls back to
// exact `alpha_test_discard`.
fn a2c_prepass_alpha_test_discard(alpha: f32, fw: f32, params: vec4<f32>) -> bool {
    if (alpha_test_is_greater(params)) {
        return sharpen_cutout_alpha_fw(alpha, params.y, fw) < 0.99;
    }
    return alpha_test_discard(alpha, params);
}

// Screen-space motion vector (UV-space delta) from current and previous unjittered clip positions.
fn prepass_motion_vector(clip_position_t: vec4<f32>, previous_clip_position_t: vec4<f32>) -> vec2<f32> {
    let clip_position = clip_position_t.xy / clip_position_t.w;
    let previous_clip_position = previous_clip_position_t.xy / previous_clip_position_t.w;
    return (clip_position - previous_clip_position) * vec2<f32>(0.5, -0.5);
}

// Energy-conserving GGX + height-correlated Smith masking-shadowing + Schlick Fresnel specular
// calibrated to DAO's Blinn-Phong exponent (`a^2 = 2 / (2.2 * exp + 2)`), preserving authored
// specular-mask brightness while replacing plastic Blinn-Phong blobs with crisp metallic glints
// and realistic grazing-angle sheen on armor, weapons, leather, and stone.
@if(ENHANCED_RELIEF)
fn dao_ggx_lobe(n: vec3<f32>, v: vec3<f32>, l: vec3<f32>, n_dot_l: f32, exponent: f32) -> f32 {
    let h = normalize(v + l);
    let a2 = clamp(2.0 / (exponent * WORKING_GAMMA + 2.0), 0.004, 0.85);
    let n_dot_v = max(dot(n, v), 1e-3);
    let n_dot_h = saturate(dot(n, h));
    let v_dot_h = saturate(dot(v, h));
    let denom_d = n_dot_h * n_dot_h * (a2 - 1.0) + 1.0;
    let d_norm = (a2 * a2) / max(denom_d * denom_d, 1e-6);
    let g_v = n_dot_l * sqrt(n_dot_v * n_dot_v * (1.0 - a2) + a2);
    let g_l = n_dot_v * sqrt(n_dot_l * n_dot_l * (1.0 - a2) + a2);
    let g_term = (2.0 * n_dot_l * n_dot_v) / max(g_v + g_l, 1e-4);
    let fresnel = mix(0.65, 1.45, pow(1.0 - v_dot_h, 5.0));
    let peak_gain = mix(0.55, 1.85, saturate(exponent / 128.0));
    return min(d_norm * g_term * fresnel * peak_gain, 3.2);
}

@if(ENHANCED_RELIEF)
fn dao_specular_light_authored(n: vec3<f32>, v: vec3<f32>, l: vec3<f32>, colour: vec3<f32>, exponent: f32) -> Lit {
    var out: Lit;
    let n_dot_l = dot(n, l);
    if (n_dot_l > 0.0) {
        out.diffuse = n_dot_l * colour;
        out.specular = pow(max(dao_ggx_lobe(n, v, l, n_dot_l, exponent), 0.0), INV_WORKING_GAMMA) * colour;
    } else {
        out.diffuse = vec3<f32>(0.0);
        out.specular = vec3<f32>(0.0);
    }
    return out;
}
@else
fn dao_specular_light_authored(n: vec3<f32>, v: vec3<f32>, l: vec3<f32>, colour: vec3<f32>, exponent: f32) -> Lit {
    return blinn_phong_light(n, v, l, colour, exponent);
}

@if(ENHANCED_RELIEF)
fn dao_specular_light_linear(n: vec3<f32>, v: vec3<f32>, l: vec3<f32>, colour: vec3<f32>, exponent: f32) -> Lit {
    var out: Lit;
    let n_dot_l = dot(n, l);
    if (n_dot_l > 0.0) {
        out.diffuse = n_dot_l * colour;
        out.specular = dao_ggx_lobe(n, v, l, n_dot_l, exponent) * colour;
    } else {
        out.diffuse = vec3<f32>(0.0);
        out.specular = vec3<f32>(0.0);
    }
    return out;
}
@else
fn dao_specular_light_linear(n: vec3<f32>, v: vec3<f32>, l: vec3<f32>, colour: vec3<f32>, exponent: f32) -> Lit {
    return blinn_phong_light(n, v, l, colour, exponent);
}

// Schlick Fresnel grazing boost for environment cubemap reflections on smooth armor, weapons, and props.
@if(ENHANCED_RELIEF)
fn dao_env_fresnel_boost(n: vec3<f32>, v: vec3<f32>, exponent: f32) -> f32 {
    let smooth_w = saturate((exponent - 8.0) / 120.0);
    let fresnel = pow(1.0 - saturate(dot(n, v)), 4.0);
    return 1.0 + fresnel * mix(0.18, 0.75, smooth_w);
}
@else
fn dao_env_fresnel_boost(n: vec3<f32>, v: vec3<f32>, exponent: f32) -> f32 {
    return 1.0;
}

// The random value, 0 to 1, of a corner of a noise grid: `corner` is whole numbers. (PCG3D: Jarzynski and Olano, "Hash
// Functions for GPU Rendering", JCGT 2020.)
//
// Integer arithmetic, so the cells that share a corner agree on its value. A float hash does not hold that: NVIDIA's
// Vulkan compiler makes `(i + 1) * k` into `i * k + k`, whose last bits differ, and the hash turns that into another
// value, a seam along the cell's edge (#669).
fn grid_hash(corner: vec3<f32>) -> f32 {
    var v = bitcast<vec3<u32>>(vec3<i32>(corner)) * 1664525u + 1013904223u;
    v.x += v.y * v.z;
    v.y += v.z * v.x;
    v.z += v.x * v.y;
    v ^= v >> vec3<u32>(16u);
    v.x += v.y * v.z;
    return f32(v.x >> 8u) / 16777216.0; // the 24 bits an f32 holds exactly
}

// 2D value noise for terrain micro-detail and anti-tiling: x the value, yz its exact slope along p.
@if(ENHANCED_RELIEF)
fn dao_value_noise2(p: vec2<f32>) -> vec3<f32> {
    let i = vec3<f32>(floor(p), 0.0);
    let f = fract(p);
    let u = f * f * (3.0 - 2.0 * f);
    let du = 6.0 * f * (1.0 - f);
    let a = grid_hash(i);
    let b = grid_hash(i + vec3<f32>(1.0, 0.0, 0.0));
    let c = grid_hash(i + vec3<f32>(0.0, 1.0, 0.0));
    let d = grid_hash(i + vec3<f32>(1.0, 1.0, 0.0));
    let value = mix(mix(a, b, u.x), mix(c, d, u.x), u.y);
    return vec3<f32>(value, du * vec2<f32>(mix(b - a, d - c, u.y), mix(c - a, d - b, u.x)));
}

// How high the terrain's micro-detail stands from its lowest to its highest, in metres.
@if(ENHANCED_RELIEF)
const TERRAIN_GRAIN_HEIGHT: f32 = 0.07;

// Procedural close-up terrain micro-detail and subtle hillside anti-tiling.
// Returns (tilt_x, tilt_z, albedo_multiplier, specular_multiplier): the tilt is what the grain adds to an upward
// normal's world x and z.
@if(ENHANCED_RELIEF)
fn dao_terrain_detail(world_xz: vec2<f32>, dist: f32) -> vec4<f32> {
    // Low-frequency organic macro variation (~13 m & ~5 m wavelengths) to break up hillside tiling.
    let macro_fade = smoothstep(3.0, 12.0, dist);
    let m0 = dao_value_noise2(world_xz * 0.075).x;
    let m1 = dao_value_noise2(world_xz * 0.19 + vec2<f32>(17.3, -9.1)).x;
    let macro_var = (m0 * 0.65 + m1 * 0.35 - 0.5) * 0.13 * macro_fade;

    // Close-up micro-grain & subtle normal perturbation (fades smoothly over 2..20 m).
    let near_fade = 1.0 - smoothstep(2.0, 20.0, dist);
    var tilt = vec2<f32>(0.0);
    var micro_alb = 0.0;
    var micro_spec = 1.0;
    if (near_fade > 0.001) {
        let coarse = dao_value_noise2(world_xz * 2.1);
        let fine = dao_value_noise2(world_xz * 5.7 + vec2<f32>(4.1, 7.9));
        let height = coarse.x * 0.65 + fine.x * 0.35;
        let slope = coarse.yz * (0.65 * 2.1) + fine.yz * (0.35 * 5.7);
        tilt = -slope * (TERRAIN_GRAIN_HEIGHT * near_fade);
        micro_alb = (height - 0.5) * 0.11 * near_fade;
        micro_spec = 1.0 + (height - 0.5) * 0.28 * near_fade;
    }
    return vec4<f32>(tilt, 1.0 + macro_var + micro_alb, micro_spec);
}
@else
fn dao_terrain_detail(world_xz: vec2<f32>, dist: f32) -> vec4<f32> {
    return vec4<f32>(0.0, 0.0, 1.0, 1.0);
}

// 4-tap cubic B-spline lightmap tap coordinates and axis blend weights (Sigg & Hadwiger 2005).
// Strictly non-negative weights (zero ringing / zero overshoot), clamped half a texel inside
// `[offset, offset + scale]` so lightmap atlas sub-charts never bleed across chart borders.
@if(ENHANCED_RELIEF)
struct DaoBicubicTaps {
    uv0: vec2<f32>,
    uv1: vec2<f32>,
    weight0: vec2<f32>,
};

@if(ENHANCED_RELIEF)
fn dao_bicubic_lightmap_taps(
    uv: vec2<f32>,
    tex_size: vec2<f32>,
    offset_scale: vec4<f32>,
) -> DaoBicubicTaps {
    let inv_size = vec2<f32>(1.0) / max(tex_size, vec2<f32>(1.0));
    let texel = uv * tex_size - vec2<f32>(0.5);
    let f = fract(texel);
    let base = floor(texel) + vec2<f32>(0.5);
    let f2 = f * f;
    let f3 = f2 * f;

    let w0 = (1.0 / 6.0) * (vec2<f32>(1.0) - 3.0 * f + 3.0 * f2 - f3);
    let w1 = (1.0 / 6.0) * (vec2<f32>(4.0) - 6.0 * f2 + 3.0 * f3);
    let w2 = (1.0 / 6.0) * (vec2<f32>(1.0) + 3.0 * f + 3.0 * f2 - 3.0 * f3);
    let w3 = (1.0 / 6.0) * f3;

    let g0 = w0 + w1;
    let g1 = w2 + w3;
    let h0 = (w1 / max(g0, vec2<f32>(1e-5))) - vec2<f32>(1.0);
    let h1 = (w3 / max(g1, vec2<f32>(1e-5))) + vec2<f32>(1.0);

    let rect_min = min(offset_scale.xy, offset_scale.xy + offset_scale.zw);
    let rect_max = max(offset_scale.xy, offset_scale.xy + offset_scale.zw);
    let center = 0.5 * (rect_min + rect_max);
    let half_span = max(0.5 * (rect_max - rect_min) - 0.5 * inv_size, vec2<f32>(0.0));
    let clamp_min = center - half_span;
    let clamp_max = center + half_span;

    let uv0 = clamp((base + h0) * inv_size, clamp_min, clamp_max);
    let uv1 = clamp((base + h1) * inv_size, clamp_min, clamp_max);
    return DaoBicubicTaps(uv0, uv1, g0);
}

@if(ENHANCED_RELIEF)
fn dao_sample_lightmap_grad(
    tex: texture_2d<f32>,
    samp: sampler,
    uv: vec2<f32>,
    ddx_lm: vec2<f32>,
    ddy_lm: vec2<f32>,
    offset_scale: vec4<f32>,
) -> vec4<f32> {
    let tex_size = vec2<f32>(textureDimensions(tex));
    let taps = dao_bicubic_lightmap_taps(uv, tex_size, offset_scale);
    let s00 = textureSampleGrad(tex, samp, vec2<f32>(taps.uv0.x, taps.uv0.y), ddx_lm, ddy_lm);
    let s10 = textureSampleGrad(tex, samp, vec2<f32>(taps.uv1.x, taps.uv0.y), ddx_lm, ddy_lm);
    let s01 = textureSampleGrad(tex, samp, vec2<f32>(taps.uv0.x, taps.uv1.y), ddx_lm, ddy_lm);
    let s11 = textureSampleGrad(tex, samp, vec2<f32>(taps.uv1.x, taps.uv1.y), ddx_lm, ddy_lm);
    return mix(mix(s11, s01, taps.weight0.x), mix(s10, s00, taps.weight0.x), taps.weight0.y);
}
@else
fn dao_sample_lightmap_grad(
    tex: texture_2d<f32>,
    samp: sampler,
    uv: vec2<f32>,
    ddx_lm: vec2<f32>,
    ddy_lm: vec2<f32>,
    offset_scale: vec4<f32>,
) -> vec4<f32> {
    return textureSampleGrad(tex, samp, uv, ddx_lm, ddy_lm);
}

// Under `ENHANCED_RELIEF`, 4-tap cubic B-spline lightmap fetch clamped inside `offset_scale` with
// continuous UV derivatives; otherwise vanilla single-tap bilinear sampling (`terrain1.psh:261`,
// `static1.psh:278`) so 1-texel baked shadows keep full authored depth.
@if(ENHANCED_RELIEF)
fn dao_sample_lightmap(
    tex: texture_2d<f32>,
    samp: sampler,
    uv: vec2<f32>,
    offset_scale: vec4<f32>,
) -> vec4<f32> {
    return dao_sample_lightmap_grad(tex, samp, uv, dpdx(uv), dpdy(uv), offset_scale);
}
@else
fn dao_sample_lightmap(
    tex: texture_2d<f32>,
    samp: sampler,
    uv: vec2<f32>,
    offset_scale: vec4<f32>,
) -> vec4<f32> {
    return textureSample(tex, samp, uv);
}

// Fade distance (metres) for universal soft-particle / soft-mesh depth fading on non-_DBA
// translucent and additive VFX (fire, smoke, mist, spell glow, volumetric effect spheres).
const UNIVERSAL_SOFT_PARTICLE_BIAS: f32 = 0.35;

// Smooth Hermite ramp over [0, bias] so VFX intersections with floors and walls dissolve
// without a linear knee or hard polygonal cutout.
fn universal_soft_particle_fade(depth_delta: f32, bias: f32) -> f32 {
    let t = saturate(depth_delta / max(bias, 1e-4));
    return t * t * (3.0 - 2.0 * t);
}

// Protects world-locked horizontal ground decals/splats sitting flat on floors from being faded
// away by the universal soft-particle ramp while keeping billboards and 3D VFX shells soft.
// Normalizes `dwdx` and `dwdy` before taking their cross product so the guard is invariant to
// camera distance and viewport resolution.
fn ground_decal_guard(
    dwdx: vec3<f32>,
    dwdy: vec3<f32>,
    world_pos: vec3<f32>,
    view_world_pos: vec3<f32>,
) -> f32 {
    let dx_len_sq = dot(dwdx, dwdx);
    let dy_len_sq = dot(dwdy, dwdy);
    if (dx_len_sq <= 1e-20 || dy_len_sq <= 1e-20) {
        return 0.0;
    }
    let quad_cross = cross(dwdx * inverseSqrt(dx_len_sq), dwdy * inverseSqrt(dy_len_sq));
    let len_sq = dot(quad_cross, quad_cross);
    if (len_sq <= 1e-6) {
        return 0.0;
    }
    let quad_n = quad_cross * inverseSqrt(len_sq);
    let to_eye = view_world_pos - world_pos;
    let eye_len_sq = dot(to_eye, to_eye);
    if (eye_len_sq <= 1e-10) {
        return 0.0;
    }
    let view_dir = to_eye * inverseSqrt(eye_len_sq);
    let horizontal = smoothstep(0.92, 0.96, abs(quad_n.y));
    let non_billboard = 1.0 - smoothstep(0.86, 0.94, abs(dot(quad_n, view_dir)));
    return horizontal * non_billboard;
}
