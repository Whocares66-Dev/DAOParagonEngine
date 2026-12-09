//! Shader semantics and their original material state.

use super::{Blend, Family, Input, Param, Semantic};
use crate::render::grade::matrix;

use Input::{Curve, EffectMask, Parameter, SaturateMask};
use Param::{F, V};

const fn row(
    material: &'static str,
    name: &'static str,
    entry: &'static str,
    inputs: [Input; 2],
    values: &'static [Param],
) -> Semantic {
    Semantic {
        material,
        name,
        entry,
        family: Family::Frame,
        inputs,
        values,
        blend: Blend::None,
        vertex: None,
    }
}

/// The semantics with a shader: dev/FRAME_EFFECTS.md's tables, each checked against its `.mat.xml` and `.sta.xml`.
pub(crate) const SEMANTICS: &[Semantic] = &[
    row(
        "DABloom",
        "GenerateAppliedLightMask",
        "bloom_mask",
        [Parameter("Decal0"), Input::None],
        &[F("fBrightness"), F("fContrast")],
    ),
    row(
        "GaussianBlur",
        "HBlurBloom",
        "bloom_hblur",
        [Parameter("Decal0"), Input::None],
        &[F("fBlurWidth"), F("fWindowWidth")],
    ),
    row(
        "GaussianBlur",
        "VBlurBloom",
        "bloom_vblur",
        [Parameter("Decal0"), Input::None],
        &[F("fBlurWidth"), F("fWindowHeight")],
    ),
    Semantic {
        blend: Blend::Add,
        ..row(
            "DABloom",
            "FinalComp",
            "bloom_comp",
            [Parameter("LightMaskDecal"), Input::None],
            &[F("fGlowIntensity")],
        )
    },
    row(
        "GaussianBlur",
        "RadialBlur",
        "fade_radial",
        [Parameter("Decal0"), SaturateMask],
        &[F("fBlurSize"), F("fWindowWidth"), F("fWindowHeight")],
    ),
    row(
        "GaussianBlur",
        "FadeDistortion",
        "fade_distort",
        [Parameter("Decal0"), EffectMask],
        &[F("ApplicationTime")],
    ),
    row(
        "GaussianBlur",
        "HBlur",
        "book_hblur",
        [Parameter("Decal0"), Input::None],
        &[F("fBlurWidth"), F("fWindowWidth")],
    ),
    row(
        "GaussianBlur",
        "VBlur",
        "book_vblur",
        [Parameter("Decal0"), Input::None],
        &[F("fBlurWidth"), F("fWindowHeight")],
    ),
    Semantic {
        vertex: Some(hsl_matrix),
        ..row(
            "HSLMatrix",
            "HSLMatrixFade",
            "book_comp",
            [Parameter("Input"), Parameter("Original")],
            &[
                F("fHue"),
                F("fSaturation"),
                F("fBrightness"),
                F("fContrast"),
                F("fDeltaT"),
                F("fTimeToFade"),
                F("fFadeDirection"),
                F("fStartFadeOut"),
            ],
        )
    },
    Semantic {
        vertex: Some(hsl_matrix),
        ..row(
            "HSLMatrix",
            "HSLMatrix",
            "grade",
            [Parameter("Input"), Curve],
            &[F("fHue"), F("fSaturation"), F("fBrightness"), F("fContrast")],
        )
    },
    Semantic {
        blend: Blend::Fade,
        ..row(
            "Fade",
            "LinearFade",
            "color_fade",
            [Input::None, Input::None],
            &[F("fDeltaT"), F("fTimeToFade"), V("vStartColour"), V("vEndColour")],
        )
    },
    Semantic {
        family: Family::Dof,
        ..row(
            "dof",
            "CreateDownsampledCoC",
            "dof_downsample",
            [Parameter("smpCurrentScene"), Input::None],
            &[
                F("fNearFade"),
                F("fFocusDistance"),
                F("fFocalRadius"),
                F("fFocalPlane"),
                F("CameraNear"),
            ],
        )
    },
    Semantic {
        family: Family::Dof,
        ..row(
            "GaussianBlur",
            "HBlurCoC",
            "dof_hblur",
            [Parameter("DownsampledCoC"), Input::None],
            &[F("fBlurWidth"), F("fWindowWidth")],
        )
    },
    Semantic {
        family: Family::Dof,
        ..row(
            "GaussianBlur",
            "VBlurCoC",
            "dof_vblur",
            [Parameter("HorizontalBlur"), Parameter("DownsampledCoC")],
            &[F("fBlurWidth"), F("fWindowHeight")],
        )
    },
    Semantic {
        family: Family::Dof,
        ..row(
            "GaussianBlur",
            "SmallBlur",
            "dof_small",
            [Parameter("Decal0"), Input::None],
            &[F("fBlurWidth"), F("fWindowWidth"), F("fWindowHeight")],
        )
    },
    Semantic {
        family: Family::Dof,
        blend: Blend::Mix,
        ..row(
            "dof",
            "ComposeOnScreenDoF",
            "dof_compose",
            [Parameter("BlurredCoC"), Input::None],
            &[
                F("fFarFade"),
                F("fFocusDistance"),
                F("fFocalRadius"),
                F("fFocalPlane"),
                F("fMaxBlur"),
                F("Debug_RenderBlurRadius"),
                F("CameraNear"),
            ],
        )
    },
];

/// A pass's floats, in the row's order.
pub(super) const SLOTS: usize = 24;

/// HSLMatrix.vsh's rows from fHue, fSaturation, fBrightness and fContrast: slots 8 to 19.
pub(super) fn hsl_matrix(values: &mut [f32; SLOTS]) {
    let rows = matrix(values[0], values[1], values[2], values[3]);
    for (i, row) in rows.iter().enumerate() {
        values[8 + i * 4..12 + i * 4].copy_from_slice(&row.to_array());
    }
}

impl Semantic {
    /// Only the unblended blur/mask stages have compute equivalents.
    pub(super) fn workgroup_size(&self) -> Option<(u32, u32)> {
        if self.blend != Blend::None {
            return None;
        }
        match self.entry {
            "bloom_mask" | "dof_downsample" | "dof_small" => Some((8, 8)),
            "bloom_hblur" | "book_hblur" | "dof_hblur" => Some((64, 1)),
            "bloom_vblur" | "book_vblur" | "dof_vblur" => Some((1, 64)),
            _ => None,
        }
    }
}
