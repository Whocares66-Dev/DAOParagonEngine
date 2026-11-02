//! The zoom (issue #26): the controller's setting, the scene's zoom eased toward it, the view switch, a script's pending
//! zoom and the pitch that goes with them.
//!
//! The zoom: the controller's setting z from -1 (tactical) to 1 (close), its scene zoom s = (z + 1) / 2
//! eased toward it, the orbit's radius s x 3 + (1 - s) x 20 m. The close view is s from 0.75 up;
//! zooming out past it goes all the way to the tactical view (s = 0), zooming in from there back to
//! s = 0.75 (`view_switch`, 0x0076FBF0). Between, t = 1 - s / 0.75: the pitch goes from the close one kept to 45 degrees
//! (`update_pitch`), the pivot's height to 1.8 m, the field of view from 60 to 42.5 degrees. Tactical is 45 degrees fixed;
//! close in the pitch is the player's, from 30 to 150 degrees, and coming back in it is lerp(45, 85, s).

use super::{CLOSE_FROM, CLOSE_VIEW_ZOOM, GameCamera, MANAGER_STEP, RESET_PITCH, SUBSTEP, TACTICAL_PITCH};
use bevy::prelude::*;

/// The wheel's step a notch over MouseZoomSensitivity (0x00C0E008), and the zoom keys' notches a second over it
/// (0x00B02CD0).
pub(super) const ZOOM_STEP: f32 = 0.05;
pub(super) const ZOOM_KEY_RATE: f32 = 5.0;

impl GameCamera {
    /// `UpdatePitch` (0x0076F1B0), from the close view out: at the close view the pitch is the player's. Under it, going
    /// out, the kept pitch to 45 degrees over the band. Otherwise, at the tactical view and coming back in, the kept pitch
    /// cleared and `SetPitch(45)` with the view flag's pitch lock (0x00B1D928), which makes the orbit (0x006C2C20, mode 1)
    /// blend the pitch by the scene's zoom from that 45 to the controller's +0x20 (85, or 45 while +0x9E: the blocked view's,
    /// which Paragon's lack of the tactical sphere test never sets, #336); that pitch is what the close view goes on from.
    /// `was` is the eased zoom as the controller saw it, before this frame's ease: the view flag and so the lock are from it,
    /// while the orbit blends after the ease, so the frame that crosses into the close view still blends, to 75 at s = 0.75.
    pub(super) fn update_pitch(&mut self, was: f32) {
        if was >= CLOSE_VIEW_ZOOM {
            return;
        }
        match self.pitch_kept.filter(|_| was > -1.0) {
            Some(kept) => {
                let t = ((CLOSE_VIEW_ZOOM - was) / (CLOSE_VIEW_ZOOM + 1.0)).clamp(0.0, 1.0);
                self.pitch = kept + (TACTICAL_PITCH.to_radians() - kept) * t;
            }
            None => {
                self.pitch_kept = None;
                self.pitch = (TACTICAL_PITCH + (RESET_PITCH - TACTICAL_PITCH) * self.scene()).to_radians();
            }
        }
    }

    /// How far into the tactical blend: 0 in the close view, 1 at the tactical view.
    pub(super) fn toward_tactical(&self) -> f32 {
        (1.0 - self.scene() / CLOSE_FROM).clamp(0.0, 1.0)
    }
}

/// SetZoomLevel's value (0x00666790) becomes the controller's pending zoom.
pub(super) fn script_zoom(mut world: ResMut<crate::scripting::ScriptWorld>, mut game: ResMut<GameCamera>) {
    if let Some(zoom) = world.0.interface.camera_zoom.take() {
        game.zoom_pending = Some(zoom);
    }
}

/// `UpdateViewSwitch` (0x0076FBF0) on the eased zoom `zc` and the setting: the setting and the view flag after, and whether
/// the pitch is kept (once: it keeps only over none). Under 0.5 with the setting under 0.5 too and the flag not yet set, the
/// setting snaps to -1 (0.5 at 0x00C0DFFC); under 0.5 with the flag set and the setting off -1, it comes up to at least 0.5.
/// The flag is `zc < 0.5` (0x0076FC92). So a setting below 0.5 does nothing until the eased zoom has followed it down, and
/// a notch back up before then keeps the close view.
pub(super) fn view_switch(zc: f32, setting: f32, flag: bool) -> (f32, bool, bool) {
    if zc >= CLOSE_VIEW_ZOOM {
        (setting, false, false)
    } else if setting < CLOSE_VIEW_ZOOM && !flag {
        (-1.0, true, true)
    } else if setting > -1.0 && flag {
        (setting.max(CLOSE_VIEW_ZOOM), true, false)
    } else {
        (setting, true, false)
    }
}

/// The base update's pending zoom (0x007EEB70): each frame it moves the setting by dt, down from where it is at or over the
/// value asked for, up otherwise, and ends only past an end of the range, with the setting at that end: never at the value
/// asked for. So a value inside the range (no script asks one) is hovered about for good, the player's zoom shut out.
pub(super) fn pending_zoom(setting: f32, pending: f32, dt: f32) -> (f32, Option<f32>) {
    if pending <= setting {
        let moved = setting - dt;
        if moved < -1.0 {
            (-1.0, None)
        } else {
            (moved, Some(pending))
        }
    } else {
        let moved = setting + dt;
        if moved > 1.0 {
            (1.0, None)
        } else {
            (moved, Some(pending))
        }
    }
}

