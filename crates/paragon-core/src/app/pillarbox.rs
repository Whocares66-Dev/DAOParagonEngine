//! The 16:9 pillarbox of conversations and cutscenes: on a window wider than 16:9, entering either mode gives the
//! area's camera and every interface movie a centred 16:9 rectangle, and leaving gives them the whole window back
//! (IGraphicsInternal slots 63 and 64, 0x005273B0 and 0x005274C0, called by GameModeDialog::Enter 0x0068FE4C and Leave
//! 0x0069110D, GameModeCutscene::Enter 0x006929B6 and Leave 0x006924A0). On a narrower window nothing changes.
//!
//! The rectangle ([`crate::app::screenshot::rectangle`]) is worked out once, on entering. A resize inside the mode
//! gives the camera the whole window and leaves the interface where it was, as slot 17 (0x00527A70) does.

use crate::app::screenshot::{Rectangle, rectangle};

/// Where the camera and the interface are drawn.
#[derive(Default, Debug, Clone, PartialEq)]
pub struct Pillarbox {
    /// In a conversation or a cutscene.
    in_mode: bool,
    /// The window's size last seen.
    window: (u32, u32),
    /// The camera's rectangle, when it isn't given the whole window.
    pub camera: Option<Rectangle>,
    /// The interface's rectangle (ScaleformRenderer +0x24..+0x34), when it isn't given the whole window.
    interface: Option<Rectangle>,
    /// The camera's aspect (PerspectiveCamera +0x144), once it has been given a viewport with a size.
    aspect: Option<f32>,
}

impl Pillarbox {
    /// The modes and the window, this frame.
    pub fn step(&mut self, in_mode: bool, window: (u32, u32)) {
        if in_mode != self.in_mode {
            self.camera = if in_mode { rectangle(window.0, window.1) } else { None };
            self.interface = self.camera;
        } else if window != self.window {
            self.camera = None;
            // Resize (0x00527A70..0x00527ABC) never writes ScaleformRenderer's fixed viewport. Even a rectangle
            // extending past the new window survives: clipping belongs to the renderer, not this stored layout.
        }
        self.in_mode = in_mode;
        self.window = window;
        // Each of the three gives the camera its viewport through 0x00A25A10; the same one again changes nothing.
        let (width, height) = self.camera.map_or(window, |r| (r.width, r.height));
        self.set_viewport(width, height);
    }

    /// The interface's rectangle in a window of `window`'s size: `(x, (width, height))`. ResizeView 0x005111B0 takes it
    /// in place of the screen's, for the view's place and for the size its scale below 1024x768 is worked from.
    pub fn interface(&self, window: (u32, u32)) -> (u32, (u32, u32)) {
        self.interface.map_or((0, window), |r| (r.x, (r.width, r.height)))
    }

    /// `Renderer::PerspectiveCamera::SetViewport` (0x00A25A10): a viewport with no width or no height is not taken, and
    /// the camera keeps the aspect it had (0x00A25A19, 0x00A25A21); any other gives it its width over its height, the
    /// two whole numbers divided and rounded once (0x00A25A36..0x00A25A42).
    ///
    /// The rectangle itself (ICameraInternal::SetViewport 0x004655B0, at 0x00A25A31) is the host's camera's viewport,
    /// which it sets from [`Pillarbox::camera`]; the projection's dirty flag (+0x30, 0x00A25A3A) has no counterpart,
    /// the cut's and the conversation's cameras writing their field of view from the aspect every frame.
    fn set_viewport(&mut self, width: u32, height: u32) {
        if width != 0 && height != 0 {
            self.aspect = Some((f64::from(width) / f64::from(height)) as f32);
        }
    }

