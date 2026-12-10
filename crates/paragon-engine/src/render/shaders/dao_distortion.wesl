// The game's distortion mask: DADistortionMask.mat's Particle and Particle_CS semantics (DistortionVFX.vsh,
// DistortionVFX_CS.vsh) and Default (DistortionGeom.vsh) with DistortionGeom.psh under DistortionMask.sta, plus
// Weapontrail.mat's Pass 1 (DistortionWpnTrl.vsh with DistortionGeomVol.psh under Weapontrail.sta), which draw each
// particle's, surface's and weapon trail's screen offset into the DistortionMask target (distortion_mask.rs: the
// target, its clear, the state's blend and the composite, DADistortion.mat's ApplyDistortion,
// dao_distortion_composite.wesl); ported from the game's compiled shaders in shaders.erf.
//
// The target is A8R8G8B8: x and y are the offset times 0.5 plus 0.5 (a pixel nothing drew holds the clear, 0.5), z the
// offset along the normal, and alpha 0.707107 where the pixel passed the alpha test (modifier * colour alpha * fade -
// 0.0001 >= 0; the state's ALPHATEST > 0 drops the rest, so a quad's corners write nothing). The state blends colour
// by the target's own alpha (SRCBLEND DESTALPHA, DESTBLEND INVDESTALPHA) and writes alpha as source alpha times the
// target's (SRCBLENDALPHA DESTALPHA, DESTBLENDALPHA ZERO): an overlap shares, and the target's alpha falls from the
// clear's 0.705 with each draw. The scene's depth test stands for the shader's texkill against the distance target
// (b5: `smpSceneDepth * g_fFocalPlane - v5.w < 0`), the main pass's depth buffer read as it stands.
//
// The particle's normal, tangent and binormal are the 68-byte vertex's (0x005506B0), each as stored: its normal
// (+0x60), axis A (+0x40) and axis B (+0x50) (vfx emitter fill.rs).
// For Weapontrail.mat Pass 1 (DISTORTION_VOLUME), DistortionWpnTrl.vsh supplies world-space basis vectors (1,0,0),
// (0,1,0), (0,0,1) through clip_from_local (o5 = c8, o4 = c9, o3 = c10) and passes vertex.position as o6, which
// DistortionGeomVol.psh samples from smpDistortionVolume (3D) before running the exact same decode, modifier, fade,
// alpha-test and projection math as DistortionGeom.psh.

struct MaskView {
    clip_from_world: mat4x4<f32>,
    // The view matrix's third row: the view-space z of a world point is its dot product with it.
    view_z: vec4<f32>,
};

struct DaoDistortion {
    world_from_local: mat4x4<f32>,
    // mml_fdistortion_magnitude, mml_fdistortion_invert, mml_fdistortion_fade_distance,
    // mml_fdistortion_fade_multiplier
    params: vec4<f32>,
    // mml_vContactSheetParams (columns, rows, frames), w 1 for DistortionVFX_CS.vsh
    contact_sheet: vec4<f32>,
};

@group(0) @binding(0) var<uniform> view: MaskView;
@group(0) @binding(1) var<uniform> material: DaoDistortion;
@if(DISTORTION_VOLUME)
@group(0) @binding(2) var distortion_texture: texture_3d<f32>;  // smpDistortionVolume (stage 1)
@if(!DISTORTION_VOLUME)
@group(0) @binding(2) var distortion_texture: texture_2d<f32>;  // smpDistortion (stage 1)
@group(0) @binding(3) var distortion_sampler: sampler;
@group(0) @binding(4) var modifier_texture: texture_2d<f32>;    // smpDistortionModifiers (stage 4)
@group(0) @binding(5) var modifier_sampler: sampler;

