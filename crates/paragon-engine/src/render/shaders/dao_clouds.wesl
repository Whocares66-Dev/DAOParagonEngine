// The game's clouds, Clouds.psh with Clouds.vsh (Clouds.mat's "Clouds" semantic, the second mesh of
// a level's sky dome), ported from the listings elgara-agent's tools made of the game's own
// (DAOElgaraShaders, build/scratch/materials/listings/clouds.psh.asm and clouds.vsh.asm). Its
// registers, where it reads them, are named beside each line. The constants are the engine's as
// elgara-agent captured them in the Fade and in Redcliffe (build/scratch/char-capture), and as
// DAOLib's dev/SKY.md reads their fill: mml_vSkyParams c0..c3 and the sun's way c6 as the sky has
// them, mml_vCloudParams c7 = (CloudDensity, CloudSharpness, CloudDepth, CloudRangeMultiplier1)
// and c8 = (CloudColor, CloudRangeMultiplier2), the fog c9 and c10.
//
// Three noise lookups (the first two scroll with the application's time; the third, the Perlin
// noise, too) give a thickness; where it passes the density the cloud is there: its alpha is
// 1 - sharpness^thickness, the horizon making it thicker. The colour is the sky's light scattered
// along a path bent down by the thickness (the cloud's depth), extinguished as exp(-(beta d)^2),
// times the cloud's colour, and fogged toward the fog's colour by the angle above the horizon.
// All in the game's gamma space, the colour written as it is (frame_space.rs), blended SRCALPHA,
// INVSRCALPHA, colour and alpha alike, depth tested and not written (Clouds.sta).
//
// The time, m_fElapsedTime (usage ApplicationTime, 0x29 in
// Graphics::MaterialInternalParamTemp::SetUsage, 0x00509870), is the double at g_graphics
// (0x00C31650) +0x40, handed over as a float (0x004F88C0): IGraphicsInternal slot 25 (0x0052AE80)
// adds each frame's real seconds to it, from 0 at the renderer's construction (the game's start, not
// an area's load), and SetPaused freezes it through slot 27 (0x005D5540); a cutscene's enter
// (0x00692980) pauses the app but unfreezes this clock again (0x00692B5B), so it runs through a cut
// (DAOLib dev/FRAME_EFFECTS.md, 01aac15). Paragon gives Bevy's virtual clock from the app's start,
// which its pause stops and a cutscene does not, wrapped hourly. Seen in play (Redcliffe, 2026-10-23): under
// photo cam's pause the game's clouds held still for 20 s; the game's a few seconds after a load
// and Paragon's as long after its start are the same clouds (their detail correlates 0.75), and
// over 20 s both change as much (a mean difference of 6.1 and 6.3 in 255).
//
// Departures, marked: the dome is drawn very large about the eye (as the sky dome is, sky.rs), so
// the dome's own place (TEXCOORD1) is reckoned from the world's; the vertex shader's clip z of
// 0.99999988 w (just inside the far plane) is not reproduced, the dome standing at its depth in
// Bevy's infinite reverse-Z. The fog's angle is atan as such, not the listing's polynomial of it.
// Supports both Clouds (`clouds.vsh`/`clouds.psh`) and FadeClouds (`fadeclouds.vsh`/`fadeclouds.psh`,
// selected when `opacity.y > 0.5`). Not ported: the second target (c19, the far depth).

import paragon_engine::render::shaders::dao_common::{game_axes, frame_colour, mix_hdr_fog, srgb_to_linear_extended};
import bevy_pbr::render::forward_io::{Vertex, decompress_vertex};
import bevy_pbr::render::mesh_functions::get_world_from_local;
import bevy_pbr::render::mesh_view_bindings::{view, globals};

struct Sky {
    params: array<vec4<f32>, 5>, // c0..c4: mml_vSkyParams[0..4]
    disc_right: vec4<f32>,
    disc_up: vec4<f32>,
    disc_toward: vec4<f32>,
    sun_direction: vec4<f32>,    // c6, g_vLightParams[2]: the way the sun's light travels, the game's axes
    fog_colour: vec4<f32>,       // c9, mml_vFogParams[0]
    fog: vec4<f32>,              // c10: x one less the cap, z the zenith (radians), w the dome's scale
};

