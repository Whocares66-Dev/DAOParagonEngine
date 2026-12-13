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

fn half_lambert_squared(n_dot_l: f32) -> f32 {
    let h = n_dot_l * 0.5 + 0.5;
    return saturate(h * h);
}

// n^T M n, with the rows of the red, green and blue matrices in that order.
// The final row is added directly, matching the original homogeneous normal (n.w == 1).
// Evaluates the baked root-irradiance quadratic form and decodes once into working linear HDR.
fn probe_irradiance(m: array<vec4<f32>, 12>, n: vec4<f32>) -> vec3<f32> {
    let red = n.x * m[0] + n.y * m[1] + n.z * m[2] + m[3];
    let green = n.x * m[4] + n.y * m[5] + n.z * m[6] + m[7];
    let blue = n.x * m[8] + n.y * m[9] + n.z * m[10] + m[11];
    return authored_to_linear_signed(vec3<f32>(dot(red, n), dot(green, n), dot(blue, n)));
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

// Converts a hardware *Srgb-sampled RGB value (IEC 61966-2-1 linear) into pure γ=2.2 working linear.
fn iec_to_working_linear(c: vec3<f32>) -> vec3<f32> {
    return srgb_to_linear_extended(iec_linear_to_srgb(c));
}

// Signed root-irradiance <-> working-linear (γ=2.2) transfers.
// DAO's lightmapper and lighting rigs author lights, ambient, and SH probes as additive
// root-irradiance amplitudes e = E^(1/2.2) (the domain baked into lightmaps before decoding).
// Reconstructing composite incident irradiance E = decode(sum e_i) before linear HDR BRDF shading
// gives multi-light figures and props radiometric parity with baked lightmaps while keeping
// surface reflectance, specular, emissive, bloom, and AgX tonemapping in linear HDR.
fn linear_to_authored_signed(c: vec3<f32>) -> vec3<f32> {
    let mag = pow(max(abs(c), vec3<f32>(0.0)), vec3<f32>(INV_WORKING_GAMMA));
    return select(sign(c) * mag, vec3<f32>(0.0), c == vec3<f32>(0.0));
}

fn authored_to_linear_signed(c: vec3<f32>) -> vec3<f32> {
    let mag = pow(max(abs(c), vec3<f32>(0.0)), vec3<f32>(WORKING_GAMMA));
    return select(sign(c) * mag, vec3<f32>(0.0), c == vec3<f32>(0.0));
}

@if(ENHANCED_RELIEF)
fn authored_relief(relief: f32) -> f32 {
    return pow(max(relief, 0.0), INV_WORKING_GAMMA);
}
@else
fn authored_relief(relief: f32) -> f32 {
    return 1.0;
}

// The game blends fog in sRGB. The transfer keeps values above white through the blend.
fn mix_hdr_fog(colour: vec3<f32>, fog: vec3<f32>, kept: f32) -> vec3<f32> {
    let fog_t = 1.0 - kept;
    return srgb_to_linear_extended(mix(linear_to_srgb_extended(colour), linear_to_srgb_extended(fog), fog_t));
}

// A scene's fog, a row of the shared buffer the level's families bind (render/material/scene_fog.rs): mml_vFogParams,
// the colour with the intensity squared in w, then x one less the cap and y 1 where the scene has fog,
// plus outdoor sun direction (Bevy world space, toward sun, w > 0 when active) and linear sun colour for
// distance fog aerial in-scattering.
struct SceneFog {
    colour: vec4<f32>,
    params: vec4<f32>,
    sun_dir: vec4<f32>,
    sun_colour: vec4<f32>,
};

@if(ENHANCED_RELIEF)
fn fog_inscatter_colour(fog: SceneFog, to_eye: vec3<f32>, d2: f32, kept: f32) -> vec3<f32> {
    if (fog.sun_dir.w <= 0.0) {
        return fog.colour.rgb;
    }
    let view_dir = -to_eye * inverseSqrt(max(d2, 1e-6));
    let sun_cos = saturate(dot(view_dir, fog.sun_dir.xyz));
    let scatter = pow(sun_cos, 6.0) * fog.sun_dir.w * (1.0 - kept);
    let sun_tint = fog.sun_colour.rgb / (vec3<f32>(1.0) + fog.sun_colour.rgb * 0.5);
    return fog.colour.rgb + sun_tint * (scatter * 0.40);
}
@else
fn fog_inscatter_colour(fog: SceneFog, to_eye: vec3<f32>, d2: f32, kept: f32) -> vec3<f32> {
    return fog.colour.rgb;
}

fn apply_scene_fog(colour: vec3<f32>, to_eye: vec3<f32>, fog: SceneFog) -> vec3<f32> {
    if (fog.params.y > 0.0) {
        let d2 = dot(to_eye, to_eye);
        let kept = max(min(exp(-d2 * fog.colour.w), 1.0), fog.params.x);
        let fog_rgb = fog_inscatter_colour(fog, to_eye, d2, kept);
        return mix_hdr_fog(colour, fog_rgb, kept);
    }
    return colour;
}

fn apply_fog(colour: vec3<f32>, to_eye: vec3<f32>, fog_colour: vec4<f32>, fog_params: vec4<f32>) -> vec3<f32> {
    if (fog_params.y > 0.0) {
        let d2 = dot(to_eye, to_eye);
        let kept = max(min(exp(-d2 * fog_colour.w), 1.0), fog_params.x);
        return mix_hdr_fog(colour, fog_colour.rgb, kept);
    }
    return colour;
}

// Cosine squared over the reach, with the same near-light distance floor as DX9.
fn lamp_falloff(to_light: vec3<f32>, reach: f32) -> f32 {
    let d = max(length(to_light), 0.001);
    let fall = cos(saturate(d / reach) * PI * 0.5);
    return fall * fall;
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

fn frame_colour(colour: vec3<f32>) -> vec3<f32> {
    return max(colour, vec3<f32>(0.0));
}

fn tint_divide(colour: vec3<f32>, tint: vec4<f32>) -> vec3<f32> {
    // `tint` is authored sRGB (`mml_vTintColor` / `SetGlow` / room darkness). In DX9 gamma space,
    // `out = colour / (1 - tint.rgb) * (1 - tint.a)`; decode both factors into pure γ=2.2 working
    // linear so hover glows, authored tints, and room fades match vanilla identically.
    let divisor_srgb = vec3<f32>(1.0) - tint.rgb;
    let safe_srgb = select(divisor_srgb, vec3<f32>(0.0001), abs(divisor_srgb) < vec3<f32>(0.0001));
    let safe_divisor = authored_to_linear_signed(safe_srgb);
    let kept_alpha = srgb_to_linear_extended(vec3<f32>(1.0 - tint.a)).x;
    return frame_colour(colour / safe_divisor) * kept_alpha;
}

// Bevy world axes to the original game's axes.
fn game_axes(v: vec3<f32>) -> vec3<f32> {
    return vec3<f32>(v.x, -v.z, v.y);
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
