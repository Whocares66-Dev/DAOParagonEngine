//! Sky.mat's and Clouds.mat's families: a level's sky dome and its clouds.

use crate::render::state::Draw;
use bevy::prelude::*;
use bevy::render::render_resource::{AsBindGroup, ShaderType};
use bevy::shader::ShaderRef;

/// The uniform block of [`DaoSky`], laid out as `shaders/dao_sky.wesl`'s `DaoSky`: the sky's
/// constants as the engine reckons them from the area's sky (`sky_params`).
#[derive(ShaderType, Clone, Copy, Debug, Default, PartialEq)]
pub struct DaoSkyParams {
    /// mml_vSkyParams[0..4].
    pub params: [Vec4; 5],
    pub disc_right: Vec4,
    pub disc_up: Vec4,
    pub disc_toward: Vec4,
    pub sun_direction: Vec4,
    pub fog_colour: Vec4,
    /// x one less the fog's cap, z its zenith (the .arl's AtmoFogZenith, in radians), w the dome's scale.
    pub fog: Vec4,
}

/// How large the sky dome is drawn about the eye: far beyond any level, behind all under Bevy's
/// infinite reverse-Z projection.
pub const SKY_SCALE: f32 = 2000.0;

/// The sky's constants from a level's atmosphere (its .arl's AtmoData, as dao/core/Sky.h names
/// the values), as lib-agent-2 read the engine's fill (0x0055BFA0): the air's and the haze's
/// scattering (Rayleigh, Mie by the turbidity), the Henyey-Greenstein lobe, the sun's colour by
/// its intensity, the moon's disc along the way to the sun, the fog's colour, cap and zenith.
/// `sun` is the way the sun's light travels, in the game's axes. The zenith is given as the .arl
/// has it (39.8 in the Fade): taken as radians it fogged the Fade's dome far too little against
/// the game's (seen side by side through Eluvian, 2026-10-18), whose sky there is the fog's dull
/// olive nearly to the top. Corrected 2026-10-20: the engine hands the shader radians (0.6946 in
/// elgara-agent's captures of the Fade's sky and clouds draws; dev/SKY.md; the shader's own
/// threshold, 0.0015708, is in radians), and the olive was the missing clouds.
///
/// `value` gives a field as the area's live block holds it after the load
/// ([`LevelLayout::atmosphere`](paragon_assets::LevelLayout::atmosphere): the file's floats, or the 0 the load reads
/// for a float a present AtmoData lacks, `IAreaLayout::ReadAtmosphere` 0x005D00B0) with a script's sets over it, and
/// none for a field the load did not write: an absent AtmoData's, or one the load tests for first. Each default here
/// is what the block holds then, `AtmosphereSky::SetDefaults(0)`'s (0x0055C910).
pub fn sky_params(value: &dyn Fn(&str) -> Option<Vec<f32>>, sun: Vec3) -> DaoSkyParams {
    let one = |name: &str, default: f32| value(name).and_then(|v| v.first().copied()).unwrap_or(default);
    let three = |name: &str, default: Vec3| {
        value(name)
            .filter(|v| v.len() >= 3)
            .map_or(default, |v| Vec3::new(v[0], v[1], v[2]))
    };
    let sun_colour = three("AtmoSunColor", Vec3::ONE) * one("AtmoSunIntensity", 2.0);
    let turbidity = one("AtmoTurbidity", 1.0);
    // No layout gives AtmoHG: `ReadAtmosphere` reads no such field, so `phaseEccentricity` stays `SetDefaults`'s -0.5
    // (elgara-agent's captures of the Fade's sky and clouds draws read c0 = (1.25, -1, ...), a g of -0.5) until a
    // script's `SetAtmosphere` id 10 writes it.
    let g = one("AtmoHG", -0.5);
    let rayleigh = Vec3::new(6.95e-6, 1.18e-5, 2.44e-5) * one("AtmoRayleighMultiplier", 1.0);
    let inverse_wavelength = Vec3::new(1_538_461.5, 1_754_386.0, 2_105_263.2);
    let c = (6.544 * turbidity - 6.51) * 1e-17;
    let pi = std::f32::consts::PI;
    let mie = inverse_wavelength
        * inverse_wavelength
        * (one("AtmoMieMultiplier", 1.0) * 0.67 * 0.434 * c * 4.0 * pi * pi * pi);
    let params = [
        Vec4::new(
            1.0 + g * g,
            2.0 * g,
            one("AtmoEarthReflectance", 1.0),
            one("AtmoDistanceMultiplier", 1.0),
        ),
        (rayleigh + mie).extend(sun_colour.x),
        (mie * ((1.0 - g * g) / (4.0 * pi))).extend(sun_colour.y),
        (rayleigh * (3.0 / (16.0 * pi))).extend(sun_colour.z),
        Vec4::new(one("MoonAlpha", 0.0), 0.0, 0.0, 0.0),
    ];
    // The disc: L the way to the sun, R = normalize(z x L), U = L x R, turned about L by the
    // moon's rotation, over its scale.
    let sun = sun.normalize_or(Vec3::NEG_Z);
    let toward = -sun;
    let right = Vec3::Z.cross(toward).normalize_or(Vec3::X);
    let up = toward.cross(right);
    let angle = one("MoonRotation", 0.0);
    let (s, co) = angle.sin_cos();
    let (right, up) = (right * co - up * s, up * co + right * s);
    let scale = one("MoonScale", 10.0).max(1e-3);
    let fog_colour = crate::render::frame_space::sanitize_fog_rgb(three("AtmoFogColor", Vec3::ONE));
    DaoSkyParams {
        params,
        disc_right: right.extend(scale),
        disc_up: up.extend(scale),
        disc_toward: toward.extend(0.0),
        sun_direction: sun.extend(1.0),
        fog_colour: fog_colour.extend(1.0),
        fog: Vec4::new(
            1.0 - one("AtmoFogCap", 1.0),
            0.0,
            one("AtmoFogZenith", 0.0).to_radians(),
            SKY_SCALE,
        ),
    }
}

