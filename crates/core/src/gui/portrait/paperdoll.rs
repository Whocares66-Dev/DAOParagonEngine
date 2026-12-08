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
/// height over the tangent of half the field of view, times the fit margin. The model's bounding box
/// (`GetWorldBoundingBoxCorners` 0x00543010, whose half width the engine adds to the distance) is not used: a
/// character's gives none, as the running game's inventory shows (the figure fills 85% of the window, which the formula
/// without the box gives).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Framing {
    pub half: f32,
    pub offset: f32,
    pub distance: f32,
}

pub fn framing(appearance_height: f32, shale: bool, type_e: bool) -> Framing {
    let (subject, offset) = if shale {
        (SHALE_SUBJECT_HEIGHT, SHALE_OFFSET)
    } else if type_e {
        (TYPE_E_SUBJECT_HEIGHT, 0.0)
    } else {
        (appearance_height * SUBJECT_SCALE, 0.0)
    };
    let half = subject * 0.5;
    Framing {
        half,
        offset,
        distance: fit_distance(half, FOV),
    }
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
