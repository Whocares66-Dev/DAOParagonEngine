//! Per-stage texture sampler state.

use bevy::image::{ImageAddressMode, ImageFilterMode, ImageSamplerBorderColor, ImageSamplerDescriptor};

// `sta::SamplerType`, a stage's sampler states in the engine's order (0x004F9DE0).
const SAMP_ADDRESS_U: usize = 0;
const SAMP_ADDRESS_V: usize = 1;
const SAMP_ADDRESS_W: usize = 2;
const SAMP_MAG_FILTER: usize = 3;
const SAMP_MIN_FILTER: usize = 4;
const SAMP_MIP_FILTER: usize = 5;
const SAMP_BORDER_COLOR: usize = 11;

// `sta::SamplerValue`, the engine's codes of the sampler values (0x004F9F10).
const TEXADD_WRAP: u32 = 0;
const TEXADD_MIRROR: u32 = 1;
const TEXADD_CLAMP: u32 = 2;
const TEXADD_BORDER: u32 = 3;
const TEXADD_MIRROR_ONCE: u32 = 4;
const TEXFILT_NONE: u32 = 5;
const TEXFILT_POINT: u32 = 6;
const TEXFILT_LINEAR: u32 = 7;
const TEXFILT_ANISOTROPIC: u32 = 8;

/// BORDERCOLOR's opaque white and opaque black, as Direct3D 9's ARGB words: the shadow maps' 4294967295 in every lit
/// family's state; Sky.sta's smpCelestialBody is 0, transparent black.
const BORDER_OPAQUE_WHITE: u32 = 0xFFFF_FFFF;
const BORDER_OPAQUE_BLACK: u32 = 0xFF00_0000;

/// A texture's sampler as its pass sets it, in the engine's codes: the addressing in U, V and W, the three filters and
/// the border colour. A type nothing sets keeps what the device's state cache was reset to (`D3DStateCache::Reset`,
/// 0x0086F550: every sampler wrapped, point-filtered, no mip filter, border colour 0), though DefaultState.sta, under
/// every pass, sets the addressing and filters of all 16 stages.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Sampler {
    address: [u32; 3],
    mag: u32,
    min: u32,
    mip: u32,
    border: u32,
}

impl Sampler {
    /// DefaultState.sta's stages 0 to 9: linear in min, mag and mip, wrapped in U, V and W. What a pass binds a texture
    /// its pixel shader does not sample with (Paragon's ports bind each family's textures whatever the shader at the
    /// detail level samples), and what a picture of no pass is read with.
    pub const LINEAR_WRAP: Self = Self {
        address: [TEXADD_WRAP; 3],
        mag: TEXFILT_LINEAR,
        min: TEXFILT_LINEAR,
        mip: TEXFILT_LINEAR,
        border: 0,
    };

    /// Linear and clamped: what every lit family's state gives smpLightmap (DAMshOpqe1S.sta and its kin,
    /// DATerrain.sta), for the lightmaps Bevy's own `Lightmap` reads, which no pass of the game's draws.
    pub const LINEAR_CLAMP: Self = Self {
        address: [TEXADD_CLAMP; 3],
        ..Self::LINEAR_WRAP
    };

    /// The sampler a pass gives one of its textures (the shim's `TextureSampler`: the unit's states as the pass's state
    /// sets them), each type it leaves unset at the device's reset value (0x0086F550).
    pub fn of(states: &[Option<u32>; paragon_assets::SAMPLER_STATE_COUNT]) -> Self {
        let axis = |at: usize| states[at].unwrap_or(TEXADD_WRAP);
        Self {
            address: [axis(SAMP_ADDRESS_U), axis(SAMP_ADDRESS_V), axis(SAMP_ADDRESS_W)],
            mag: states[SAMP_MAG_FILTER].unwrap_or(TEXFILT_POINT),
            min: states[SAMP_MIN_FILTER].unwrap_or(TEXFILT_POINT),
            mip: states[SAMP_MIP_FILTER].unwrap_or(TEXFILT_NONE),
            border: states[SAMP_BORDER_COLOR].unwrap_or(0),
        }
    }