/// Sky.mat's "Sky" semantic, Sky.vsh and Sky.psh: a level's sky dome.
#[derive(Asset, TypePath, AsBindGroup, Clone, Debug)]
#[bind_group_data(Draw)]
pub struct DaoSky {
    #[uniform(0)]
    pub params: DaoSkyParams,
    #[texture(1)]
    #[sampler(2)]
    pub disc: Handle<Image>,
    /// Its draw group's bias ([`order_bias`]), strictly before [`DaoClouds`] so the sky renders under the clouds and
    /// every transparent surface/effect.
    pub order: f32,
    /// Its pass's render state (`render::state::draw`).
    pub state: Draw,
}

draw_state!(DaoSky);

impl Material for DaoSky {
    fn fragment_shader() -> ShaderRef {
        "embedded://paragon_engine/render/shaders/dao_sky.wesl".into()
    }

    /// Sky.sta disables depth writes; skip Bevy's default depth prepass so the dome never writes occluder depth.
    fn enable_prepass() -> bool {
        false
    }

    /// Sky.sta disables depth writes, so `state_pipeline!` routes the dome into `Transparent3d`. Bias it into the
    /// `SkyDome` group (just ahead of `DaoClouds`) so it never sorts at `eye_key = 0` over clouds, water, or VFX.
    fn depth_bias(&self) -> f32 {
        self.order
    }

    // Sky.sta: no culling (the dome is seen from inside), depth tested and not written.
    state_pipeline!();
}

/// The uniform block of [`DaoClouds`], laid out as `shaders/dao_clouds.wesl`'s `DaoClouds`.
#[derive(ShaderType, Clone, Copy, Debug, Default, PartialEq)]
pub struct DaoCloudsParams {
    /// The area's sky as the sky dome has it (the scattering, the sun's way, the fog).
    pub sky: DaoSkyParams,
    /// mml_vCloudParams[0..3]: (density, sharpness, depth, range 1), (colour, range 2), and
    /// `atmosphere->v160` (rotated celestial disc up axis used by `FadeClouds.vsh`).
    pub cloud: [Vec4; 3],
    /// x mml_fOpacityMultiplier, y 1.0 for `FadeClouds` / 0.0 for `Clouds`.
    pub opacity: Vec4,
}

