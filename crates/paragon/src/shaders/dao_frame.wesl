// The game's frame effects before its grade (dao_grade.wesl): da_bloom and da_fade, ported from
// lib-agent-2's reading of their shaders (DAOLib dev/FRAME_EFFECTS.md, from vanilla's shaders.erf
// and patch002.erf through `fxc /dumpbin`: IlluminationMaskMult, TwoPassBlurBloom7 with
// HorizontalBlur7 and VerticalBlur7, BloomBlend, RadialBlur, FadeDistortion). In the game's gamma
// space: the frame comes in linear from its sRGB texture and goes out linear; the half-size
// targets (LightMask, Downsampled16, A8R8G8B8 in the game) hold gamma values as stored.
//
// The back buffer's alpha, which IlluminationMaskMult multiplies in, is taken as 1: in the game it
// is 1 almost everywhere (the clear's, the terrain's, the opaque materials' opacity of 1; under a
// blend 0.75 to 1), less only on cut-outs, SpeedTree leaves and hair (lib-agent-2, 2026-10-18).

import bevy_core_pipeline::fullscreen_vertex_shader::FullscreenVertexOutput;
import bevy_render::color_operations::{linear_to_srgb, srgb_to_linear};

struct GameFrameEffects {
    bloom: vec4<f32>, // Brightness, Contrast, GlowIntensity, 1 where da_bloom runs
    blur: vec4<f32>,  // HBlurWidth, VBlurWidth
    fade: vec4<f32>,  // BlurStrength, the application's time in seconds, 1 where da_fade runs
};

@group(0) @binding(0) var source: texture_2d<f32>;   // the frame (BBC) or a half-size target
@group(0) @binding(1) var extra: texture_2d<f32>;    // LightMask, fadesaturatemask or fadeeffectmask
@group(0) @binding(2) var point_sampler: sampler;
@group(0) @binding(3) var linear_sampler: sampler;
@group(0) @binding(4) var<uniform> effects: GameFrameEffects;

const LUMA: vec3<f32> = vec3<f32>(0.2125, 0.7154, 0.0721);
const TAU: f32 = 6.2831853;

fn frame_at(uv: vec2<f32>, s: sampler) -> vec3<f32> {
    return linear_to_srgb(textureSample(source, s, uv).rgb);
}

fn out(c: vec3<f32>) -> vec4<f32> {
    return vec4<f32>(srgb_to_linear(saturate(c)), 1.0);
}

// GenerateAppliedLightMask (IlluminationMaskMult): the frame scaled by its luma and the effect's
// brightness and contrast, point-sampled into the half-size LightMask; the 8-bit target clamps.
@fragment
fn bloom_mask(in: FullscreenVertexOutput) -> @location(0) vec4<f32> {
    let c = vec4<f32>(frame_at(in.uv, point_sampler), 1.0);
    return saturate(c * (dot(c.rgb, LUMA) + effects.bloom.x) * (1.0 + effects.bloom.y));
}

// TwoPassBlurBloom7: seven taps a BlurWidth of the full window apart, each a seventh; the centre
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

// HBlurBloom: LightMask into Downsampled16, along x by HBlurWidth over the window's width (twice
// the half-size target's).
@fragment
fn bloom_hblur(in: FullscreenVertexOutput) -> @location(0) vec4<f32> {
    let width = f32(textureDimensions(source).x) * 2.0;
    return blur7(in.uv, vec2<f32>(effects.blur.x / width, 0.0));
}

// VBlurBloom: Downsampled16 back into LightMask, along y by VBlurWidth over the window's height.
@fragment
fn bloom_vblur(in: FullscreenVertexOutput) -> @location(0) vec4<f32> {
    let height = f32(textureDimensions(source).y) * 2.0;
    return blur7(in.uv, vec2<f32>(0.0, effects.blur.y / height));
}

// FinalComp (BloomBlend, SRCALPHA and ONE): the blurred mask added to the frame, by its alpha
// times GlowIntensity, sampled linearly up from the half-size target.
@fragment
fn bloom_comp(in: FullscreenVertexOutput) -> @location(0) vec4<f32> {
    let mask = textureSample(extra, linear_sampler, in.uv);
    return out(frame_at(in.uv, point_sampler) + mask.rgb * (mask.a * effects.bloom.z));
}

// RadialBlur: seven taps stepping toward the centre (outward for a negative strength), then lerped
// from grey to the blur by fadesaturatemask's alpha, which falls toward the edges. radialblur.vsh
// normalises uv - 0.5 at the full-screen quad's corners, (+-0.707, +-0.707), and the rasteriser
// interpolates it: the step is (uv - 0.5) x sqrt(2) x BlurStrength pixels, none at the centre and
// the most in the corners (DAOElgaraShaders, build/scratch/materials/listings/radialblur.vsh.asm;
// not a direction normalised per pixel).
@fragment
fn fade_radial(in: FullscreenVertexOutput) -> @location(0) vec4<f32> {
    let size = vec2<f32>(textureDimensions(source));
    let n = (in.uv - 0.5) * 1.4142136;
    let step = n * effects.fade.x / size;
    let weights = array<f32, 7>(0.30, 0.25, 0.15, 0.12, 0.08, 0.06, 0.04);
    var blur = vec3<f32>(0.0);
    for (var k = 0; k < 7; k++) {
        blur += frame_at(in.uv - f32(k) * step, linear_sampler) * weights[k];
    }
    let grey = vec3<f32>(dot(blur, vec3<f32>(0.30, 0.59, 0.11)));
    let keep = textureSample(extra, linear_sampler, in.uv).a;
    return out(mix(grey, blur, keep));
}

// FadeDistortion: an edge ripple (fadeeffectmask's alpha falling to 0 at the corners) scrolling
// with the application's time, half of it over the undistorted frame.
@fragment
fn fade_distort(in: FullscreenVertexOutput) -> @location(0) vec4<f32> {
    let t = effects.fade.y;
    let m = textureSample(extra, linear_sampler, in.uv).a;
    let vy = fract(in.uv.y + 0.042 * t);
    let vx = fract(in.uv.x + 0.048 * t);
    let dx = (0.003 * cos(TAU * vy) + 0.002 * sin(TAU * 40.0 * vy)) * (1.0 - m);
    let dy = (0.003 * sin(TAU * vx) + 0.002 * cos(TAU * 32.0 * vx)) * (1.0 - m);
    let rippled = frame_at(in.uv + vec2<f32>(dx, dy), linear_sampler);
    return out(0.5 * rippled + 0.5 * frame_at(in.uv, linear_sampler));
}
