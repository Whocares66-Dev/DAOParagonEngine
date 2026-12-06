//! The mouse's hold on the camera (`CameraControllerBase::ReadInput` 0x007EDC60, its +0x10 latch and +0x18 travel): the
//! act button (input 14, `CameraControlMode`) or the middle button (input 16, `CameraPanMode`) held. The middle button,
//! or both buttons together (input 6, `LookAndRunForward`), latch at once (0x007EDE74); the act button alone once its
//! travel passes `DelayCameraLookOffset` (0x007EDF31); with neither held the latch goes (0x007EE00E; the travel of a
//! press that never latched stays, 0x007EE008). Latched, the act button turns the camera and the middle one alone pans
//! the tactical view. The latch is read once a frame by the base update and, in the tactical view at -1 with the party
//! in view, again by `TacticalStep` (0x00771060; [`crate::camera::Told::read_again`]).

/// The mouse travel, in mickeys summed over x and y with their signs, that makes a held act button an orbit
/// (`DelayCameraLookOffset`, ClientOptions +0x634: its default the float at 0x00ADEBCC, `FLD` at 0x006F904D in DebugOptions'
/// registration 0x006F8A80; read at 0x007EDE37 and made a whole number at 0x007EDE42; latched past it either way,
/// 0x007EDF31-0x007EDF43).
pub const LATCH_TRAVEL: f32 = 30.0;

/// The latch (+0x10) and the mickeys moved by the act button's presses since the last latch, x and y summed with their
/// signs (+0x18): a latch clears the travel, and so does a latch's end, but not the release of a press that never
/// latched.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct LookLatch {
    pub latched: bool,
    pub travel: f32,
}

