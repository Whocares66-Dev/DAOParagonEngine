//! The roofs' fade (`GameModeController::SetRoofFade` 0x00640250, the controller's `Math::SineFade` at +0xB0): what the
//! explore camera's controller switches as the camera goes above or below the level's roof cutoff, and a conversation or
//! a cutscene holds.

use crate::math::ease::sine_ease;

/// The roofs' fade over this long (seconds) when the cutoff's test changes.
pub const ROOF_FADE: f32 = 0.2;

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
    /// Whether the last frame was in a conversation or a cutscene, and a view's reset asked since the explore controller
    /// last ran ([`RoofFade::update`]).
    in_scene: bool,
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
            in_scene: false,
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

    /// The frame's fade, by the game's mode. `ShowRoofsForScene` (0x006403F0) is called as a conversation or a cutscene
    /// begins and as it ends, which the host sees as `scene_on` changing ([`Self::show_roofs_for_scene`]). While the scene
    /// lasts the explore controller's test is not made: `UpdateRoofFade` (0x0076F5A0) is `CameraControllerExplore::Update`'s
    /// (0x007714B0) and the reset's, and the dialog and cutscene modes' `UpdateCamera` is the base mode's (0x006942C0), the
    /// rig's update with no controller's; so the value stays the one the scene set. Out of a scene the test is followed
    /// ([`Self::follow`]: `above`, and `reset` for a view reset behind the leader). A reset asked while the scene lasts
    /// reaches the fade at the controller's next update, as the one `GameModeCutscene::Leave` (0x00692450) asks for before
    /// its `ShowRoofsForScene(true)` does.
    pub fn update(&mut self, scene_on: bool, above: bool, reset: bool, dt: f32) {
        if std::mem::replace(&mut self.in_scene, scene_on) != scene_on {
            self.show_roofs_for_scene(!scene_on);
        }
        self.reset_due |= reset;
        if !scene_on {
            let reset = std::mem::take(&mut self.reset_due);
            self.follow(above, reset, dt);
        }
    }

    /// 0x005CC4D0: the step, eased by 0x005CBC90.
    pub fn step(&mut self, dt: f32) {
        if self.length > 0.0 && self.time < self.length {
            self.time = (self.time + dt).min(self.length);
            let t = self.time / self.length;
            self.value = sine_ease(self.from, self.to, t);
        }
    }

    /// 0x0076F5A0: the fade started as the cutoff test's answer (`above`: the camera higher over the focus than the cutoff's
    /// height) changes, at once on a `reset`, then stepped.
    pub fn follow(&mut self, above: bool, reset: bool, dt: f32) {
        if above && (!self.above || reset) {
            self.start(true, if reset { 0.0 } else { ROOF_FADE });
            self.above = true;
        } else if !above && (self.above || reset) {
            self.start(false, if reset { 0.0 } else { ROOF_FADE });
            self.above = false;
        }
        self.step(dt);
    }
}
