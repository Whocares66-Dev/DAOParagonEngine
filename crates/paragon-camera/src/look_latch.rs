//! The mouse's hold on the camera (`CameraControllerBase::ReadInput` 0x007EDC60, its +0x10 latch and +0x18 travel): the
//! act button (input 14, `CameraControlMode`) or the middle button (input 16, `CameraPanMode`) held. The middle button,
//! or both buttons together (input 6, `LookAndRunForward`), latch at once (0x007EDE74); the act button alone once its
//! travel passes `DelayCameraLookOffset` (0x007EDF31); with neither held the latch goes (0x007EE00E; the travel of a
//! press that never latched stays, 0x007EE008). Latched, the act button turns the camera and the middle one alone pans
//! the tactical view. The latch is read once a frame by the base update and, in the tactical view at -1 with the party
//! in view, again by `TacticalStep` (0x00771060; [`crate::Told::read_again`]).

/// The mouse travel, in mickeys summed over x and y with their signs, that makes a held act button an orbit
/// (`DelayCameraLookOffset`, ClientOptions +0x634: its default the float at 0x00ADEBCC, `FLD` at 0x006F904D in
/// DebugOptions' registration 0x006F8A80; read at 0x007EDE37 and made a whole number at 0x007EDE42; latched past it
/// either way, 0x007EDF31-0x007EDF43).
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
    /// Part of The latch of `CameraControllerBase::ReadInput` (0x007EDC60, +0x10 and its travel +0x18) for the frame.
    /// Latched, it and its travel go once neither the act button (`look`, input 14) nor the middle one (`pan`, input
    /// 16) is held (0x007EE030). Unlatched with neither held, nothing is written (0x007EE008 jumps past it all): the
    /// travel of a press let go before it latched stays, and the next press adds to it. Unlatched with one held, the
    /// middle button or both buttons (`both`, input 6 `LookAndRunForward`) latch at once (0x007EDE74); the act button
    /// alone adds the frame's whole mickeys `delta`, x and y with their signs (y not in the tactical view: the
    /// controller's `IsTacticalView` at 0x007EDEBF), and latches once the travel is past [`LATCH_TRAVEL`] either way
    /// (0x007EDF31-0x007EDF43). Latching clears the travel (0x007EDF4D).
    ///
    /// Left: the latch by time (0x007EDE05, `DelayCameraLookTime` ClientOptions +0x624 against the held seconds +0x14)
    /// is never taken, the option being 0 (DebugOptions' registration 0x006F8A80), so the seconds are not kept; input
    /// 13's mickeys (0x007EDEE6-0x007EDF17) are never added, input 15 being bound to the act button with any modifiers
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
