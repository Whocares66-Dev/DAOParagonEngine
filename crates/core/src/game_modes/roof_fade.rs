//! The roofs' fade (`GameModeController::SetRoofFade` 0x00640250, the controller's `Math::SineFade` at +0xB0): what the
//! explore camera's controller switches as the camera goes above or below the level's roof cutoff, and a conversation or
//! a cutscene holds.

use crate::math::ease::sine_ease;

/// The roofs' fade over this long (seconds) when the cutoff's test changes.
pub const ROOF_FADE: f32 = 0.2;

/// `GameModeController::ShowRoofsForScene` (0x006403F0) called by a scene mode, told to the host that holds the fade
/// ([`RoofFade::show_roofs_for_scene`]): `restore` false as a conversation begins (`GameModeDialog::BeginConversation`
/// 0x006913E0, at the first line it shows) and as a cutscene is entered (`GameModeCutscene::Enter` 0x00692980 at
/// 0x006929F4); true as a conversation that began is left (`GameModeDialog::Leave` 0x006910D0, under its `began` byte) and
/// as a cutscene is left (`GameModeCutscene::Leave` 0x00692450, after its end script and its camera reset).
#[derive(Debug, Clone, Copy, PartialEq, Eq, bevy_ecs::message::Message)]
pub struct ShowRoofsForScene {
    pub restore: bool,
}

/// The game-mode controller's roof fade (+0xB0) and the controller's state of it (+0x9C), and the value last given the
/// cut-away meshes.
#[derive(Clone, Debug)]
pub struct RoofFade {
    pub above: bool,
    pub value: f32,
    from: f32,
    to: f32,
    length: f32,
    time: f32,
    /// The value kept while a conversation or a cutscene shows the roofs (+0xC0), given back as it ends
    /// ([`RoofFade::show_roofs_for_scene`]).
    saved: f32,
    /// A view's reset asked since the explore controller last ran ([`RoofFade::update`]).
    reset_due: bool,
    pub shown: f32,
}

impl Default for RoofFade {
    fn default() -> Self {
        Self {
            above: false,
            value: 1.0,
            from: 1.0,
            to: 1.0,
            length: 0.0,
            time: 0.0,
            saved: 1.0,
            reset_due: false,
            shown: 1.0,
        }
    }
}

impl RoofFade {
    /// The fade let go (another camera shows), keeping the value last given the meshes.
    pub fn released(shown: f32) -> Self {
        Self {
            shown,
            ..Self::default()
        }
    }

    /// `GameModeController::SetRoofFade` (0x00640250): from the value now toward 0 (`above`) or 1 over `length`, the
    /// elapsed time 0. A length above 0 leaves the value where it is and runs the fade; one of 0 or under lands on the
    /// end at once and runs nothing (0x006402A4-0x006402D1).
    ///
    /// Left: a NaN length, which the exe's `TEST AH,0x5` / `JP` at 0x006402A4 sends the way of 0. Its one caller
    /// (`UpdateRoofFade`, 0x0076F5A0) passes only 0 or the 0.2 s at 0x00C0E040 ([`ROOF_FADE`]). Left too: the
    /// immediate flag at +0xD4 (0x006402C2, 0x006402DB), which only makes `SetCutoff` (0x004670C0) push an unchanged
    /// value to the cut-away meshes again; and the running byte +0xCC (0x006402BB, 0x006402CB), which [`Self::step`]
    /// reads off `length` and `time` instead.
    pub fn start(&mut self, above: bool, length: f32) {
        self.from = self.value;
        self.to = if above { 0.0 } else { 1.0 };
        self.length = length;
        self.time = 0.0;
        if length <= 0.0 {
            self.value = self.to;
        }
    }

    /// `GameModeController::ShowRoofsForScene` (0x006403F0), the roofs' side: as a conversation or a cutscene begins
    /// (`GameModeDialog::BeginConversation` 0x006913E0, `GameModeCutscene::Enter` 0x00692980: `restore` false) the value
    /// is kept (+0xC0) and the roofs shown at once (1); as it ends (`GameModeDialog::Leave` 0x006910D0,
    /// `GameModeCutscene::Leave` 0x00692450: `restore` true) the kept value is given back at once. Either way the fade
    /// runs from the value it had (+0xB0) to the new one (+0xB4) over no time (+0xB8 and +0xC4 0), stopped (+0xCC clear),
    /// so a fade under way is dropped; the controller's own answer (`above`, its +0x9C) is left as it is.
    pub fn show_roofs_for_scene(&mut self, restore: bool) {
        let to = if restore {
            self.saved
        } else {
            self.saved = self.value;
            1.0
        };
        self.from = self.value;
        self.to = to;
        self.length = 0.0;
        self.time = 0.0;
        self.value = to;
    }

    /// The frame's fade (`GameModeController::Update` 0x00641F90: the mode's update, then the fade advanced,
    /// 0x00641FFA). Where the explore camera's controller ran (`explore`: explore and combat, whose `UpdateCamera`
    /// 0x0070B6C0 alone calls `CameraControllerExplore::Update` 0x007714B0) its tests are followed in its order: a
    /// reset's (`ResetBehind` 0x00770FF0's `UpdateRoofFade(true)`: `reset`, the answer for the camera before the
    /// reset), then the frame's (`UpdateRoofFade(false)` after `ApplyOrbit`: `above`), each by [`Self::follow`]. In any
    /// other mode the fade only advances, so a conversation's or a cut's value, set at once by
    /// [`Self::show_roofs_for_scene`], stays; a reset asked meanwhile reaches the fade at the controller's next run,
    /// tested then, as the one `GameModeCutscene::Leave` (0x00692450) asks for before its `ShowRoofsForScene(true)`
    /// does.
    pub fn update(&mut self, explore: bool, above: Option<bool>, reset: Option<bool>, dt: f32) {
        if explore {
            let waited = std::mem::take(&mut self.reset_due);
            if let Some(at_reset) = reset.or(above.filter(|_| waited)) {
                self.follow(at_reset, true);
            }
            if let Some(above) = above {
                self.follow(above, false);
            }
        } else {
            self.reset_due |= reset.is_some();
        }
        self.step(dt);
    }

    /// 0x005CC4D0: the step, eased by 0x005CBC90.
    pub fn step(&mut self, dt: f32) {
        if self.length > 0.0 && self.time < self.length {
            self.time = (self.time + dt).min(self.length);
            let t = self.time / self.length;
            self.value = sine_ease(self.from, self.to, t);
        }
    }

    /// `UpdateRoofFade` (0x0076F5A0): the fade started over [`ROOF_FADE`] as the cutoff test's answer (`above`: the
    /// camera higher over the focus than the cutoff's height) changes, or set at once to the answer whatever it was
    /// where `immediate` (a reset's).
    pub fn follow(&mut self, above: bool, immediate: bool) {
        let length = if immediate { 0.0 } else { ROOF_FADE };
        if above && (!self.above || immediate) {
            self.start(true, length);
            self.above = true;
        } else if !above && (self.above || immediate) {
            self.start(false, length);
            self.above = false;
        }
    }
}
