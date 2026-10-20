// da_dof, the game's depth of field (layer 5, before da_bloom), ported from the game's own listings (DAOElgaraShaders,
// build/scratch/materials/listings: cocdownsample.vsh.asm and cocdownsample.psh.asm, twopassblurcochorizontl.psh.asm and
// twopassblurcocvertical.psh.asm with horizontalblur.vsh.asm and verticalblur.vsh.asm, smallblur.vsh.asm and
// smallblur.psh.asm, composedof.vsh.asm and composedof.psh.asm; the passes, targets and their parameters are
// da_dof.ffx.xml's, the states ComposeDoF, DownsampledCoC, GaussianBlurCoC and SmallBlur: every sample a point sample).
// In the game's gamma space, as the frame is (dao_frame.wesl).
//
// The game's scene shaders write the distance from the camera into a second target (oC1: saturate(view depth over
// g_fFocalPlane), packed into three bytes); the effect decodes it back to `depth x g_fFocalPlane`, a metre. Paragon
// has the view depth in the main pass's depth buffer, so the metre is read from it (reverse-Z with an infinite far
// plane: depth = near / z) and the packing is skipped. Where nothing was drawn the distance is the focal plane, as the
// sky's own oC1 is (sky.psh: c20 decodes to 1).
//
// The stages, all but the last at half size: CreateDownsampledCoC (four taps of the frame averaged, the near circle of
// confusion of the four distances beside them in alpha), the circle blurred along x and along y (the colour with it;
// the alpha pushed to 2 max(blur, original) - original), a small blur, and ComposeOnScreenDoF: the frame blended toward
// the blurred colour by the larger of that circle and the far one, SRCALPHA and INVSRCALPHA.

import bevy_core_pipeline::fullscreen_vertex_shader::FullscreenVertexOutput;

struct GameFrameEffects {
    bloom: vec4<f32>,
    blur: vec4<f32>,
    fade: vec4<f32>,
    book: vec4<f32>,
    book_rows: array<vec4<f32>, 3>,
    dof_a: vec4<f32>, // FocusDistance, FocalRadius, NearFade, FarFade
    dof_b: vec4<f32>, // WeightBlur, ArtifactBlur, MaxBlur, RenderBlurRadius
    dof_c: vec4<f32>, // 1 where da_dof runs, the camera's near plane, g_fFocalPlane
    debug: vec4<f32>,
};

@group(0) @binding(0) var first: texture_2d<f32>;    // the frame, or the stage's input
@group(0) @binding(1) var second: texture_2d<f32>;   // the downsampled circle (the vertical blur), the blurred circle (the composition)
@group(0) @binding(2) var depth: texture_depth_multisampled_2d;
@group(0) @binding(3) var point_sampler: sampler;
@group(0) @binding(4) var<uniform> effects: GameFrameEffects;

const WEIGHTS: array<f32, 7> = array<f32, 7>(0.05, 0.10, 0.20, 0.30, 0.20, 0.10, 0.05);

// The scene's distance at a place of the frame, in metres, at most the focal plane.
fn distance_at(uv: vec2<f32>) -> f32 {
    let size = vec2<i32>(textureDimensions(depth));
    let at = clamp(vec2<i32>(floor(uv * vec2<f32>(size))), vec2<i32>(0), size - 1);
    let d = textureLoad(depth, at, 0);
    if d <= 0.0 {
        return effects.dof_c.z;
    }
    return min(effects.dof_c.y / d, effects.dof_c.z);
}