/// The clouds' constants from a level's clouds (its .arl's CloudData, as dao/core/Sky.h names the
/// values), with `AtmosphereSky::Recompute` (0x0055BFA0) for `cloud[2]` (`v160`). `value` is [`sky_params`]'s: none
/// for every cloud value only where the layout has no CloudData, and the defaults here are then
/// `AtmosphereSky::SetDefaults(0)`'s (0x0055C910); a present CloudData's missing value comes as the 0 the load reads
/// (`IAreaLayout::ReadAtmosphere` 0x005D00B0).
pub fn clouds_params(value: &dyn Fn(&str) -> Option<Vec<f32>>, sky: DaoSkyParams) -> DaoCloudsParams {
    let one = |name: &str, default: f32| value(name).and_then(|v| v.first().copied()).unwrap_or(default);
    let colour = value("CloudColor")
        .filter(|v| v.len() >= 3)
        .map_or(Vec3::ONE, |v| Vec3::new(v[0], v[1], v[2]));
    let tilt_axis = sky.disc_up.truncate().normalize_or(Vec3::Y).extend(1.0);
    DaoCloudsParams {
        sky,
        cloud: [
            Vec4::new(
                one("CloudDensity", 1.0),
                one("CloudSharpness", 0.2),
                one("CloudDepth", -120.0),
                one("CloudRangeMultiplier1", 2.0),
            ),
            colour.extend(one("CloudRangeMultiplier2", 2.0)),
            tilt_axis,
        ],
        opacity: Vec4::new(1.0, 0.0, 0.0, 0.0),
    }
}

/// Clouds.mat's "Clouds" semantic, Clouds.vsh and Clouds.psh: the clouds of a level's sky dome,
/// blended over the sky. Drawn under its pass's render state (Clouds.sta, `render/state.rs`).
#[derive(Asset, TypePath, AsBindGroup, Clone, Debug)]
#[bind_group_data(Draw)]
pub struct DaoClouds {
    #[uniform(0)]
    pub params: DaoCloudsParams,
    /// smpSkyTextureA, s0.
    #[texture(1)]
    #[sampler(2)]
    pub texture_a: Handle<Image>,
    /// smpSkyTextureB, s1.
    #[texture(3)]
    #[sampler(4)]
    pub texture_b: Handle<Image>,
    /// smpPerlinNoise, s2.
    #[texture(5)]
    #[sampler(6)]
    pub perlin: Handle<Image>,
    /// Its draw group's bias ([`order_bias`]).
    pub order: f32,
    /// Its pass's render state, mapped (`render::state::draw`).
    pub state: crate::render::state::Draw,
}

draw_state!(DaoClouds);

impl Material for DaoClouds {
    fn vertex_shader() -> ShaderRef {
        Self::fragment_shader()
    }

    fn fragment_shader() -> ShaderRef {
        "embedded://paragon_engine/render/shaders/dao_clouds.wesl".into()
    }

    fn enable_prepass() -> bool {
        false
    }

    /// Clouds.sta: SRCALPHA, INVSRCALPHA.
    fn alpha_mode(&self) -> AlphaMode {
        self.state.alpha_mode()
    }

    /// The dome's draws are the `SkyDome` group's, before every other blended one ([`order_bias`]).
    fn depth_bias(&self) -> f32 {
        self.order
    }

    // Clouds.sta, as the state file says it (`render/state.rs`): SRCALPHA over INVSRCALPHA, no culling, depth tested
    // and not written. Its blend has no separate alpha (SEPARATEALPHABLENDENABLE 0 and the colour write mask 15 in
    // elgara-agent's capture of the draw in Redcliffe), so the frame's alpha, which the bloom's mask reads where da_dof
    // ran, is blended by the colour's factors: 1 - a + a^2 over the sky (DAOLib dev/FRAME_EFFECTS.md), where Bevy's
    // blend keeps 1.
    state_pipeline!(specialize);
}
