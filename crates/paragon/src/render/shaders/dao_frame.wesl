// The game's frame effects (frame.rs, frame_draw.rs): its semantics' shaders, ported from lib-agent-2's reading of them
// (DAOLib dev/FRAME_EFFECTS.md, from vanilla's shaders.erf and patch002.erf through `fxc /dumpbin`: IlluminationMaskMult,
// TwoPassBlurBloom7 with HorizontalBlur7 and VerticalBlur7, BloomBlend, RadialBlur, FadeDistortion, TwoPassBlur with
// HorizontalBlur and VerticalBlur, HSLMatrixFade, HSLMatrix, LinearFade). The frame and its named targets share the
// camera's color space. Vanilla mode operates on stored gamma values. HDR mode carries highlights to tone mapping.
// A pass's blend is its pipeline's.
//
// The values come in the order of the pass's row in SEMANTICS (frame_draw.rs).

import bevy_core_pipeline::fullscreen_vertex_shader::FullscreenVertexOutput;

struct PassValues {
    v: array<vec4<f32>, 6>,
};

@group(0) @binding(0) var source: texture_2d<f32>;   // Decal0, Input
@group(0) @binding(1) var extra: texture_2d<f32>;    // a mask, the curve, the original
@group(0) @binding(2) var point_sampler: sampler;
@group(0) @binding(3) var linear_sampler: sampler;
@group(0) @binding(4) var<uniform> values: PassValues;

const LUMA: vec3<f32> = vec3<f32>(0.2125, 0.7154, 0.0721);
const BLUR_WEIGHTS: array<f32, 7> = array<f32, 7>(0.05, 0.10, 0.20, 0.30, 0.20, 0.10, 0.05);
const TAU: f32 = 6.2831853;

// IEC 61966-2-1. The power branch uses a nonnegative base even when select takes the linear branch.
fn linear_to_srgb(c: vec3<f32>) -> vec3<f32> {
    let encoded = 1.055 * pow(max(c, vec3<f32>(0.0)), vec3<f32>(1.0 / 2.4)) - 0.055;
    return select(encoded, 12.92 * c, c <= vec3<f32>(0.0031308));
}

fn srgb_to_linear(c: vec3<f32>) -> vec3<f32> {
    let decoded = pow(max((c + 0.055) / 1.055, vec3<f32>(0.0)), vec3<f32>(2.4));
    return select(decoded, c / 12.92, c <= vec3<f32>(0.04045));
}

fn value(i: u32) -> f32 {
    return values.v[i / 4u][i % 4u];
}

fn frame_at(uv: vec2<f32>, s: sampler) -> vec3<f32> {
    return textureSample(source, s, uv).rgb;
}

fn out(c: vec3<f32>) -> vec4<f32> {
    @if(DAO_HDR_FRAME)
    return vec4<f32>(c, 1.0);
    @if(!DAO_HDR_FRAME)
    return vec4<f32>(saturate(c), 1.0);
}

// GenerateAppliedLightMask (IlluminationMaskMult; fBrightness, fContrast): the frame scaled by its luma and the effect's
// brightness and contrast, point-sampled into the half-size LightMask; the 8-bit target clamps. The whole texel is
// scaled, alpha with it (`mul r0, r0, r1.x`, illuminationmaskmult.psh's listing): the back buffer's alpha (below 1 on
// cut-outs, SpeedTree leaves, hair and under a blend; DAOLib dev/FRAME_EFFECTS.md, "The back buffer's alpha in vanilla")
// picks the blur's centre tap and weighs FinalComp's SRCALPHA blend, so it thins the glow there.
@fragment
fn bloom_mask(in: FullscreenVertexOutput) -> @location(0) vec4<f32> {
    let c = textureSample(source, point_sampler, in.uv);
    @if(DAO_HDR_FRAME)
    let mask_rgb = linear_to_srgb(max(c.rgb, vec3<f32>(0.0)));
    @if(!DAO_HDR_FRAME)
    let mask_rgb = c.rgb;
    let mask = c * (dot(mask_rgb, LUMA) + value(0u)) * (1.0 + value(1u));
    @if(DAO_HDR_FRAME)
    return vec4<f32>(max(mask.rgb, vec3<f32>(0.0)), saturate(mask.a));
    @if(!DAO_HDR_FRAME)
    return saturate(mask);
}

// TwoPassBlurBloom7: seven taps a fBlurWidth over the window apart, each a seventh; the centre
// kept whole where its alpha is at least the average's.
fn blur7(uv: vec2<f32>, step: vec2<f32>) -> vec4<f32> {
    var sum = vec4<f32>(0.0);
    for (var k = -3; k <= 3; k++) {
        sum += textureSample(source, point_sampler, uv + f32(k) * step);
    }
    let average = sum / 7.0;
    let centre = textureSample(source, point_sampler, uv);
    return select(average, centre, centre.a >= average.a);
}