struct DaoClouds {
    sky: Sky,
    cloud: array<vec4<f32>, 3>,  // c7..c9 (vsh c4..c6): mml_vCloudParams[0..3]; [2] = atmosphere->v160 tilt axis
    opacity: vec4<f32>,          // x mml_fOpacityMultiplier, y > 0.5 selects FadeClouds
};

@group(constants::MATERIAL_BIND_GROUP) @binding(0) var<uniform> material: DaoClouds;
@group(constants::MATERIAL_BIND_GROUP) @binding(1) var texture_a: texture_2d<f32>; // s0, smpSkyTextureA
@group(constants::MATERIAL_BIND_GROUP) @binding(2) var sampler_a: sampler;
@group(constants::MATERIAL_BIND_GROUP) @binding(3) var texture_b: texture_2d<f32>; // s1, smpSkyTextureB
@group(constants::MATERIAL_BIND_GROUP) @binding(4) var sampler_b: sampler;
@group(constants::MATERIAL_BIND_GROUP) @binding(5) var perlin: texture_2d<f32>;    // s2, smpPerlinNoise
@group(constants::MATERIAL_BIND_GROUP) @binding(6) var sampler_perlin: sampler;

struct VertexOutput {
    @builtin(position) position: vec4<f32>,
    @location(0) dome_pos: vec4<f32>, // xyz: (tilted) dome position in game axes; w: untilted v0.z / |v0|
    @location(1) uv: vec4<f32>,       // xy: mesh uv; zw: FadeClouds upper-hemisphere +0.5 offset
};

@vertex
fn vertex(input: Vertex) -> VertexOutput {
    let v = decompress_vertex(input, input.instance_index);
    let world = get_world_from_local(input.instance_index);
    let world_pos = (world * vec4<f32>(v.position, 1.0)).xyz;
    let rel = (world_pos - view.world_position) / material.sky.fog.w;
    let v0 = game_axes(rel);
    let up = v0.z / max(length(v0), 1e-6);

    var out: VertexOutput;
    if (material.opacity.y > 0.5) {
        // FadeClouds.vsh: rotate the dome so +Z aligns with mml_vCloudParams[2] (atmosphere->v160),
        // keeping untilted v0.z / |v0| in o2.w and +0.5 UV offset on the untilted upper hemisphere.
        let c6 = material.cloud[2].xyz;
        let tilt_xy_len = length(c6.xy);
        var tilted = v0;
        if (tilt_xy_len > 1e-6) {
            let cos_t = clamp(c6.z, -1.0, 1.0);
            let sin_t = sqrt(max(1.0 - cos_t * cos_t, 0.0));
            let omc = 1.0 - cos_t;
            let ax = c6.y / tilt_xy_len;
            let ay = -c6.x / tilt_xy_len;
            let r0 = vec3<f32>(omc * ax * ax + cos_t, omc * ax * ay, -sin_t * ay);
            let r1 = vec3<f32>(omc * ax * ay, omc * ay * ay + cos_t, sin_t * ax);
            let r2 = vec3<f32>(sin_t * ay, -sin_t * ax, cos_t);
            tilted = vec3<f32>(dot(r0, v0), dot(r1, v0), dot(r2, v0));
        } else if (c6.z < 0.0) {
            tilted = vec3<f32>(v0.x, -v0.y, -v0.z);
        }
        let tilted_world = view.world_position + vec3<f32>(tilted.x, tilted.z, -tilted.y) * material.sky.fog.w;
        out.position = view.clip_from_world * vec4<f32>(tilted_world, 1.0);
        out.dome_pos = vec4<f32>(tilted, up);
        out.uv = vec4<f32>(v.uv, select(vec2<f32>(0.0), vec2<f32>(0.5), v0.z >= 0.0));
    } else {
        out.position = view.clip_from_world * vec4<f32>(world_pos, 1.0);
        out.dome_pos = vec4<f32>(v0, up);
        out.uv = vec4<f32>(v.uv, 0.0, 0.0);
    }
    return out;
}