impl LookLatch {
    /// The latch of `CameraControllerBase::ReadInput` (0x007EDC60, +0x10 and its travel +0x18) for the frame. Latched, it
    /// and its travel go once neither the act button (`look`, input 14) nor the middle one (`pan`, input 16) is held
    /// (0x007EE030). Unlatched with neither held, nothing is written (0x007EE008 jumps past it all): the travel of a
    /// press let go before it latched stays, and the next press adds to it. Unlatched with one held, the middle button
    /// or both buttons (`both`, input 6 `LookAndRunForward`) latch at once (0x007EDE74); the act button alone adds the
    /// frame's whole mickeys `delta`, x and y with their signs (y not in the tactical view: the controller's
    /// `IsTacticalView` at 0x007EDEBF), and latches once the travel is past [`LATCH_TRAVEL`] either way
    /// (0x007EDF31-0x007EDF43). Latching clears the travel (0x007EDF4D).
    ///
    /// Left: the latch by time (0x007EDE05, `DelayCameraLookTime` ClientOptions +0x624 against the held seconds +0x14) is
    /// never taken, the option being 0 (DebugOptions' registration 0x006F8A80), so the seconds are not kept; input 13's
    /// mickeys (0x007EDEE6-0x007EDF17) are never added, input 15 being bound to the act button with any modifiers
    /// (input/tables.rs's registrations), so it is down whenever input 14 is.
    pub fn read_input(&mut self, look: bool, pan: bool, both: bool, tactical: bool, delta: [f32; 2]) {
        if !look && !pan {
            if self.latched {
                self.latched = false;
                self.travel = 0.0;
            }
        } else if !self.latched {
            if pan || both {
                self.latched = true;
            } else {
                let y = if tactical { 0.0 } else { delta[1].round() };
                self.travel += delta[0].round() + y;
                self.latched = self.travel.abs() > LATCH_TRAVEL;
            }
            if self.latched {
                self.travel = 0.0;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `CameraControllerBase::ReadInput` (0x007EDC60, 0x007EDE74, 0x007EDF41): unlatched, the middle button or both buttons
    /// (input 6) latch at once, and the travel is cleared.
    #[test]
    fn read_input_latches_the_middle_button_or_both_buttons_at_once() {
        let mut latch = LookLatch::default();
        latch.read_input(false, true, false, false, [0.0; 2]);
        assert!(latch.latched);
        let mut latch = LookLatch::default();
        latch.read_input(true, false, false, false, [10.0, 0.0]);
        assert!(!latch.latched);
        latch.read_input(true, false, true, false, [0.0; 2]);
        assert!(latch.latched);
        assert_eq!(latch.travel, 0.0);
    }

    /// `ReadInput` (0x007EDEB7, 0x007EDEDE, 0x007EDF31-0x007EDF4D): the act button alone adds the frame's whole mickeys, x
    /// and y with their signs, and latches once the travel is past `DelayCameraLookOffset` either way, not at it; the
    /// latch clears the travel.
    #[test]
    fn read_input_latches_the_act_button_past_its_travel_either_way() {
        // 20 right and 10 down is exactly the offset, not past it; one more latches.
        let mut latch = LookLatch::default();
        latch.read_input(true, false, false, false, [20.0, 10.0]);
        assert_eq!(latch.travel, LATCH_TRAVEL);
        assert!(!latch.latched);
        latch.read_input(true, false, false, false, [1.0, 0.0]);
        assert!(latch.latched);
        assert_eq!(latch.travel, 0.0);
        // The other way: 30 left does not latch, one more up does.
        let mut latch = LookLatch::default();
        latch.read_input(true, false, false, false, [-30.0, 0.0]);
        assert!(!latch.latched);
        latch.read_input(true, false, false, false, [0.0, -1.0]);
        assert!(latch.latched);
        // Right and up cancel with their signs.
        let mut latch = LookLatch::default();
        latch.read_input(true, false, false, false, [40.0, -40.0]);
        assert!(!latch.latched);
        assert_eq!(latch.travel, 0.0);
        // Whole mickeys: a part of one adds nothing.
        latch.read_input(true, false, false, false, [0.4, 0.0]);
        assert_eq!(latch.travel, 0.0);
    }

    /// `ReadInput` (0x007EDEC3): in the tactical view the mouse's y adds nothing to the travel, its x still does.
    #[test]
    fn read_input_adds_no_vertical_travel_in_the_tactical_view() {
        let mut latch = LookLatch::default();
        latch.read_input(true, false, false, true, [0.0, 100.0]);
        assert!(!latch.latched);
        assert_eq!(latch.travel, 0.0);
        latch.read_input(true, false, false, true, [31.0, 100.0]);
        assert!(latch.latched);
    }

    /// `ReadInput` (0x007EE00E-0x007EE03A): latched, the latch goes only with neither button held; a latched press
    /// holds whatever the mouse does.
    #[test]
    fn read_input_drops_the_latch_with_neither_button_held() {
        let mut latch = LookLatch::default();
        latch.read_input(true, false, false, false, [31.0, 0.0]);
        assert!(latch.latched);
        latch.read_input(true, false, false, false, [-100.0, 0.0]);
        assert!(latch.latched);
        // The act button let go with the middle one held: still latched.
        latch.read_input(false, true, false, false, [0.0; 2]);
        assert!(latch.latched);
        latch.read_input(false, false, false, false, [0.0; 2]);
        assert!(!latch.latched);
        assert_eq!(latch.travel, 0.0);
    }

    /// `ReadInput` (0x007EDC60) is called twice a frame in the tactical view, by the base update and by `TacticalStep`
    /// (0x00771060), each adding the frame's x mickeys to the unlatched travel: 16 mickeys moved in one frame latch
    /// there, where a single read needs more than [`LATCH_TRAVEL`].
    #[test]
    fn read_input_twice_a_frame_counts_the_frames_mickeys_twice() {
        let mut once = LookLatch::default();
        once.read_input(true, false, false, true, [16.0, 0.0]);
        assert!(!once.latched);
        let mut twice = LookLatch::default();
        twice.read_input(true, false, false, true, [16.0, 0.0]);
        assert!(!twice.latched);
        twice.read_input(true, false, false, true, [16.0, 0.0]);
        assert!(twice.latched);
    }

    /// `ReadInput` (0x007EE005-0x007EE008): unlatched with neither button held nothing is written, so the travel of a
    /// press let go before it latched stays and the next press adds to it.
    #[test]
    fn read_input_keeps_the_travel_of_a_press_that_never_latched() {
        let mut latch = LookLatch::default();
        latch.read_input(true, false, false, false, [20.0, 0.0]);
        // Released: the frame's motion is not added, and nothing is cleared.
        latch.read_input(false, false, false, false, [50.0, 0.0]);
        assert!(!latch.latched);
        assert_eq!(latch.travel, 20.0);
        // The next press needs only 11 more.
        latch.read_input(true, false, false, false, [11.0, 0.0]);
        assert!(latch.latched);
    }
}