// HBlurBloom (fBlurWidth, fWindowWidth): LightMask into Downsampled16, along x.
@fragment
fn bloom_hblur(in: FullscreenVertexOutput) -> @location(0) vec4<f32> {
    return blur7(in.uv, vec2<f32>(value(0u) / value(1u), 0.0));
}

// VBlurBloom (fBlurWidth, fWindowHeight): Downsampled16 back into LightMask, along y.
@fragment
fn bloom_vblur(in: FullscreenVertexOutput) -> @location(0) vec4<f32> {
    return blur7(in.uv, vec2<f32>(0.0, value(0u) / value(1u)));
}

// FinalComp (BloomBlend, fGlowIntensity; SRCALPHA, ONE): the blurred mask with its alpha times GlowIntensity, sampled
// linearly up from the half-size target.
@fragment
fn bloom_comp(in: FullscreenVertexOutput) -> @location(0) vec4<f32> {
    let mask = textureSample(source, linear_sampler, in.uv);
    return vec4<f32>(mask.rgb, mask.a * value(0u));
}

// RadialBlur (fBlurSize, fWindowWidth, fWindowHeight): seven taps stepping toward the centre (outward for a negative
// strength), then lerped from grey to the blur by fadesaturatemask's alpha, which falls toward the edges. radialblur.vsh
// normalises uv - 0.5 at the full-screen quad's corners, (+-0.707, +-0.707), and the rasteriser
// interpolates it: the step is (uv - 0.5) x sqrt(2) x BlurStrength pixels, none at the centre and
// the most in the corners (DAOElgaraShaders, build/scratch/materials/listings/radialblur.vsh.asm;
// not a direction normalised per pixel).
@fragment
fn fade_radial(in: FullscreenVertexOutput) -> @location(0) vec4<f32> {
    let size = vec2<f32>(value(1u), value(2u));
    let n = (in.uv - 0.5) * 1.4142136;
    let step = n * value(0u) / size;
    let weights = array<f32, 7>(0.30, 0.25, 0.15, 0.12, 0.08, 0.06, 0.04);
    var blur = vec3<f32>(0.0);
    for (var k = 0; k < 7; k++) {
        blur += frame_at(in.uv - f32(k) * step, linear_sampler) * weights[k];
    }
    let grey = vec3<f32>(dot(blur, vec3<f32>(0.30, 0.59, 0.11)));
    let keep = textureSample(extra, linear_sampler, in.uv).a;
    return out(mix(grey, blur, keep));
}

// FadeDistortion (ApplicationTime): an edge ripple (fadeeffectmask's alpha falling to 0 at the corners) scrolling
// with the application's time, half of it over the undistorted frame.
@fragment
fn fade_distort(in: FullscreenVertexOutput) -> @location(0) vec4<f32> {
    let t = value(0u);
    let m = textureSample(extra, linear_sampler, in.uv).a;
    let vy = fract(in.uv.y + 0.042 * t);
    let vx = fract(in.uv.x + 0.048 * t);
    let dx = (0.003 * cos(TAU * vy) + 0.002 * sin(TAU * 40.0 * vy)) * (1.0 - m);
    let dy = (0.003 * sin(TAU * vx) + 0.002 * cos(TAU * 32.0 * vx)) * (1.0 - m);
    let rippled = frame_at(in.uv + vec2<f32>(dx, dy), linear_sampler);
    return out(0.5 * rippled + 0.5 * frame_at(in.uv, linear_sampler));
}

// da_blurdesaturate, from the game's own listings (DAOElgaraShaders, build/scratch/materials/listings: horizontalblur.vsh.asm,
// verticalblur.vsh.asm, twopassblur.psh.asm, hslmatrixfade.psh.asm and hslmatrix.vsh.asm, the vanilla compiles). The vertex
// shaders put seven taps at the pixel -3 to +3 texels, a texel being fBlurWidth over the window's width (or height); the
// pixel shader weighs them 0.05, 0.10, 0.20, 0.30, 0.20, 0.10, 0.05 (alpha 1).
fn blur_tapped(uv: vec2<f32>, step: vec2<f32>) -> vec4<f32> {
    var sum = vec3<f32>(0.0);
    for (var k = 0; k < 7; k++) {
        sum += frame_at(uv + f32(k - 3) * step, linear_sampler) * BLUR_WEIGHTS[k];
    }
    return vec4<f32>(sum, 1.0);
}

// HBlur (fBlurWidth, fWindowWidth).
@fragment
fn book_hblur(in: FullscreenVertexOutput) -> @location(0) vec4<f32> {
    return blur_tapped(in.uv, vec2<f32>(value(0u) / value(1u), 0.0));
}

