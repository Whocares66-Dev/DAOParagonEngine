// The game's frame effects (frame.rs, frame_draw.rs): its semantics' shaders, ported from lib-agent-2's reading of them
// (DAOLib dev/FRAME_EFFECTS.md, from vanilla's shaders.erf and patch002.erf through `fxc /dumpbin`: IlluminationMaskMult,
// TwoPassBlurBloom7 with HorizontalBlur7 and VerticalBlur7, BloomBlend, RadialBlur, FadeDistortion, TwoPassBlur with
// HorizontalBlur and VerticalBlur, HSLMatrixFade, HSLMatrix, LinearFade). In HDR, the frame and its named targets share the
// linear view format. The HSL matrix, LUT and authored fade colours are evaluated in sRGB.
// A pass's blend is its pipeline's.
//
// The values come in the order of the pass's row in SEMANTICS (frame_draw.rs).

import bevy_core_pipeline::fullscreen_vertex_shader::FullscreenVertexOutput;
import paragon::render::shaders::dao_common::{linear_to_srgb_extended, srgb_to_linear_extended};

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

// The display gamma shader imports these names.
fn linear_to_srgb(c: vec3<f32>) -> vec3<f32> {
    return linear_to_srgb_extended(c);
}

fn srgb_to_linear(c: vec3<f32>) -> vec3<f32> {
    return srgb_to_linear_extended(c);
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
// The HDR path receives the brightness offset in linear light. Keep this helper in sync with the compute mask.
@if(DAO_HDR_FRAME)
fn hdr_bloom_mask(c: vec4<f32>, brightness: f32, contrast: f32) -> vec4<f32> {
    let rgb = max(c.rgb, vec3<f32>(0.0));
    let energy = max(dot(rgb, LUMA), 0.6 * max(rgb.r, max(rgb.g, rgb.b)));
    let weight = max(energy + brightness, 0.0) * max(1.0 + contrast, 0.0);
    let mask_rgb = rgb * weight;
    return vec4<f32>(mask_rgb / (1.0 + 0.15 * mask_rgb), saturate(c.a * weight));
}

@fragment
fn bloom_mask(in: FullscreenVertexOutput) -> @location(0) vec4<f32> {
    let c = textureSample(source, point_sampler, in.uv);
    @if(DAO_HDR_FRAME)
    return hdr_bloom_mask(c, value(0u), value(1u));
    @if(!DAO_HDR_FRAME)
    let mask_rgb = c.rgb;
    @if(!DAO_HDR_FRAME)
    let mask = c * (dot(mask_rgb, LUMA) + value(0u)) * (1.0 + value(1u));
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
    @if(DAO_HDR_FRAME)
    return vec4<f32>(mask.rgb, mask.a * mask.a * value(0u));
    @if(!DAO_HDR_FRAME)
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
        let original_srgb = linear_to_srgb_extended(original);
        let blurred_srgb = linear_to_srgb_extended(blurred);
        return out(srgb_to_linear_extended(mix(original_srgb, hsl(blurred_srgb), t)));
    }
    @if(!DAO_HDR_FRAME)
    return out(original + t * (hsl(blurred) - original));
}

// White-preserving rotated AgX-style gamut inset and exact inverse outset (column-major).
// Below the highlight knee `AGX_OUTSET * AGX_INSET` is the exact identity; above the knee,
// channel compression rotates bright red through golden-yellow toward white (never salmon/pink),
// bright blue through ice-cyan toward white (never ACES purple), and green/neutral cleanly to white.
@if(DAO_HDR_FRAME)
const AGX_INSET: mat3x3<f32> = mat3x3<f32>(
    vec3<f32>(0.84000000, 0.07500000, 0.02200000),
    vec3<f32>(0.13500000, 0.84000000, 0.13800000),
    vec3<f32>(0.02500000, 0.08500000, 0.84000000),
);
@if(DAO_HDR_FRAME)
const AGX_OUTSET: mat3x3<f32> = mat3x3<f32>(
    vec3<f32>(1.20800146, -0.10642502, -0.01415402),
    vec3<f32>(-0.19141880, 1.22746542, -0.19664168),
    vec3<f32>(-0.01658267, -0.12104040, 1.21079571),
);

