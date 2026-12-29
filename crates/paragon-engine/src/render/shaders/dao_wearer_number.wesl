// The two shaders of the wearers' numbers (render/wearers.rs).

// A wearer's parts over their own depth: 1 times the pass's blend constant, which is the wearer's number.
@fragment
fn number() -> @location(0) vec4<f32> {
    return vec4<f32>(1.0);
}

@if(MULTISAMPLED)
@group(0) @binding(0) var depth: texture_depth_multisampled_2d;
@else
@group(0) @binding(0) var depth: texture_depth_2d;
@if(MULTISAMPLED)
@group(0) @binding(1) var numbers: texture_multisampled_2d<f32>;
@else
@group(0) @binding(1) var numbers: texture_2d<f32>;

struct Kept {
    @location(0) behind: f32,
    @location(1) number: f32,
};

// One sample a pixel, the first: the same one the effects read of the view's depth (`prepass_depth(.., 0u)`), so the
// three always speak of the same surface. A mean over the samples would make depths and numbers there are none of.
@fragment
fn keep(@builtin(position) position: vec4<f32>) -> Kept {
    let pixel = vec2<i32>(position.xy);
    return Kept(textureLoad(depth, pixel, 0), textureLoad(numbers, pixel, 0).r);
}