// DistortionGeom.vsh (DADistortionMask.mat's Default semantic, a level's surface): the mesh's position, uv, normal
// and tangent; the colour is 1 (`mov o1, c10.x`), the uv passes unchanged, the fade and the axes are DistortionVFX.vsh's.
// The binormal is the mesh's own (the tangent's w gives it from the normal and tangent, as the model's loader made it).
@if(DISTORTION_GEOM)
struct Vertex {
    @location(0) position: vec3<f32>,
    @location(1) uv: vec2<f32>,
    @location(4) normal: vec3<f32>,
    @location(5) tangent: vec4<f32>,
};

// DistortionWpnTrl.vsh (Weapontrail.mat's Pass 1): ribbon vertices carry only position, uv and vertex colour.
@if(DISTORTION_VOLUME)
struct Vertex {
    @location(0) position: vec3<f32>,
    @location(1) uv: vec2<f32>,
    @location(3) colour: vec4<f32>,
};

@if(!DISTORTION_GEOM && !DISTORTION_VOLUME)
struct Vertex {
    @location(0) position: vec3<f32>,
    @location(1) uv: vec2<f32>,
    @location(2) frame: vec2<f32>,
    @location(3) colour: vec4<f32>,
    @location(4) normal: vec3<f32>,
    @location(5) tangent: vec4<f32>,
    @location(6) binormal: vec3<f32>,
};

struct VertexOutput {
    @builtin(position) clip_position: vec4<f32>,
    @location(0) colour: vec4<f32>,      // o1
    @location(1) uv: vec2<f32>,          // o2
    @location(2) normal: vec4<f32>,      // o3: the normal through the world-view-projection; w the fade
    @location(3) tangent: vec3<f32>,     // o4
    @location(4) binormal: vec3<f32>,    // o5
    @location(5) volume_coord: vec3<f32>, // o6 (DistortionWpnTrl.vsh: vertex.position)
};

@if(DISTORTION_GEOM)
fn vertex_uv(vertex: Vertex) -> vec2<f32> {
    return vertex.uv;
}

@if(DISTORTION_GEOM)
fn vertex_colour(vertex: Vertex) -> vec4<f32> {
    return vec4<f32>(1.0);
}

@if(DISTORTION_GEOM)
fn vertex_normal(vertex: Vertex) -> vec3<f32> {
    return vertex.normal;
}

@if(DISTORTION_GEOM)
fn vertex_tangent(vertex: Vertex) -> vec3<f32> {
    return vertex.tangent.xyz;
}

@if(DISTORTION_GEOM)
fn vertex_binormal(vertex: Vertex) -> vec3<f32> {
    return cross(vertex.normal, vertex.tangent.xyz) * vertex.tangent.w;
}

@if(DISTORTION_VOLUME)
fn vertex_uv(vertex: Vertex) -> vec2<f32> {
    return vertex.uv;
}

@if(DISTORTION_VOLUME)
fn vertex_colour(vertex: Vertex) -> vec4<f32> {
    return vertex.colour;
}

@if(DISTORTION_VOLUME)
fn vertex_normal(vertex: Vertex) -> vec3<f32> {
    return vec3<f32>(0.0, 0.0, 1.0);
}

@if(DISTORTION_VOLUME)
fn vertex_tangent(vertex: Vertex) -> vec3<f32> {
    return vec3<f32>(0.0, 1.0, 0.0);
}

@if(DISTORTION_VOLUME)
fn vertex_binormal(vertex: Vertex) -> vec3<f32> {
    return vec3<f32>(1.0, 0.0, 0.0);
}

@if(!DISTORTION_GEOM && !DISTORTION_VOLUME)
fn vertex_uv(vertex: Vertex) -> vec2<f32> {
    var uv = vertex.uv;
    if (material.contact_sheet.w > 0.0) {
        // DistortionVFX_CS.vsh: the contact sheet's frame, as vfx0_contactsheet.vsh picks it.
        let columns = material.contact_sheet.x;
        let rows = material.contact_sheet.y;
        let f = material.contact_sheet.z * vertex.frame.x / columns;
        uv = vertex.uv * vec2<f32>(1.0 / columns, 1.0 / rows) + vec2<f32>(floor(fract(f) * columns) / columns, floor(f) / rows);
    }
    return uv;
}