@fragment
fn fragment(in: VertexOutput) -> @location(0) vec4<f32> {
    let c0 = material.sky.params[0];
    let c1 = material.sky.params[1];
    let c2 = material.sky.params[2];
    let c3 = material.sky.params[3];
    let c7 = material.cloud[0];
    let c8 = material.cloud[1];
    let time = globals.time; // c12.x, m_fElapsedTime (ApplicationTime)

    let p = in.dome_pos.xyz;
    let up = in.dome_pos.w;
    let fade_clouds = material.opacity.y > 0.5;

    // The thickness: the two cloud textures and the noise, scrolling (plus v0.zw offset in FadeClouds).
    let uv_a = in.uv.xy * c7.w + 0.0025 * time + in.uv.zw; // r0.xw
    let uv_b = in.uv.xy * c8.w + 0.004 * time + in.uv.zw;  // r1.xy
    let uv_p = in.uv.xy + 0.001 * time;                    // r0.yz
    let a = textureSample(texture_a, sampler_a, uv_a).x;
    let b = textureSample(texture_b, sampler_b, uv_b).x;
    let n = textureSample(perlin, sampler_perlin, uv_p).x;
    var h: f32;
    var thickness: f32;
    if (fade_clouds) {
        h = 1.0 - sin(abs(up));
        thickness = max(a + b + n - c7.x - 0.2 * h, 0.0);
    } else {
        h = saturate((up - 0.3) * -3.33333325);            // r0.y: 1 at and under the horizon, 0 above 0.3
        thickness = max(a + b + n - c7.x - 0.5 * h, 0.0);  // r1.x
    }
    let base = max(c7.y + h * (1.2 - c7.y), 0.0);      // r0.x
    let alpha = (1.0 - pow(base, thickness)) * material.opacity.x; // oC0.w

    // The light along a path bent down by the thickness: (x, y, z - depth^2 thickness).
    let way = vec3<f32>(p.xy, p.z - c7.z * c7.z * thickness);
    let way_squared = dot(way, way);                   // r0.w
    let d = way * inverseSqrt(way_squared);
    let cos_sun = dot(-material.sky.sun_direction.xyz, d); // r0.x, not saturated here
    let hg = pow(max(c0.x - c0.y * cos_sun, 1e-6), 1.5);
    let scatter = (c3.xyz * (0.5 * cos_sun * cos_sun + 2.0) + c2.xyz / hg) / c1.xyz;
    let inscatter = scatter * vec3<f32>(c1.w, c2.w, c3.w);
    let extinction = exp(-way_squared * c1.xyz * c1.xyz);
    let lit = inscatter + (1.0 - inscatter) * extinction; // lrp r1.xyz, r0, 1, r2

    // The fog toward the horizon: phi = atan(z^2 / (x^2 + y^2)) over the zenith (c10.z, radians:
    // 0.6946 in the captures), smoothstepped, kept to at least one less the cap.
    let flat = max(p.x * p.x + p.y * p.y, 1e-12);
    let phi = atan(p.z * p.z / flat);
    let zenith = max(material.sky.fog.z, 1e-6);
    let u = saturate(phi / zenith);
    let f = max(u * u * (3.0 - 2.0 * u), material.sky.fog.x);
    let fog = material.sky.fog_colour.rgb;
    let colour = mix_hdr_fog(srgb_to_linear_extended(lit * c8.xyz), fog, f);
    var vis = 1.0 - saturate(material.sky.params[4].y);
    if (material.sky.fog.y > 0.5) {
        let world_up = p.z / max(length(p), 1e-6);
        vis *= smoothstep(0.0, 0.02, world_up);
    }
    return vec4<f32>(frame_colour(colour), saturate(alpha) * vis);
}
