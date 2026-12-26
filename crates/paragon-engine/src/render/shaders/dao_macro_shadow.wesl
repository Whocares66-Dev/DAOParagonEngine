// One-shot full-level static macro sun-depth map vertex shader for distant 3D volumetric fog.
// Renders opaque static terrain and architecture (cliffs, mountains, bridges, arches, castle walls)
// into a 1024x1024 reverse-Z Depth32Float map once per outdoor area load when volumetric fog is on.

struct MacroShadowView {
    clip_from_world: mat4x4<f32>,
};

struct MacroShadowDraw {
    world_from_local: mat4x4<f32>,
};

@group(0) @binding(0) var<uniform> view: MacroShadowView;
@group(0) @binding(1) var<uniform> draw: MacroShadowDraw;

@vertex
fn vertex(@location(0) position: vec3<f32>) -> @builtin(position) vec4<f32> {
    return view.clip_from_world * (draw.world_from_local * vec4<f32>(position, 1.0));
}