    /// The camera's aspect (PerspectiveCamera +0x144) as `set_viewport` last gave it; none until the window has had a
    /// size. A cut's and a conversation's fields of view divide by it (slot 7 of the camera, 0x007CDCEE).
    pub fn aspect(&self) -> Option<f32> {
        self.aspect
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// BeginPillarbox writes the fixed layout at 0x0052746E..0x00527497. Resize writes only the window and camera
    /// (0x00527A82..0x00527AA8), even while minimized; EndPillarbox alone clears the fixed-layout byte (0x00527500).
    #[test]
    fn resize_0x00527a70_keeps_the_fixed_interface_through_shrink_and_restore() {
        let mut p = Pillarbox::default();
        p.step(true, (2560, 1080));
        for window in [(1280, 720), (0, 0), (2560, 1080)] {
            p.step(true, window);
            assert_eq!(p.camera, None);
            assert_eq!(p.interface(window), (320, (1920, 1080)));
        }
        p.step(false, (1280, 720));
        assert_eq!(p.interface((1280, 720)), (0, (1280, 720)));
        p.step(true, (3440, 1440));
        assert_eq!(p.interface((3440, 1440)), (440, (2560, 1440)));
    }

    /// The camera's aspect for a viewport, the two whole numbers divided and rounded once (0x00A25A36..0x00A25A42).
    fn ratio(width: u32, height: u32) -> f32 {
        (f64::from(width) / f64::from(height)) as f32
    }

    /// Scenarios of frames, each frame (in a conversation or a cutscene, the window) then what the interface and the
    /// camera are given after it: entering on a window wider than 16:9 gives both the rectangle, worked out afresh on
    /// each entering, from the window's size that frame; at 16:9 or narrower nothing changes; leaving gives both the
    /// whole window from that frame on. A resize inside the mode gives the camera the whole new window and keeps the
    /// interface's rectangle. A viewport with no width or no height keeps the camera's aspect, so a
    /// window gone to no size keeps the last aspect until it has one again. The movies' views take `interface` every
    /// frame (gui.rs), so they lie in the rectangle from the frame it is set, and in the whole window from the frame
    /// it is left.
    #[test]
    fn the_pillarbox_follows_the_mode_and_the_window_frame_by_frame() {
        type Frame = (bool, (u32, u32), (u32, (u32, u32)), Option<f32>);
        let wide: (u32, u32) = (2560, 1080);
        let boxed = (320, (1920, 1080));
        let laptop = (1366, 768);
        let ultra = (3440, 1440);
        let scenarios: [&[Frame]; 14] = [
            &[
                (false, wide, (0, wide), Some(ratio(2560, 1080))),
                (true, wide, boxed, Some(ratio(1920, 1080))),
            ],
            &[(true, ultra, (440, (2560, 1440)), Some(ratio(2560, 1440)))],
            &[(true, laptop, (1, (1365, 768)), Some(ratio(1365, 768)))],
            &[
                (true, wide, boxed, Some(ratio(1920, 1080))),
                (false, wide, (0, wide), Some(ratio(2560, 1080))),
            ],
            &[
                (true, laptop, (1, (1365, 768)), Some(ratio(1365, 768))),
                (false, laptop, (0, laptop), Some(ratio(1366, 768))),
                (false, laptop, (0, laptop), Some(ratio(1366, 768))),
            ],
            &[
                (true, wide, boxed, Some(ratio(1920, 1080))),
                (false, wide, (0, wide), Some(ratio(2560, 1080))),
                (false, ultra, (0, ultra), Some(ratio(3440, 1440))),
                (true, ultra, (440, (2560, 1440)), Some(ratio(2560, 1440))),
            ],
            &[
                (true, (1920, 1080), (0, (1920, 1080)), Some(ratio(1920, 1080))),
                (false, (1920, 1080), (0, (1920, 1080)), Some(ratio(1920, 1080))),
            ],
            &[(false, wide, (0, wide), Some(ratio(2560, 1080)))],
            &[
                (true, wide, boxed, Some(ratio(1920, 1080))),
                (true, (2600, 1080), boxed, Some(ratio(2600, 1080))),
                (true, (2600, 1080), boxed, Some(ratio(2600, 1080))),
                (true, (2600, 1200), boxed, Some(ratio(2600, 1200))),
            ],
            &[
                (true, wide, boxed, Some(ratio(1920, 1080))),
                (true, (2600, 1080), boxed, Some(ratio(2600, 1080))),
                (false, (2600, 1080), (0, (2600, 1080)), Some(ratio(2600, 1080))),
            ],
            &[
                (false, (1920, 1080), (0, (1920, 1080)), Some(ratio(1920, 1080))),
                (false, wide, (0, wide), Some(ratio(2560, 1080))),
                (true, wide, boxed, Some(ratio(1920, 1080))),
            ],
            &[
                (false, (1920, 1080), (0, (1920, 1080)), Some(ratio(1920, 1080))),
                (true, ultra, (440, (2560, 1440)), Some(ratio(2560, 1440))),
            ],
            &[
                (false, (1600, 1000), (0, (1600, 1000)), Some(1.6)),
                (false, (0, 1000), (0, (0, 1000)), Some(1.6)),
                (false, (1600, 0), (0, (1600, 0)), Some(1.6)),
                (false, ultra, (0, ultra), Some(ratio(3440, 1440))),
            ],
            &[
                (true, wide, boxed, Some(ratio(1920, 1080))),
                (true, (2560, 0), boxed, Some(ratio(1920, 1080))),
                (false, (2560, 0), (0, (2560, 0)), Some(ratio(1920, 1080))),
                (false, wide, (0, wide), Some(ratio(2560, 1080))),
            ],
        ];
        for (i, frames) in scenarios.into_iter().enumerate() {
            let mut p = Pillarbox::default();
            for &(in_mode, window, interface, aspect) in frames {
                p.step(in_mode, window);
                assert_eq!(p.interface(window), interface, "scenario {i}: {in_mode} {window:?}");
                assert_eq!(p.aspect(), aspect, "scenario {i}: {in_mode} {window:?}");
            }
        }
    }

    /// No rectangle for a window with no height, nor at 16:9: the camera and the interface keep the whole window.
    #[test]
    fn no_rectangle_at_zero_height_or_at_sixteen_nine() {
        assert_eq!(rectangle(1920, 0), None);
        let mut p = Pillarbox::default();
        assert_eq!(p.interface((1366, 768)), (0, (1366, 768)));
        p.step(true, (1920, 0));
        assert_eq!(p.interface((1920, 0)), (0, (1920, 0)));
        assert_eq!(p.aspect(), None);
        p.step(false, (1920, 1080));
        p.step(true, (1920, 1080));
        assert_eq!(p.camera, None);
        assert_eq!(p.interface((1920, 1080)), (0, (1920, 1080)));
    }
}