// Smooth rational highlight compression in linear light above `start`, matching identity below it.
@if(DAO_HDR_FRAME)
fn compress_highlight(v: vec3<f32>, start: f32) -> vec3<f32> {
    let d = 1.0 - start;
    let rolled = 1.0 - (d * d) / (max(v, vec3<f32>(start)) + d - start);
    return select(rolled, v, v <= vec3<f32>(start));
}

// Pure linear-light AgX highlight compression normalized by the pre-linearized area white point.
@if(DAO_HDR_FRAME)
fn tonemap_linear(linear: vec3<f32>, white_lin: vec3<f32>) -> vec3<f32> {
    const START: f32 = 0.50;
    let scale = max(white_lin, vec3<f32>(0.001));
    let c = max(linear, vec3<f32>(0.0)) / scale;
    let rolled = compress_highlight(AGX_INSET * c, START);
    return clamp(AGX_OUTSET * rolled, vec3<f32>(0.0), vec3<f32>(1.0)) * scale;
}

@if(DAO_HDR_FRAME)
fn lift_shadows(linear: vec3<f32>) -> vec3<f32> {
    let luma = dot(linear, LUMA);
    let stops = log2(max(luma, 1.0 / 4096.0));
    let amount = 1.0 - smoothstep(-4.0, -2.0, stops);
    return linear * exp2(0.5 * amount);
}

// HSLMatrix.psh (da_hsvmatrix), from elgara-agent's decompilation (DAOElgaraShaders,
// build/scratch/hlsl-work/hslmatrix.psh.fxo.hlsl): each channel a row of the colour matrix dotted with (r, g, b, 1), then
// looked up in the area's curve, a 256 by 1 texture sampled at v = 0.5, linear and clamped; its alpha unchanged.
// In HDR, linear tonemapping runs before the sRGB HSL/curve lookup, and the curve texture is uploaded as Rgba8UnormSrgb
// so hardware decodes the graded output straight back into linear light.
@fragment
fn grade(in: FullscreenVertexOutput) -> @location(0) vec4<f32> {
    let input = textureSample(source, linear_sampler, in.uv);
    @if(DAO_HDR_FRAME)
    let m = hsl(linear_to_srgb_extended(tonemap_linear(lift_shadows(input.rgb), values.v[5].xyz)));
    @if(!DAO_HDR_FRAME)
    let m = hsl(input.rgb);
    let curve = vec3<f32>(
        textureSampleLevel(extra, linear_sampler, vec2<f32>(m.r, 0.5), 0.0).r,
        textureSampleLevel(extra, linear_sampler, vec2<f32>(m.g, 0.5), 0.0).g,
        textureSampleLevel(extra, linear_sampler, vec2<f32>(m.b, 0.5), 0.0).b,
    );
    @if(DAO_HDR_FRAME)
    return vec4<f32>(curve, input.a);
    @if(!DAO_HDR_FRAME)
    return vec4<f32>(saturate(curve), input.a);
}

// LinearFade.psh (fDeltaT, fTimeToFade, vStartColour, vEndColour; its fxc listing): the start colour to the end, by the
// time over the fade, saturated.
@fragment
fn color_fade(in: FullscreenVertexOutput) -> @location(0) vec4<f32> {
    let t = saturate(value(0u) / value(1u));
    let from_colour = vec4<f32>(value(2u), value(3u), value(4u), value(5u));
    let to_colour = vec4<f32>(value(6u), value(7u), value(8u), value(9u));
    let colour = from_colour + t * (to_colour - from_colour);
    @if(DAO_HDR_FRAME)
    return vec4<f32>(srgb_to_linear_extended(colour.rgb), saturate(colour.a));
    @if(!DAO_HDR_FRAME)
    return colour;
}

// The same linear highlight roll-off for a view with no area grade.
@if(DAO_HDR_FRAME)
@fragment
fn highlight_shoulder(in: FullscreenVertexOutput) -> @location(0) vec4<f32> {
    let colour = textureLoad(source, vec2<i32>(in.position.xy), 0);
    return vec4<f32>(tonemap_linear(colour.rgb, vec3<f32>(1.0)), colour.a);
}
