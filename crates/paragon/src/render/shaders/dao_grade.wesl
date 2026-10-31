// The game's colour grade, the last pass of its frame: HSLMatrix.psh (da_hsvmatrix), from
// elgara-agent's decompilation (DAOElgaraShaders, build/scratch/hlsl-work/hslmatrix.psh.fxo.hlsl)
// and lib-agent's reading of its inputs. Each channel is a row of the colour matrix dotted with
// (r, g, b, 1), then looked up in the area's curve (a 256 by 1 texture in the game, sampled at
// v = 0.5; an array here, read as a linear sampler reads a texture). In the game's gamma space:
// the vanilla camera's frame holds gamma values as stored (gamma.rs) and the pass reads and writes
// them so; Bevy's last blit turns the frame linear for the sRGB output.

import bevy_core_pipeline::fullscreen_vertex_shader::FullscreenVertexOutput;

struct GameGrade {
    rows: array<vec4<f32>, 3>,
    curve: array<vec4<f32>, 256>,
};

@group(0) @binding(0) var screen_texture: texture_2d<f32>;
@group(0) @binding(1) var screen_sampler: sampler;
@group(0) @binding(2) var<uniform> grade: GameGrade;

// The curve at x in [0, 1], as a linear sampler reads a 256-texel texture: texel centres at
// (i + 0.5) / 256, clamped at the ends.
fn curve(x: f32) -> vec3<f32> {
    let at = clamp(x * 256.0 - 0.5, 0.0, 255.0);
    let i = u32(floor(at));
    let j = min(i + 1u, 255u);
    return mix(grade.curve[i].rgb, grade.curve[j].rgb, at - f32(i));
}

@fragment
fn fragment(in: FullscreenVertexOutput) -> @location(0) vec4<f32> {
    let input = textureSample(screen_texture, screen_sampler, in.uv);
    let c = vec4<f32>(input.rgb, 1.0);
    let r = curve(dot(grade.rows[0].xyz, c.rgb) + grade.rows[0].w).r;
    let g = curve(dot(grade.rows[1].xyz, c.rgb) + grade.rows[1].w).g;
    let b = curve(dot(grade.rows[2].xyz, c.rgb) + grade.rows[2].w).b;
    return vec4<f32>(saturate(vec3<f32>(r, g, b)), input.a);
}
