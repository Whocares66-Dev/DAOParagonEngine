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
fn probe_irradiance(m: array<vec4<f32>, 12>, n: vec4<f32>) -> vec3<f32> {
    let red = n.x * m[0] + n.y * m[1] + n.z * m[2] + m[3];
    let green = n.x * m[4] + n.y * m[5] + n.z * m[6] + m[7];
    let blue = n.x * m[8] + n.y * m[9] + n.z * m[10] + m[11];
    return vec3<f32>(dot(red, n), dot(green, n), dot(blue, n));
}

// IEC 61966-2-1 transfer, with the same power law above display white.
fn linear_to_srgb_extended(c: vec3<f32>) -> vec3<f32> {
    let encoded = 1.055 * pow(max(c, vec3<f32>(0.0)), vec3<f32>(1.0 / 2.4)) - 0.055;
    return select(encoded, 12.92 * c, c <= vec3<f32>(0.0031308));
}

fn srgb_to_linear_extended(c: vec3<f32>) -> vec3<f32> {
    let decoded = pow(max((c + 0.055) / 1.055, vec3<f32>(0.0)), vec3<f32>(2.4));
    return select(decoded, c / 12.92, c <= vec3<f32>(0.04045));
}

// The game blends fog in sRGB. The transfer keeps values above white through the blend.
fn mix_hdr_fog(colour: vec3<f32>, fog: vec3<f32>, kept: f32) -> vec3<f32> {
    let fog_t = 1.0 - kept;
    return srgb_to_linear_extended(mix(linear_to_srgb_extended(colour), linear_to_srgb_extended(fog), fog_t));
}

fn apply_fog(colour: vec3<f32>, to_eye: vec3<f32>, fog_colour: vec4<f32>, fog_params: vec4<f32>) -> vec3<f32> {
    if (fog_params.y > 0.0) {
        let d2 = dot(to_eye, to_eye);
        let kept = max(min(exp(-d2 * fog_colour.w), 1.0), fog_params.x);
        @if(DAO_HDR_FRAME)
        return mix_hdr_fog(colour, fog_colour.rgb, kept);
        @if(!DAO_HDR_FRAME)
        return fog_colour.rgb + kept * (colour - fog_colour.rgb);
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
    @if(DAO_HDR_FRAME)
    return max(colour, vec3<f32>(0.0));
    @if(!DAO_HDR_FRAME)
    return saturate(colour);
}

fn tint_divide(colour: vec3<f32>, tint: vec4<f32>) -> vec3<f32> {
    let divisor = vec3<f32>(1.0) - tint.rgb;
    @if(DAO_HDR_FRAME)
    let safe_divisor = select(divisor, vec3<f32>(0.0001), abs(divisor) < vec3<f32>(0.0001));
    @if(DAO_HDR_FRAME)
    return frame_colour(colour / safe_divisor) * (1.0 - tint.a);
    @if(!DAO_HDR_FRAME)
    return saturate(colour / divisor) * (1.0 - tint.a);
}

// Bevy world axes to the original game's axes.
fn game_axes(v: vec3<f32>) -> vec3<f32> {
    return vec3<f32>(v.x, -v.z, v.y);
}
