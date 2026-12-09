// da_dof, the game's depth of field, ported from the game's own listings (DAOElgaraShaders,
// build/scratch/materials/listings: cocdownsample.vsh.asm and cocdownsample.psh.asm, twopassblurcochorizontl.psh.asm and
// twopassblurcocvertical.psh.asm with horizontalblur.vsh.asm and verticalblur.vsh.asm, smallblur.vsh.asm and
// smallblur.psh.asm, composedof.vsh.asm and composedof.psh.asm; the passes, targets and their parameters are
// da_dof.ffx.xml's, the states ComposeDoF, DownsampledCoC, GaussianBlurCoC and SmallBlur: every sample a point sample).
// Colour follows the frame's compositing space (dao_frame.wesl).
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

struct PassValues {
    v: array<vec4<f32>, 6>,
};

@group(0) @binding(0) var first: texture_2d<f32>;    // the frame, or the stage's input
@group(0) @binding(1) var second: texture_2d<f32>;   // the downsampled circle (the vertical blur), the blurred circle (the composition)
@if(DAO_DOF_MSAA)
@group(0) @binding(2) var depth: texture_depth_multisampled_2d;
@if(!DAO_DOF_MSAA)
@group(0) @binding(2) var depth: texture_depth_2d;
@group(0) @binding(3) var point_sampler: sampler;
@group(0) @binding(4) var<uniform> values: PassValues;

const WEIGHTS: array<f32, 7> = array<f32, 7>(0.05, 0.10, 0.20, 0.30, 0.20, 0.10, 0.05);

fn value(i: u32) -> f32 {
    return values.v[i / 4u][i % 4u];
}

// The scene's distance at a place of the frame, in metres, at most the focal plane.
fn distance_at(uv: vec2<f32>, near: f32, focal_plane: f32) -> f32 {
    let size = vec2<i32>(textureDimensions(depth));
    let at = clamp(vec2<i32>(floor(uv * vec2<f32>(size))), vec2<i32>(0), size - 1);
    let d = textureLoad(depth, at, 0);
    if d <= 0.0 {
        return focal_plane;
    }
    return min(near / d, focal_plane);
}

// CreateDownsampledCoC (fNearFade, fFocusDistance, fFocalRadius, fFocalPlane, the camera's near). CoCDownsample: four taps (-1,-1), (1,-1), (-1,-0.5) and (1,-0.5) full-size texels from the pixel, the colours averaged
// and the near circle (the distance short of FocusDistance - FocalRadius over NearFade, at least 0.001) the greatest of
// the four.
@fragment
fn dof_downsample(in: FullscreenVertexOutput) -> @location(0) vec4<f32> {
    let texel = 1.0 / vec2<f32>(textureDimensions(depth));
    let taps = array<vec2<f32>, 4>(vec2<f32>(-1.0, -1.0), vec2<f32>(1.0, -1.0), vec2<f32>(-1.0, -0.5), vec2<f32>(1.0, -0.5));
    let near = value(1u) - value(2u);
    let scale = 1.0 / max(value(0u), 0.001);
    var colour = vec3<f32>(0.0);
    var coc = 0.0;
    for (var k = 0; k < 4; k++) {
        let at = in.uv + taps[k] * texel;
        colour += textureSample(first, point_sampler, at).rgb;
        coc = max(coc, saturate((near - distance_at(at, value(4u), value(3u))) * scale));
    }
    return vec4<f32>(colour * 0.25, coc);
}

// The nearer circle after a blur: 2 max(blurred, original) - original.
fn near_coc(blurred: vec4<f32>, original: vec4<f32>) -> vec4<f32> {
    return vec4<f32>(blurred.rgb, 2.0 * max(blurred.a, original.a) - original.a);
}

// Shared seven-tap kernel; each stage chooses the original CoC independently.
fn blur_coc(uv: vec2<f32>, step: vec2<f32>) -> vec4<f32> {
    var sum = vec4<f32>(0.0);
    for (var k = 0; k < 7; k++) {
        sum += textureSample(first, point_sampler, uv + f32(k - 3) * step) * WEIGHTS[k];
    }
    return sum;
}

// HBlurCoC (fBlurWidth, fWindowWidth, the half-size target's as the file says): seven taps a WeightBlur of its texel
// apart along x, from the downsampled circle.
@fragment
fn dof_hblur(in: FullscreenVertexOutput) -> @location(0) vec4<f32> {
    let blurred = blur_coc(in.uv, vec2<f32>(value(0u) / value(1u), 0.0));
    return near_coc(blurred, textureSample(first, point_sampler, in.uv));
}

// VBlurCoC (fBlurWidth, fWindowHeight): the same along y over the horizontal blur; the original is still the downsampled circle (second).
@fragment
fn dof_vblur(in: FullscreenVertexOutput) -> @location(0) vec4<f32> {
    let blurred = blur_coc(in.uv, vec2<f32>(0.0, value(0u) / value(1u)));
    return near_coc(blurred, textureSample(second, point_sampler, in.uv));
}

// SmallBlur (fBlurWidth, fWindowWidth, fWindowHeight): the four corners half an ArtifactBlur of a texel from the pixel, averaged.
@fragment
fn dof_small(in: FullscreenVertexOutput) -> @location(0) vec4<f32> {
    let half_step = 0.5 * value(0u) / vec2<f32>(value(1u), value(2u));
    var sum = vec4<f32>(0.0);
    for (var k = 0; k < 4; k++) {
        let corner = vec2<f32>(select(-1.0, 1.0, (k & 1) == 1), select(-1.0, 1.0, (k & 2) == 2));
        sum += textureSample(first, point_sampler, in.uv + corner * half_step);
    }
    return sum * 0.25;
}

// ComposeOnScreenDoF (fFarFade, fFocusDistance, fFocalRadius, fFocalPlane, fMaxBlur, Debug_RenderBlurRadius, the camera's
// near). ComposeDoF: the far circle (the distance beyond FocusDistance + FocalRadius over FarFade, at least 0.001), the
// greater of it and the blurred near one, times MaxBlur, the alpha of the state's blend (SRCALPHA, INVSRCALPHA) to the
// blurred colour. RenderBlurRadius 1 shows the circle as grey instead.
@fragment
fn dof_compose(in: FullscreenVertexOutput) -> @location(0) vec4<f32> {
    let blurred = textureSample(first, point_sampler, in.uv);
    let far = saturate((distance_at(in.uv, value(6u), value(3u)) - (value(1u) + value(2u))) / max(value(0u), 0.001));
    let a = saturate(max(blurred.a, far) * value(4u));
    if value(5u) == 1.0 {
        return vec4<f32>(a, a, a, 1.0);
    }
    return vec4<f32>(blurred.rgb, a);
}