/// The scene's zoom eased toward the setting over the frame (the orbit, 0x006C2DB5-0x006C2E9A: at most the manager's 0.15 s,
/// in substeps of at most 15 ms): spd = min(spd + 20 |d| h, 2), s by min(spd h, |d|). On the -1 to 1 scale: s = (z + 1) / 2.
pub(super) fn ease_zoom(zoom: &mut f32, speed: &mut f32, goal: f32, dt: f32) {
    let dt = dt.min(MANAGER_STEP);
    let steps = (dt / SUBSTEP).ceil().max(1.0);
    let h = dt / steps;
    for _ in 0..steps as u32 {
        let d = (goal - *zoom) / 2.0;
        if d.abs() < 1e-6 {
            *zoom = goal;
            *speed = 0.0;
        } else {
            *speed = (*speed + 20.0 * d.abs() * h).min(2.0);
            *zoom += (*speed * h).min(d.abs()) * d.signum() * 2.0;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `UpdateViewSwitch` (0x0076FBF0): the setting below 0.5 waits for the eased zoom; a notch back up before then keeps the
    /// close view; under 0.5 it snaps to -1 once, and the pitch is kept; coming in, it never stops under 0.5.
    #[test]
    fn the_zoom_out_waits_for_the_eased_zoom() {
        assert_eq!(view_switch(0.9, 0.4, false), (0.4, false, false));
        assert_eq!(view_switch(0.6, 0.5, false), (0.5, false, false));
        assert_eq!(view_switch(0.49, 0.4, false), (-1.0, true, true));
        assert_eq!(view_switch(0.4, -1.0, true), (-1.0, true, false));
        assert_eq!(view_switch(-1.0, -0.9, true), (0.5, true, false));
        assert_eq!(view_switch(-0.5, 0.4, true), (0.5, true, false));
        assert_eq!(view_switch(0.2, 0.8, true), (0.8, true, false));
        assert_eq!(view_switch(0.49, 0.8, false), (0.8, true, false));
        assert_eq!(view_switch(0.5, 0.8, true), (0.8, false, false));
    }

    /// The base update's pending zoom (0x007EEB70): the way is asked afresh each frame and it ends only past an end of the
    /// range. SetZoomLevel(0), the one call in the scripts, gives -1 and ends there; a value inside the range is hovered about
    /// and never ends.
    #[test]
    fn a_scripts_zoom_stops_only_at_an_end() {
        let (mut setting, mut pending) = (1.0, Some(-1.0));
        let mut frames = 0;
        while let Some(p) = pending {
            (setting, pending) = pending_zoom(setting, p, 0.1);
            frames += 1;
            assert!(frames < 100);
        }
        assert_eq!(setting, -1.0);
        assert_eq!(pending_zoom(0.95, 1.0, 0.1), (1.0, None));
        let (mut setting, mut pending) = (0.5, Some(0.0));
        for _ in 0..100 {
            (setting, pending) = pending_zoom(setting, pending.unwrap(), 0.1);
            assert!(pending.is_some());
            assert!(setting.abs() <= 0.5 + 1e-3);
        }
        assert!(setting.abs() < 0.11);
    }

    /// `UpdatePitch` (0x0076F1B0): out, the kept pitch to 45 over the band; at the far end 45 with the kept one cleared; in,
    /// lerp(45, 85, s), which the close view takes on at 75.
    #[test]
    fn the_pitch_through_the_band() {
        let pitch = |z: f32, kept: Option<f32>| {
            let mut game = GameCamera {
                zoom: z,
                pitch_kept: kept.map(f32::to_radians),
                pitch: 60f32.to_radians(),
                ..GameCamera::default()
            };
            game.update_pitch(z);
            (game.pitch.to_degrees(), game.pitch_kept)
        };
        // Close: the player's.
        assert!((pitch(0.8, None).0 - 60.0).abs() < 1e-3);
        // Out, half through the band (z = -0.25).
        assert!((pitch(-0.25, Some(60.0)).0 - 52.5).abs() < 1e-3);
        // Far end.
        let (far, kept) = pitch(-1.0, Some(60.0));
        assert!((far - 45.0).abs() < 1e-3);
        assert_eq!(kept, None);
        // In: s = 0.5 gives 65, just under the close view about 75.
        assert!((pitch(0.0, None).0 - 65.0).abs() < 1e-3);
        assert!((pitch(0.4999, None).0 - 75.0).abs() < 1e-2);
        // The frame that crosses into the close view still blends, from the zoom after its ease (vanilla's 75.0 at rest).
        let mut game = GameCamera {
            zoom: 0.5,
            ..GameCamera::default()
        };
        game.update_pitch(0.37);
        assert!((game.pitch.to_degrees() - 75.0).abs() < 1e-3);
    }

    /// The orbit's zoom ease (0x006C2DB5): it reaches the setting, and doesn't overshoot.
    #[test]
    fn the_zoom_eases_to_the_setting() {
        for dt in [1.0 / 30.0, 1.0 / 144.0] {
            let (mut zoom, mut speed) = (1.0, 0.0);
            for _ in 0..1000 {
                let was = zoom;
                ease_zoom(&mut zoom, &mut speed, -1.0, dt);
                assert!(zoom <= was && zoom >= -1.0);
            }
            assert_eq!(zoom, -1.0);
            assert_eq!(speed, 0.0);
        }
    }
}
