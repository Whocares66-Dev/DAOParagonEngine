// The game's sky, Sky.psh with Sky.vsh (Sky.mat's "Sky" semantic, on a level's sky dome), ported
// from the listings elgara-agent's tools made of the game's own (DAOElgaraShaders,
// build/scratch/fog/sky.psh.txt and sky.vsh.txt) with lib-agent-2's reading of how the engine
// fills mml_vSkyParams from the area's sky (2026-10-18, 0x0055BFA0; the constants checked in the
// exe). Its registers, where it reads them, are named beside each line.
//
// The light of the sky along a view: the sun's in-scattering by air (Rayleigh) and haze (Mie, a
// Henyey-Greenstein lobe) over a path whose length grows toward the horizon and away from the sun,
// extinguished as exp(-(beta d)^2); fogged toward the fog's colour near the horizon; the celestial
// disc (the sun or the moon, the Fade's tear) projected along the way to the sun and added; all
// saturated. In the game's gamma space, the colour written as it is (frame_space.rs).
//
// Departures, marked: the dome is drawn very large about the eye (its place is the camera's, as
// Sky.vsh puts it, and Bevy's infinite reverse-Z keeps it behind all) instead of at the far plane
// by its vertex shader; the dome's own place (TEXCOORD1) is reckoned here from the world's. The
// disc is drawn only on the side facing the sun (the projection has none of its own; its texture's
// border colour, 0, is kept by testing the coordinates). The clouds are dao_clouds.wesl.

import paragon_engine::render::shaders::dao_common::{game_axes, frame_colour, iec_linear_to_srgb, linear_to_srgb_extended, srgb_to_linear_extended};
import bevy_pbr::render::forward_io::VertexOutput;
import bevy_pbr::render::mesh_view_bindings::view;

struct DaoSky {
    params: array<vec4<f32>, 5>, // c0..c4: mml_vSkyParams[0..4]; c4.y = room-level tactical fade-out (0..1)
    disc_right: vec4<f32>,       // the disc's projection: its right (xyz) over the moon's scale (w)
    disc_up: vec4<f32>,          // and its up
    disc_toward: vec4<f32>,      // xyz = the way to the sun (L); w > 0.5 selects FadeSky (`fadesky.psh`)
    sun_direction: vec4<f32>,    // c7, g_vLightParams[2]: the way the sun's light travels, the game's axes
    fog_colour: vec4<f32>,       // c8, mml_vFogParams[0]
    fog: vec4<f32>,              // c9: x one less the cap, y > 0.5 clips below-horizon skirt on room levels, z the zenith (radians), w the dome's scale
};

@group(constants::MATERIAL_BIND_GROUP) @binding(0) var<uniform> material: DaoSky;
@group(constants::MATERIAL_BIND_GROUP) @binding(1) var disc_texture: texture_2d<f32>; // s0, smpCelestialBody
@group(constants::MATERIAL_BIND_GROUP) @binding(2) var disc_sampler: sampler;

@fragment
fn fragment(in: VertexOutput) -> @location(0) vec4<f32> {
    // The dome's own place (TEXCOORD1, v0), in the game's axes: Bevy's (x, y, z) is the game's
    // (x, -z, y).
    let rel = (in.world_position.xyz - view.world_position) / material.fog.w;
    let p = game_axes(rel);
    let d = normalize(p);

    // The path's length: 170000 (0.39 + 0.09 cos(2 phi) + 1 / (1 + 25 gamma^2)), phi = atan(z^2 /
    // (x^2 + y^2)) as written, gamma the angle to the sun. The cosine is of twice phi: the listing
    // reduces phi for sincos as frac(phi / pi + 0.5) 2 pi - pi (c18 = 1/pi, 0.5, 2 pi, -pi), which
    // is 2 phi on [0, pi/2]. So the path is shortest at the zenith (0.30 against 0.48 at the
    // horizon) and the sky there darker and bluer (#25; read as cos(phi) before, which left it beige).
    let fade_sky = material.disc_toward.w > 0.5;
    let flat = max(p.x * p.x + p.y * p.y, 1e-6);
    let phi = atan(p.z * p.z / flat);
    let to_sun = -material.sun_direction.xyz;
    let cos_sun = dot(d, to_sun);
    let gamma = acos(clamp(cos_sun, -1.0, 1.0));
    var path_scale = 170000.0;
    var theta = saturate(cos_sun);
    if (fade_sky) {
        // FadeSky.psh: attenuate path length on the anti-sun hemisphere and reflect/floor phase cosine at 0.35.
        let neg_cos = min(cos_sun, 0.0);
        path_scale = 170000.0 * (1.0 + neg_cos);
        theta = max(mix(theta, -cos_sun, -neg_cos), 0.35);
    }
    let path = path_scale * (0.39 + 0.09 * cos(2.0 * phi) + 1.0 / (1.0 + 25.0 * gamma * gamma));

    let c0 = material.params[0];
    let c1 = material.params[1];
    let c2 = material.params[2];
    let c3 = material.params[3];
    let beta = c1.xyz;                                   // the air's and the haze's together
    let extinction = exp(-(beta * path) * (beta * path));
    let hg = pow(max(c0.x - c0.y * theta, 1e-6), 1.5);  // Henyey-Greenstein's denominator
    let scatter = (c3.xyz * (2.0 + 0.5 * theta * theta) + c2.xyz / hg) / max(beta, vec3<f32>(1e-12));
    let sun = vec3<f32>(c1.w, c2.w, c3.w);              // the sun's authored colour times its intensity
    let inscatter_authored = scatter * sun * (1.0 - extinction);

    // Horizon fog and celestial disc addition run in authored DX9 gamma space before decoding once to linear HDR.
    let fog_authored = linear_to_srgb_extended(material.fog_colour.rgb);
    var colour_authored = inscatter_authored;
    let zenith = material.fog.z;
    if (fade_sky) {
        let u = saturate(phi / max(zenith, 1e-6));
        let f = max(u * u * (3.0 - 2.0 * u), material.fog.x);
        colour_authored = mix(fog_authored, inscatter_authored, f);
    } else if (zenith > 0.0015708) {
        let f = saturate(exp(-(d.z * d.z * d.z) / (0.0636620 * zenith)));
        let cap = 1.0 - material.fog.x;
        colour_authored = mix(inscatter_authored, fog_authored, f * cap);
    }

    // The disc, along the way to the sun (Sky.vsh's TEXCOORD2 from mml_vSkyParams[5..8]).
    // Evaluate UV and sample in uniform control flow so hardware quad derivatives (mipmap LOD) stay
    // smooth across the [0, 1] disc bounds instead of spiking to the coarsest mip along the top/left edges.
    let toward = dot(material.disc_toward.xyz, p);
    let uv = vec2<f32>(dot(material.disc_right.xyz, p), dot(material.disc_up.xyz, p))
        / max(material.disc_right.w, 1e-3) + 0.5;
    let disc = textureSample(disc_texture, disc_sampler, uv);
    if (toward > 0.0 && all(uv >= vec2<f32>(0.0)) && all(uv <= vec2<f32>(1.0))) {
        colour_authored += iec_linear_to_srgb(disc.rgb) * disc.a * material.params[4].x;  // c4.x, the moon's alpha
    }
    let colour = srgb_to_linear_extended(colour_authored);
    var vis = 1.0 - saturate(material.params[4].y);
    if (material.fog.y > 0.5) {
        vis *= smoothstep(0.0, 0.02, d.z);
    }
    return vec4<f32>(frame_colour(colour * vis), 1.0);
}
