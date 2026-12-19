//! The area camera's projection as the game builds it, the pixel-aspect factor, and the cursor's pick as the segment
//! the game casts (`Renderer::PerspectiveCamera`, DAOLib's read of the renderer's cameras).
//!
//! - **The projection** (`BuildProjection` 0x00A25AD0, the builder 0x004D3A60): the stored field of view is the whole
//!   vertical angle; with `c = 1 / tan(fov / 2)`, m00 = c / (aspect x factor), m11 = c, m22 = far / (near - far), m23 =
//!   near x far / (near - far), m32 = -1: right-handed, looking down -Z, depth 0 at the near plane and 1 at the far
//!   one. Bevy builds its own from the camera's `PerspectiveProjection` (the same angle and aspect; reversed depth and
//!   no far plane, which the picture does not show); the tests hold the game's matrix to check the pick against.
//! - **The pixel-aspect factor** (`GetAspectCorrection` 0x00A25AA0, the driver's +0x7368, set by
//!   `UpdateAspectCorrection` 0x0086A500): multiplies the aspect only, never the angle, in the projection (0x00A25AF7),
//!   the frustum corners (0x00A25D77) and the screen ray (0x00A263C5); the area's camera only (the portraits' and the
//!   paperdoll's have it off). 1.0 in a window and at the native mode; (display w/h) / (back buffer w/h) in a
//!   fullscreen mode the display stretches, when that is over 5 per cent from 1 and `DisableAspectRatioCorrection`
//!   is 0. [`update_pixel_aspect`] maintains [`PixelAspect`] from the primary monitor desktop mode
//!   ([`DesktopDisplaySize`]), the primary window's mode and physical size, and
//!   `VideoOptions.DisableAspectRatioCorrection`; [`apply_pixel_aspect`] multiplies only the area camera's
//!   `PerspectiveProjection::aspect_ratio` after Bevy's `camera_system` and before frustum updates, and
//!   [`cursor_segment`] applies it once over the viewport's plain aspect. The tree culler (which reads the plain
//!   aspect, 0x00A24404) needs none.
//! - **The pick is a segment** (`SceneCamera::ScreenPointToRay` 0x00537870, thunk of `UnprojectScreenPoint`
//!   0x00A262D0): a pixel to `nx = 2x / w - 1`, `ny = 1 - 2y / h`, the near point at `(nx, ny)` scaled by `d tan(fov /
//!   2)` (x also by the aspect and the factor) at `d` = the near plane, z = -d, and the far one likewise at the far
//!   plane, each through the camera's world matrix. A near or far of exactly 0 is replaced by 0.1
//!   (0x00A2635B-0x00A26395). The area's near and far are 0.15 and 4000 (render-30), so nothing beyond 4000 m is met.

mod clip;
mod screen;
#[cfg(test)]
mod tests;

pub use clip::{AREA_FAR, SceneClip, SplitBlend, apply_clip, apply_pixel_aspect, frame_update_split_blend};
pub use screen::{AspectCorrectionOption, DesktopDisplaySize, PixelAspect, Segment, cursor_segment};
pub(crate) use screen::{capture_desktop_display_size, is_object_on_screen, project_to_screen, update_pixel_aspect};
