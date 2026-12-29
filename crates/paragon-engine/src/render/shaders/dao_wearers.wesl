// The depth fade of a blended effect against the scene (render/wearers.rs). An effect worn by a figure must fade
// against the world and everybody else, and only over a short ramp against its own wearer, on whose skin, clothes and
// weapon it burns or streams. The view's depth alone cannot tell the two apart: `wearer_numbers` says whose body the
// front surface of a pixel is (n / 255, 0 for all that is no wearer), `behind_wearers` the depth without the wearers.

import bevy_pbr::prepass::utils as prepass_utils;
import bevy_pbr::render::view_transformations::depth_ndc_to_view_z;
import paragon_engine::render::shaders::dao_common::universal_soft_particle_fade;

@if(WEARERS)
@group(4) @binding(0) var behind_wearers: texture_2d<f32>;
@if(WEARERS)
@group(4) @binding(1) var wearer_numbers: texture_2d<f32>;

// The ramp against an effect's own wearer grows with the sprite: long enough that a glow around the figure does not end
// in a hard curve on a sleeve or a skirt (WEARER_SOFT_BIAS metres at most), short enough that streaks along a limb and
// flames on a blade stay (WEARER_SOFT_SHARE of the sprite's narrower side).
const WEARER_SOFT_BIAS: f32 = 0.1;
const WEARER_SOFT_SHARE: f32 = 0.1;

// The ramp against its wearer of a sprite whose world position and texture coordinates change by these amounts from
// pixel to pixel, one cell of a sheet of `cells` (columns, rows) filling the sprite.
fn wearer_bias(dwdx: vec3<f32>, dwdy: vec3<f32>, duvdx: vec2<f32>, duvdy: vec2<f32>, cells: vec2<f32>) -> f32 {
    let area = duvdx.x * duvdy.y - duvdx.y * duvdy.x;
    if (abs(area) < 1.0e-14) {
        return WEARER_SOFT_BIAS;
    }
    let across = length(dwdx * duvdy.y - dwdy * duvdx.y) / cells.x;
    let along = length(dwdy * duvdx.x - dwdx * duvdy.x) / cells.y;
    return min(WEARER_SOFT_BIAS, WEARER_SOFT_SHARE * min(across, along) / abs(area));
}

// Whether the view can tell the effect's wearer from the rest of the scene: 0 is an effect nobody wears, and a view
// without the numbers (no depth prepass, or its pipelines still compiling) has a stand-in of one texel.
fn wearer_known(wearer: u32) -> bool {
    @if(WEARERS)
    return wearer != 0u && textureDimensions(wearer_numbers).x > 1u;
    @else
    return false;
}

// The fade of a surface at the view depth `at` in front of the scene's depth `scene` (as stored). 0 is the cleared far
// background of Bevy's reverse-Z: nothing to fade against.
fn fade_before(at: f32, scene: f32, bias: f32) -> f32 {
    if (scene <= 0.0) {
        return 1.0;
    }
    // View space looks down -Z, so particle_view_z - scene_view_z == scene_depth - particle_depth (metres).
    return universal_soft_particle_fade(at - depth_ndc_to_view_z(scene), bias);
}

// The fade against the scene over `bias` metres. On the effect's own wearer the ramp is `own` metres and what is behind
// them counts with the ramp of the rest, the smaller of the two, so that a glow meeting the floor behind a leg fades as
// it does beside the leg.
@if(DEPTH_PREPASS)
fn scene_fade(clip_position: vec4<f32>, wearer: u32, bias: f32, own: f32) -> f32 {
    let at = depth_ndc_to_view_z(clip_position.z);
    let front = prepass_utils::prepass_depth(clip_position, 0u);
    @if(WEARERS) {
        if (wearer_known(wearer)) {
            let pixel = vec2<i32>(clip_position.xy);
            let number = u32(round(textureLoad(wearer_numbers, pixel, 0).r * 255.0));
            if (number == wearer) {
                let behind = textureLoad(behind_wearers, pixel, 0).r;
                return min(fade_before(at, front, own), fade_before(at, behind, bias));
            }
        }
    }
    return fade_before(at, front, bias);
}