// VBlur (fBlurWidth, fWindowHeight).
@fragment
fn book_vblur(in: FullscreenVertexOutput) -> @location(0) vec4<f32> {
    return blur_tapped(in.uv, vec2<f32>(0.0, value(0u) / value(1u)));
}

// HSLMatrix.vsh's rows, offset in w (slots 8 to 19), times a colour.
fn hsl(c: vec3<f32>) -> vec3<f32> {
    let colour = vec4<f32>(c, 1.0);
    return vec3<f32>(dot(colour, values.v[2]), dot(colour, values.v[3]), dot(colour, values.v[4]));
}

// HSLMatrixFade (fDeltaT, fTimeToFade, fFadeDirection, fStartFadeOut in slots 4 to 7): the original lerped to the matrix
// over the blur, by a fade 0.25 s in and 1 s out: the 1 - saturate(time - start) term has only TimeToFade x direction over
// TimeToFade (dev/FRAME_EFFECTS.md).
@fragment
fn book_comp(in: FullscreenVertexOutput) -> @location(0) vec4<f32> {
    let time = value(4u);
    let fade = value(5u);
    let direction = value(6u);
    let x = (1.0 - saturate(time - value(7u))) * fade * direction + time * (1.0 - direction);
    let t = saturate(x / fade);
    let original = textureSample(extra, point_sampler, in.uv).rgb;
    let blurred = textureSample(source, linear_sampler, in.uv).rgb;
    @if(DAO_HDR_FRAME) {
        let base = saturate(blurred);
        let headroom = max(blurred - 1.0, vec3<f32>(0.0));
        let graded = srgb_to_linear(saturate(hsl(linear_to_srgb(base)))) + headroom;
        return out(original + t * (graded - original));
    }
    @if(!DAO_HDR_FRAME)
    return out(original + t * (hsl(blurred) - original));
}

// HSLMatrix.psh (da_hsvmatrix), from elgara-agent's decompilation (DAOElgaraShaders,
// build/scratch/hlsl-work/hslmatrix.psh.fxo.hlsl): each channel a row of the colour matrix dotted with (r, g, b, 1), then
// looked up in the area's curve, a 256 by 1 texture sampled at v = 0.5, linear and clamped; its alpha unchanged.
@fragment
fn grade(in: FullscreenVertexOutput) -> @location(0) vec4<f32> {
    let input = textureSample(source, linear_sampler, in.uv);
    @if(DAO_HDR_FRAME)
    let base = saturate(input.rgb);
    @if(DAO_HDR_FRAME)
    let m = saturate(hsl(linear_to_srgb(base)));
    @if(!DAO_HDR_FRAME)
    let m = hsl(input.rgb);
    let curve_srgb = vec3<f32>(
        textureSampleLevel(extra, linear_sampler, vec2<f32>(m.r, 0.5), 0.0).r,
        textureSampleLevel(extra, linear_sampler, vec2<f32>(m.g, 0.5), 0.0).g,
        textureSampleLevel(extra, linear_sampler, vec2<f32>(m.b, 0.5), 0.0).b,
    );
    @if(DAO_HDR_FRAME) {
        // Tint the excess by the curve's whitepoint, measured in linear light.
        let headroom = max(input.rgb - 1.0, vec3<f32>(0.0));
        let whitepoint = srgb_to_linear(textureSampleLevel(extra, linear_sampler, vec2<f32>(1.0, 0.5), 0.0).rgb);
        return vec4<f32>(srgb_to_linear(curve_srgb) + headroom * whitepoint, input.a);
    }
    @if(!DAO_HDR_FRAME)
    return vec4<f32>(saturate(curve_srgb), input.a);
}

// LinearFade.psh (fDeltaT, fTimeToFade, vStartColour, vEndColour; its fxc listing): the start colour to the end, by the
// time over the fade, saturated.
@fragment
fn color_fade(in: FullscreenVertexOutput) -> @location(0) vec4<f32> {
    let t = saturate(value(0u) / value(1u));
    let from_colour = vec4<f32>(value(2u), value(3u), value(4u), value(5u));
    let to_colour = vec4<f32>(value(6u), value(7u), value(8u), value(9u));
    @if(DAO_HDR_FRAME) {
        let from_linear = vec4<f32>(srgb_to_linear(from_colour.rgb), from_colour.a);
        let to_linear = vec4<f32>(srgb_to_linear(to_colour.rgb), to_colour.a);
        return from_linear + t * (to_linear - from_linear);
    }
    @if(!DAO_HDR_FRAME)
    return from_colour + t * (to_colour - from_colour);
}