    /// The sampler as Bevy's `Image` holds it. wgpu requires linear min, mag and mip filters for anisotropy.
    /// A mip filter of TEXFILT_NONE still restricts sampling to the largest mip.
    pub fn descriptor(self) -> ImageSamplerDescriptor {
        let [u, v, w] = self.address.map(address_mode);
        let bordered = self.address.contains(&TEXADD_BORDER);
        let mut descriptor = ImageSamplerDescriptor {
            address_mode_u: u,
            address_mode_v: v,
            address_mode_w: w,
            mag_filter: filter(self.mag),
            min_filter: filter(self.min),
            mipmap_filter: filter(self.mip),
            lod_max_clamp: if self.mip == TEXFILT_NONE {
                0.0
            } else {
                ImageSamplerDescriptor::default().lod_max_clamp
            },
            border_color: bordered.then(|| border_colour(self.border)),
            ..ImageSamplerDescriptor::default()
        };
        if [self.mag, self.min, self.mip].contains(&TEXFILT_ANISOTROPIC) {
            descriptor.set_anisotropic_filter(16);
        }
        descriptor
    }
}

/// SAMP_ADDRESSU, V and W. TEXADD_MIRRORONCE (mirrored once about 0, then clamped) has no wgpu mode and no shipped
/// state names it (states.erf's 178 files): within -1 to 1, where it differs from the clamp, it mirrors as MirrorRepeat
/// does.
fn address_mode(code: u32) -> ImageAddressMode {
    match code {
        TEXADD_MIRROR | TEXADD_MIRROR_ONCE => ImageAddressMode::MirrorRepeat,
        TEXADD_CLAMP => ImageAddressMode::ClampToEdge,
        TEXADD_BORDER => ImageAddressMode::ClampToBorder,
        _ => ImageAddressMode::Repeat,
    }
}

/// SAMP_MAGFILTER, MINFILTER and MIPFILTER: TEXFILT_POINT and TEXFILT_NONE nearest, the other filter modes
/// (LINEAR, PYRAMIDALQUAD, GAUSSIANQUAD) linear. NONE is no filter only as a mip filter
/// ([`Sampler::descriptor`] clamps the level); as a min or mag filter (BSSRDFBlur.sta's stage 0) Direct3D 9 takes it as
/// point.
fn filter(code: u32) -> ImageFilterMode {
    match code {
        TEXFILT_NONE | TEXFILT_POINT => ImageFilterMode::Nearest,
        _ => ImageFilterMode::Linear,
    }
}

/// SAMP_BORDERCOLOR, an ARGB word, as one of the colours wgpu borders with: the install names 0xFFFFFFFF and 0 only.
fn border_colour(argb: u32) -> ImageSamplerBorderColor {
    match argb {
        BORDER_OPAQUE_WHITE => ImageSamplerBorderColor::OpaqueWhite,
        BORDER_OPAQUE_BLACK => ImageSamplerBorderColor::OpaqueBlack,
        _ => ImageSamplerBorderColor::TransparentBlack,
    }
}

#[cfg(test)]
mod sampler_tests {
    use super::*;

    fn states(set: &[(usize, u32)]) -> [Option<u32>; paragon_assets::SAMPLER_STATE_COUNT] {
        let mut states = [None; paragon_assets::SAMPLER_STATE_COUNT];
        for &(at, value) in set {
            states[at] = Some(value);
        }
        states
    }

    /// DAMshOpqe1S.sta's smpFresnelMask: POINT in min and mag, mip filter NONE, CLAMP in U and V; W, which it leaves,
    /// wrapped as the reset leaves it (0x0086F550).
    #[test]
    fn damshopqe1s_fresnel_mask_is_point_unmipped_and_clamped() {
        let fresnel = Sampler::of(&states(&[
            (SAMP_MIN_FILTER, TEXFILT_POINT),
            (SAMP_MAG_FILTER, TEXFILT_POINT),
            (SAMP_MIP_FILTER, TEXFILT_NONE),
            (SAMP_ADDRESS_U, TEXADD_CLAMP),
            (SAMP_ADDRESS_V, TEXADD_CLAMP),
        ]));
        let d = fresnel.descriptor();
        assert_eq!(
            (d.mag_filter, d.min_filter),
            (ImageFilterMode::Nearest, ImageFilterMode::Nearest)
        );
        assert_eq!(
            d.lod_max_clamp, 0.0,
            "a mip filter of NONE reads the largest picture alone"
        );
        assert_eq!(d.address_mode_u, ImageAddressMode::ClampToEdge);
        assert_eq!(d.address_mode_v, ImageAddressMode::ClampToEdge);
        assert_eq!(d.address_mode_w, ImageAddressMode::Repeat);
        assert_eq!(d.border_color, None);
        assert_eq!(d.anisotropy_clamp, 1);
    }

