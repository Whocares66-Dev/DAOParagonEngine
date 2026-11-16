// The game's vignette: VignetteGUI.mao (MixGUI.mat's LinearTextureInterpolation semantic over
// da_vignette.dds), drawn by the engine's GUI pass after the grade and before the interface's
// movies (0x005277E0, from IGraphicsInternal::vfunction23 0x00528BB0). PassThrough.vsh and
// MixGUI.psh (DAOElgaraShaders build/scratch/materials/listings: passthrough.vsh.asm,
// mixgui.psh.asm): the position as given, in clip space, and the texture's colour as it is; the
// state MixGUILin.sta blends it by its alpha (SRCALPHA, INVSRCALPHA) with a linear, clamped sampler.
//
// The mesh is 0x005297B0's (core's vignette.rs): two quads of 8 vertices, (x, y, z, w) and (u, v), the left over x -1
// to -0.5 with u 0 to 1, the right over 0.5 to 1 with u 1 to 0 (the texture mirrored), each the
// frame's whole height with v 0 at the top. da_vignette.dds darkens its top-left corner only, so
// the frame darkens at its two top corners (#25). In the game's gamma space, as the frame is.
//
// Departure: Direct3D 9 puts a pixel's centre where wgpu puts its corner, so the game samples
// half a pixel to the left and above (a quarter of a texel at 1920 by 1200), not kept.

struct Varyings {
    @builtin(position) position: vec4<f32>,
    @location(0) uv: vec2<f32>,
};

@group(0) @binding(0) var vignette: texture_2d<f32>; // s0, smpGUI: da_vignette.dds
@group(0) @binding(1) var vignette_sampler: sampler;

// PassThrough.vsh: the mesh's position and texture coordinate as they are (the mesh is core's
// vignette::build_vignette_mesh, its layout vignette.rs's).
@vertex
fn vertex(@location(0) position: vec4<f32>, @location(1) uv: vec2<f32>) -> Varyings {
    var out: Varyings;
    out.position = position;
    out.uv = uv;
    return out;
}

@fragment
fn fragment(in: Varyings) -> @location(0) vec4<f32> {
    return textureSample(vignette, vignette_sampler, in.uv);
}