@if(!DISTORTION_GEOM && !DISTORTION_VOLUME)
fn vertex_colour(vertex: Vertex) -> vec4<f32> {
    return vertex.colour;
}

@if(!DISTORTION_GEOM && !DISTORTION_VOLUME)
fn vertex_normal(vertex: Vertex) -> vec3<f32> {
    return vertex.normal;
}

@if(!DISTORTION_GEOM && !DISTORTION_VOLUME)
fn vertex_tangent(vertex: Vertex) -> vec3<f32> {
    return vertex.tangent.xyz;
}

@if(!DISTORTION_GEOM && !DISTORTION_VOLUME)
fn vertex_binormal(vertex: Vertex) -> vec3<f32> {
    return vertex.binormal;
}

@if(DISTORTION_VOLUME)
fn sample_distortion(in: VertexOutput) -> vec4<f32> {
    return textureSample(distortion_texture, distortion_sampler, in.volume_coord);
}

@if(!DISTORTION_VOLUME)
fn sample_distortion(in: VertexOutput) -> vec4<f32> {
    return textureSample(distortion_texture, distortion_sampler, in.uv);
}

@vertex
fn vertex(vertex: Vertex) -> VertexOutput {
    var out: VertexOutput;
    let world = material.world_from_local * vec4<f32>(vertex.position, 1.0);
    out.clip_position = view.clip_from_world * world;
    out.uv = vertex_uv(vertex);
    out.colour = vertex_colour(vertex);
    // The axes through the world-view-projection's first three columns (c8 to c10): directions in
    // clip space, unprojected.
    let clip_from_local = view.clip_from_world * material.world_from_local;
    out.normal = vec4<f32>((clip_from_local * vec4<f32>(vertex_normal(vertex), 0.0)).xyz, 0.0);
    out.tangent = (clip_from_local * vec4<f32>(vertex_tangent(vertex), 0.0)).xyz;
    out.binormal = (clip_from_local * vec4<f32>(vertex_binormal(vertex), 0.0)).xyz;
    out.volume_coord = vertex.position;
    // The fade by the view's depth: max((distance - |z|) / distance, multiplier) (o3.w).
    let z = dot(view.view_z, world);
    out.normal.w = max((material.params.z - abs(z)) / material.params.z, material.params.w);
    return out;
}

@fragment
fn fragment(in: VertexOutput) -> @location(0) vec4<f32> {
    // DistortionGeom.psh / DistortionGeomVol.psh: the normal map (x in alpha, y in green, z made up to length 1),
    // turned over by the invert, times the modifier's alpha, the vertex's alpha, the fade, the magnitude and 0.1;
    // the offset its components along the tangent, binormal and normal.
    let nm = sample_distortion(in);
    let xy = nm.ag * 2.0 - 1.0;
    // (the z by rsq, which takes the absolute value)
    var n = vec3<f32>(xy, sqrt(abs(1.0 - xy.x * xy.x - xy.y * xy.y)));
    let modifier = textureSample(modifier_texture, modifier_sampler, in.uv).a;
    // The alpha test: `mad r0.w, r0.w, v2.w, c5.y` then `cmp oC0.w, r0.w, 0.707107, 0` with the state's ALPHATEST
    // GREATER 0: the pixel is written only where modifier * colour alpha * fade - 0.0001 >= 0.
    if (modifier * in.colour.a * in.normal.w - 0.0001 < 0.0) {
        discard;
    }
    n = n * (1.0 - 2.0 * material.params.y) * modifier * in.colour.a * in.normal.w * material.params.x * 0.1;
    let offset = n.y * in.tangent + n.x * in.binormal + n.z * in.normal.xyz;
    // `mad oC0.xyz, r0, c3.yyxw, c3.yyww`: xy * 0.5 + 0.5, z as it is; the 8-bit target clamps (the offset's +-1).
    return vec4<f32>(offset.xy * 0.5 + 0.5, offset.z, 0.707107008);
}