    /// D3DStateCache::Reset (0x0086F550): a sampler no state sets is wrapped, point-filtered, with no mip filter.
    #[test]
    fn d3d_state_cache_reset_0x0086f550_leaves_a_sampler_point_unmipped_and_wrapped() {
        let d = Sampler::of(&states(&[])).descriptor();
        assert_eq!(
            (d.mag_filter, d.min_filter),
            (ImageFilterMode::Nearest, ImageFilterMode::Nearest)
        );
        assert_eq!(d.lod_max_clamp, 0.0);
        let modes = [d.address_mode_u, d.address_mode_v, d.address_mode_w];
        assert_eq!(modes, [ImageAddressMode::Repeat; 3]);
    }

    /// Sky.sta's smpCelestialBody: BORDER in U and V with border colour 0, transparent black, so the moon's picture
    /// ends at its edge; the shadow maps' BORDER is opaque white.
    #[test]
    fn sky_celestial_body_borders_transparent_and_the_shadow_maps_white() {
        let celestial_body = Sampler::of(&states(&[
            (SAMP_ADDRESS_U, TEXADD_BORDER),
            (SAMP_ADDRESS_V, TEXADD_BORDER),
            (SAMP_BORDER_COLOR, 0),
            (SAMP_MIN_FILTER, TEXFILT_LINEAR),
            (SAMP_MAG_FILTER, TEXFILT_LINEAR),
            (SAMP_MIP_FILTER, TEXFILT_LINEAR),
        ]));
        let moon = celestial_body.descriptor();
        assert_eq!(
            (moon.address_mode_u, moon.address_mode_v),
            (ImageAddressMode::ClampToBorder, ImageAddressMode::ClampToBorder)
        );
        assert_eq!(moon.border_color, Some(ImageSamplerBorderColor::TransparentBlack));
        let shadow = Sampler::of(&states(&[
            (SAMP_ADDRESS_U, TEXADD_BORDER),
            (SAMP_BORDER_COLOR, BORDER_OPAQUE_WHITE),
        ]));
        let white = Some(ImageSamplerBorderColor::OpaqueWhite);
        assert_eq!(shadow.descriptor().border_color, white);
    }

    /// DefaultState.sta's stages are linear and mipmapped.
    #[test]
    fn the_default_stages_are_linear_without_anisotropy() {
        for sampler in [Sampler::LINEAR_WRAP, Sampler::LINEAR_CLAMP] {
            let d = sampler.descriptor();
            let filters = [d.mag_filter, d.min_filter, d.mipmap_filter];
            assert_eq!(filters, [ImageFilterMode::Linear; 3]);
            assert!(d.lod_max_clamp > 0.0);
            assert_eq!(d.anisotropy_clamp, 1);
        }
        let wrap = Sampler::LINEAR_WRAP.descriptor();
        assert_eq!(wrap.address_mode_u, ImageAddressMode::Repeat);
        let clamp = Sampler::LINEAR_CLAMP.descriptor();
        assert_eq!(clamp.address_mode_u, ImageAddressMode::ClampToEdge);
    }

    #[test]
    fn anisotropic_stages_use_all_linear_filters_and_a_16x_clamp() {
        for stage in [SAMP_MIN_FILTER, SAMP_MAG_FILTER, SAMP_MIP_FILTER] {
            let d = Sampler::of(&states(&[
                (SAMP_MIN_FILTER, TEXFILT_POINT),
                (SAMP_MAG_FILTER, TEXFILT_POINT),
                (SAMP_MIP_FILTER, TEXFILT_POINT),
                (stage, TEXFILT_ANISOTROPIC),
            ]))
            .descriptor();
            assert_eq!(d.anisotropy_clamp, 16);
            assert_eq!(
                [d.mag_filter, d.min_filter, d.mipmap_filter],
                [ImageFilterMode::Linear; 3]
            );
            assert!(d.lod_max_clamp > 0.0);
        }
    }

    #[test]
    fn an_anisotropic_stage_with_no_mip_filter_keeps_the_base_level_clamp() {
        let anisotropic = Sampler::of(&states(&[(SAMP_MIN_FILTER, TEXFILT_ANISOTROPIC)]));
        let d = anisotropic.descriptor();
        assert_eq!(d.anisotropy_clamp, 16);
        assert_eq!(
            [d.mag_filter, d.min_filter, d.mipmap_filter],
            [ImageFilterMode::Linear; 3]
        );
        assert_eq!(d.lod_max_clamp, 0.0);
    }

    /// TEXADD_MIRROR (PPQuadNoBlendMirror.sta) mirrors.
    #[test]
    fn texadd_mirror_mirrors() {
        let d = Sampler::of(&states(&[(SAMP_ADDRESS_U, TEXADD_MIRROR)])).descriptor();
        assert_eq!(d.address_mode_u, ImageAddressMode::MirrorRepeat);
    }
}
