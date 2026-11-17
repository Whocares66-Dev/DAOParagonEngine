//! The 16:9 pillarbox of conversations and cutscenes: on a window wider than 16:9, entering either mode gives the area's
//! camera and every interface movie a centred 16:9 rectangle, and leaving gives them the whole window back
//! (IGraphicsInternal slots 63 and 64, 0x005273B0 and 0x005274C0, called by GameModeDialog::Enter 0x0068FE4C and
//! Leave 0x0069110D, GameModeCutscene::Enter 0x006929B6 and Leave 0x006924A0). On a narrower window nothing changes.
//!
//! The rectangle ([`crate::rendering::screenshot::rectangle`]) is worked out once, on entering. A resize inside the mode gives the
//! camera the whole window and leaves the interface where it was, as slot 17 (0x00527A70) does.

use crate::rendering::screenshot::{Rectangle, rectangle};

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
            self.camera = in_mode.then(|| rectangle(window.0, window.1)).flatten();
            self.interface = self.camera;
        } else if window != self.window {
            self.camera = None;
            // Kept, as slot 17 keeps it; one that no longer fits the window can't be drawn into its frame, where the
            // game's device clips it.
            self.interface = self
                .interface
                .filter(|r| r.x + r.width <= window.0 && r.height <= window.1);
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
    /// which it sets from [`Pillarbox::camera`]; the projection's dirty flag (+0x30, 0x00A25A3A) has no counterpart, the cut's and
    /// the conversation's cameras writing their field of view from the aspect every frame.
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

    #[test]
    fn none_at_zero_height() {
        assert_eq!(rectangle(1920, 0), None);
        let mut p = Pillarbox::default();
        p.step(true, (1920, 0));
        assert_eq!(p.interface((1920, 0)), (0, (1920, 0)));
    }

    #[test]
    fn entering_gives_the_camera_the_rectangle_s_aspect() {
        let mut p = Pillarbox::default();
        p.step(false, (2560, 1080));
        assert_eq!(p.aspect(), Some(2560.0 / 1080.0));
        p.step(true, (2560, 1080));
        assert_eq!(p.aspect(), Some(1920.0 / 1080.0));
    }

    #[test]
    fn entering_gives_the_interface_the_same_rectangle() {
        let mut p = Pillarbox::default();
        p.step(true, (3440, 1440));
        let r = rectangle(3440, 1440).unwrap();
        assert_eq!(p.interface((3440, 1440)), (r.x, (r.width, r.height)));
        assert_eq!(p.aspect(), Some(r.width as f32 / r.height as f32));
    }

    #[test]
    fn the_interface_is_laid_out_in_the_rectangle_from_the_frame_it_is_entered() {
        // The movies' views take `interface` every frame (gui.rs), so they lie in the rectangle as soon as it is set.
        let mut p = Pillarbox::default();
        assert_eq!(p.interface((1366, 768)), (0, (1366, 768)));
        p.step(true, (1366, 768));
        assert_eq!(p.interface((1366, 768)), (1, (1365, 768)));
    }

    #[test]
    fn leaving_gives_the_camera_the_whole_window() {
        let mut p = Pillarbox::default();
        p.step(true, (2560, 1080));
        assert_eq!(p.aspect(), Some(1920.0 / 1080.0));
        p.step(false, (2560, 1080));
        assert_eq!(p.aspect(), Some(2560.0 / 1080.0));
    }

    #[test]
    fn leaving_clears_the_interface_s_rectangle() {
        let mut p = Pillarbox::default();
        p.step(true, (2560, 1080));
        assert_eq!(p.interface((2560, 1080)), (320, (1920, 1080)));
        p.step(false, (2560, 1080));
        assert_eq!(p.interface((2560, 1080)), (0, (2560, 1080)));
    }

    #[test]
    fn the_interface_is_laid_out_over_the_whole_window_from_the_frame_it_is_left() {
        // The movies' views take `interface` every frame (gui.rs): the first frame out of the mode is the window's.
        let mut p = Pillarbox::default();
        p.step(true, (1366, 768));
        assert_eq!(p.interface((1366, 768)), (1, (1365, 768)));
        p.step(false, (1366, 768));
        assert_eq!(p.interface((1366, 768)), (0, (1366, 768)));
        // And stays it while out of the mode.
        p.step(false, (1366, 768));
        assert_eq!(p.interface((1366, 768)), (0, (1366, 768)));
    }

    #[test]
    fn entering_again_works_the_rectangle_out_afresh() {
        let mut p = Pillarbox::default();
        p.step(true, (2560, 1080));
        p.step(false, (2560, 1080));
        p.step(false, (3440, 1440));
        p.step(true, (3440, 1440));
        assert_eq!(p.interface((3440, 1440)), (440, (2560, 1440)));
        assert_eq!(p.aspect(), Some(2560.0 / 1440.0));
    }

    #[test]
    fn leaving_with_no_pillarbox_on_changes_nothing() {
        let mut p = Pillarbox::default();
        p.step(true, (1920, 1080));
        p.step(false, (1920, 1080));
        assert_eq!(p.interface((1920, 1080)), (0, (1920, 1080)));
        assert_eq!(p.aspect(), Some(1920.0 / 1080.0));
        // Never entered at all.
        let mut q = Pillarbox::default();
        q.step(false, (2560, 1080));
        assert_eq!(q.interface((2560, 1080)), (0, (2560, 1080)));
        assert_eq!(q.aspect(), Some(2560.0 / 1080.0));
    }

    #[test]
    fn a_resize_gives_the_camera_the_whole_new_window() {
        let mut p = Pillarbox::default();
        p.step(true, (2560, 1080));
        assert_eq!(p.aspect(), Some(1920.0 / 1080.0));
        p.step(true, (2600, 1080));
        assert_eq!(p.aspect(), Some(2600.0 / 1080.0));
        // And stays the window's while the mode goes on.
        p.step(true, (2600, 1080));
        assert_eq!(p.aspect(), Some(2600.0 / 1080.0));
    }

    #[test]
    fn entering_after_a_resize_works_from_the_new_size() {
        let mut p = Pillarbox::default();
        p.step(false, (1920, 1080));
        p.step(false, (2560, 1080));
        p.step(true, (2560, 1080));
        assert_eq!(p.interface((2560, 1080)), (320, (1920, 1080)));
        // Resized on the very frame the mode is entered: the new size.
        let mut q = Pillarbox::default();
        q.step(false, (1920, 1080));
        q.step(true, (3440, 1440));
        assert_eq!(q.interface((3440, 1440)), (440, (2560, 1440)));
        assert_eq!(q.aspect(), Some(2560.0 / 1440.0));
    }

    #[test]
    fn a_resize_inside_keeps_the_interface_s_rectangle() {
        let mut p = Pillarbox::default();
        p.step(true, (2560, 1080));
        p.step(true, (2600, 1080));
        assert_eq!(p.interface((2600, 1080)), (320, (1920, 1080)));
        p.step(true, (2600, 1200));
        assert_eq!(p.interface((2600, 1200)), (320, (1920, 1080)));
    }

    #[test]
    fn leaving_after_a_resize_inside_gives_the_interface_the_whole_window() {
        let mut p = Pillarbox::default();
        p.step(true, (2560, 1080));
        p.step(true, (2600, 1080));
        p.step(false, (2600, 1080));
        assert_eq!(p.interface((2600, 1080)), (0, (2600, 1080)));
        assert_eq!(p.aspect(), Some(2600.0 / 1080.0));
    }

    #[test]
    fn the_camera_s_aspect_is_its_viewport_s_width_over_its_height_rounded_once() {
        let mut p = Pillarbox::default();
        p.step(false, (1600, 1000));
        assert_eq!(p.aspect(), Some(1.6));
        // The whole window's while there is no pillarbox.
        p.step(false, (3440, 1440));
        assert_eq!(p.aspect(), Some((3440f64 / 1440f64) as f32));
        // The rectangle's while there is one: 1365 wide in a 1366x768 window.
        let mut q = Pillarbox::default();
        q.step(true, (1366, 768));
        assert_eq!(q.aspect(), Some((1365f64 / 768f64) as f32));
    }

    #[test]
    fn a_viewport_with_no_width_keeps_the_camera_s_aspect() {
        let mut p = Pillarbox::default();
        p.step(false, (1600, 1000));
        p.step(false, (0, 1000));
        assert_eq!(p.aspect(), Some(1.6));
    }

    #[test]
    fn a_viewport_with_no_height_keeps_the_camera_s_aspect() {
        let mut p = Pillarbox::default();
        p.step(false, (1600, 1000));
        p.step(false, (1600, 0));
        assert_eq!(p.aspect(), Some(1.6));
    }

    #[test]
    fn a_window_gone_to_no_size_keeps_the_last_aspect_until_it_has_one_again() {
        let mut p = Pillarbox::default();
        p.step(true, (2560, 1080));
        assert_eq!(p.aspect(), Some(1920.0 / 1080.0));
        // Minimised inside the mode: the resize's whole window has no height.
        p.step(true, (2560, 0));
        assert_eq!(p.aspect(), Some(1920.0 / 1080.0));
        // Left while still minimised: the whole window given back has none either.
        p.step(false, (2560, 0));
        assert_eq!(p.aspect(), Some(1920.0 / 1080.0));
        // Restored: the window's.
        p.step(false, (2560, 1080));
        assert_eq!(p.aspect(), Some(2560.0 / 1080.0));
    }

    #[test]
    fn entering_at_sixteen_nine_changes_nothing() {
        let mut p = Pillarbox::default();
        p.step(true, (1920, 1080));
        assert_eq!(p.camera, None);
        assert_eq!(p.interface((1920, 1080)), (0, (1920, 1080)));
    }
}
