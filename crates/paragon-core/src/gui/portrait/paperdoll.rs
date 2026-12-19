//! Camera framing for the full paperdoll figure.

use crate::math::angle::degrees_to_radians;

/// The camera's vertical view in degrees outside character creation (`s_fovOutsideChargen` 0x00C0FD78).
pub const FOV: f32 = 40.0;

/// The near plane `UpdateCamera` (0x007B38A0) gives its scene's camera in the paperdoll's mode 0, metres (the float at
/// 0x00AE7BD8, the first of the two handed to the camera's slot +0x18 at 0x007B41A8).
pub const NEAR: f32 = 0.1;

/// The far plane given with [`NEAR`], metres (the float at 0x00B219B4, `FLD` at 0x007B418D).
pub const FAR: f32 = 200.0;

/// The margin over the distance that fits the subject (`s_fitMargin` 0x00C0FD64).
const FIT_MARGIN: f32 = 1.1;

/// Width-fit margin added when `apr_base.ModelRace` is `"C"` (`UpdateCamera` 0x007B38A0).
const WIDTH_FIT_MARGIN: f32 = 0.4;

/// The subject's height is the appearance's `Height` times this (`UpdateCamera` 0x007B38A0, the double at 0x00AFEDB0,
/// FMUL at 0x007B3C36).
const SUBJECT_SCALE: f32 = 1.1;

/// Shale's subject height (`s_shaleSubjectHeight` 0x00B219C0).
const SHALE_SUBJECT_HEIGHT: f32 = 2.1;

/// The offset the look point takes for Shale (0x00B0839C).
const SHALE_OFFSET: f32 = -0.1;

/// The subject height of appearance type 0xE (0x00B219BC).
const TYPE_E_SUBJECT_HEIGHT: f32 = 3.8;

/// What `GUIPaperdoll::UpdateCamera` (0x007B38A0, preset 0, outside creation) works out of the subject: half its height
/// (the look point's height over the feet), the look point's own offset, and the camera's distance from it: half the
/// height over the tangent of half the field of view, times the fit margin, plus half the root model's bounding-box
/// depth (`GetWorldBoundingBoxCorners` 0x00543010: the `y` extent between `(Mx, My, Mz)` and `(Mx, my, Mz)`), raised
/// when `apr_base.ModelRace` is `"C"` to fit its `xy` diagonal `width` within the horizontal view (`aspect * FOV`) plus
/// `width * WIDTH_FIT_MARGIN`. Shale and appearance `0xE` use their fixed subject heights without box extents, and
/// part-assembled `P` models pass zero extents so the figure keeps its 85% inventory framing.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Framing {
    pub half: f32,
    pub offset: f32,
    pub distance: f32,
}

pub fn framing(
    appearance_height: f32,
    shale: bool,
    type_e: bool,
    depth: f32,
    width: f32,
    race_c: bool,
    aspect: f32,
) -> Framing {
    let (subject, offset, depth, width) = if shale {
        (SHALE_SUBJECT_HEIGHT, SHALE_OFFSET, 0.0, 0.0)
    } else if type_e {
        (TYPE_E_SUBJECT_HEIGHT, 0.0, 0.0, 0.0)
    } else {
        (appearance_height * SUBJECT_SCALE, 0.0, depth, width)
    };
    let half = subject * 0.5;
    let mut distance = fit_distance(half, FOV) + depth * 0.5;
    if race_c && width > 0.0 && aspect > 0.0 {
        let width_distance = (width * 0.5) / (degrees_to_radians(aspect * FOV) * 0.5).tan() + width * WIDTH_FIT_MARGIN;
        distance = distance.max(width_distance);
    }
    Framing { half, offset, distance }
}

/// The distance that fits half a subject's height in a vertical view of `fov` degrees (`UpdateCamera` 0x007B38A0): the
/// view is made radians there, by the double at 0x00AF14C0 (`FMUL` at 0x007B3CB5), and halved (the double 0.5 at
/// 0x00AE70F8); the half height over that angle's tangent, times the fit margin (`FMUL` by `s_fitMargin` at
/// 0x007B3CE5).
pub fn fit_distance(half: f32, fov: f32) -> f32 {
    half / (degrees_to_radians(fov) * 0.5).tan() * FIT_MARGIN
}

/// The height `SizeFromAprBase` (0x00748A40) starts from where the apr_base row has none: 0x3FE66666.
pub const DEFAULT_APPEARANCE_HEIGHT: f32 = 1.8;

#[cfg(test)]
#[path = "paperdoll_tests.rs"]
mod tests;