// CoCDownsample: four taps (-1,-1), (1,-1), (-1,-0.5) and (1,-0.5) full-size texels from the pixel, the colours averaged
// and the near circle (the distance short of FocusDistance - FocalRadius over NearFade, at least 0.001) the greatest of
// the four.
@fragment
fn dof_downsample(in: FullscreenVertexOutput) -> @location(0) vec4<f32> {
    let texel = 1.0 / vec2<f32>(textureDimensions(depth));
    let taps = array<vec2<f32>, 4>(vec2<f32>(-1.0, -1.0), vec2<f32>(1.0, -1.0), vec2<f32>(-1.0, -0.5), vec2<f32>(1.0, -0.5));
    let near = effects.dof_a.x - effects.dof_a.y;
    let scale = 1.0 / max(effects.dof_a.z, 0.001);
    var colour = vec3<f32>(0.0);
    var coc = 0.0;
    for (var k = 0; k < 4; k++) {
        let at = in.uv + taps[k] * texel;
        colour += textureSample(first, point_sampler, at).rgb;
        coc = max(coc, saturate((near - distance_at(at)) * scale));
    }
    return vec4<f32>(colour * 0.25, coc);
}

// The nearer circle after a blur: 2 max(blurred, original) - original.
fn near_coc(blurred: vec4<f32>, original: vec4<f32>) -> vec4<f32> {
    return vec4<f32>(blurred.rgb, 2.0 * max(blurred.a, original.a) - original.a);
}

// HBlurCoC: seven taps a WeightBlur of the half-size target's texel apart along x, from the downsampled circle.
@fragment
fn dof_hblur(in: FullscreenVertexOutput) -> @location(0) vec4<f32> {
    let step = vec2<f32>(effects.dof_b.x / f32(textureDimensions(first).x), 0.0);
    var sum = vec4<f32>(0.0);
    for (var k = 0; k < 7; k++) {
        sum += textureSample(first, point_sampler, in.uv + f32(k - 3) * step) * WEIGHTS[k];
    }
    return near_coc(sum, textureSample(first, point_sampler, in.uv));
}

// VBlurCoC: the same along y over the horizontal blur; the original is still the downsampled circle (second).
@fragment
fn dof_vblur(in: FullscreenVertexOutput) -> @location(0) vec4<f32> {
    let step = vec2<f32>(0.0, effects.dof_b.x / f32(textureDimensions(first).y));
    var sum = vec4<f32>(0.0);
    for (var k = 0; k < 7; k++) {
        sum += textureSample(first, point_sampler, in.uv + f32(k - 3) * step) * WEIGHTS[k];
    }
    return near_coc(sum, textureSample(second, point_sampler, in.uv));
}

// SmallBlur: the four corners half an ArtifactBlur of a texel from the pixel, averaged.
@fragment
fn dof_small(in: FullscreenVertexOutput) -> @location(0) vec4<f32> {
    let half_step = 0.5 * effects.dof_b.y / vec2<f32>(textureDimensions(first));
    var sum = vec4<f32>(0.0);
    for (var k = 0; k < 4; k++) {
        let corner = vec2<f32>(select(-1.0, 1.0, (k & 1) == 1), select(-1.0, 1.0, (k & 2) == 2));
        sum += textureSample(first, point_sampler, in.uv + corner * half_step);
    }
    return sum * 0.25;
}

// ComposeDoF: the far circle (the distance beyond FocusDistance + FocalRadius over FarFade, at least 0.001), the greater
// of it and the blurred near one, times MaxBlur, the blend from the frame to the blurred colour. The alpha of the
// frame's blend is a^2 + a_d (1 - a) (the state blends alpha as colour: FRAME_EFFECTS.md), a_d taken as 1.
// RenderBlurRadius 1 shows the circle as grey instead.
@fragment
fn dof_compose(in: FullscreenVertexOutput) -> @location(0) vec4<f32> {
    let frame = textureSample(first, point_sampler, in.uv);
    let blurred = textureSample(second, point_sampler, in.uv);
    let far = saturate((distance_at(in.uv) - (effects.dof_a.x + effects.dof_a.y)) / max(effects.dof_a.w, 0.001));
    let a = saturate(max(blurred.a, far) * effects.dof_b.z);
    if effects.dof_b.w == 1.0 {
        return vec4<f32>(a, a, a, 1.0);
    }
    return vec4<f32>(mix(frame.rgb, blurred.rgb, a), a * a + (1.0 - a));
}
