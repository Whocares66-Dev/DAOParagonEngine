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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_roof_fade_eases_over_a_fifth_of_a_second_and_cuts_on_a_reset() {
        let mut fade = RoofFade::default();
        fade.follow(true, false, 0.1);
        assert!(fade.value > 0.0 && fade.value < 1.0);
        fade.follow(true, false, 0.2);
        assert_eq!(fade.value, 0.0);
        fade.follow(false, true, 0.0);
        assert_eq!(fade.value, 1.0);
    }

    /// `GameModeController::Update` (0x00641F90) steps the roof fade by the frame's time (`SineFade::Advance` at 0x00641FFA)
    /// and keeps the value reached (+0xD0 := +0xBC, 0x00642005): eased, halfway at half the length, at its end after it,
    /// and stepped no further.
    #[test]
    fn game_mode_controller_update_0x00641f90_steps_the_roof_fade_by_the_frame() {
        let mut fade = RoofFade::default();
        fade.start(true, 1.0);
        assert_eq!(fade.value, 1.0, "a fade with a length starts where it is");
        fade.step(0.25);
        assert!(fade.value < 1.0 && fade.value > 0.5);
        fade.step(0.25);
        assert!((fade.value - 0.5).abs() < 1e-6);
        fade.step(0.5);
        assert_eq!(fade.value, 0.0);
        fade.step(1.0);
        assert_eq!(fade.value, 0.0);
    }

    /// A fade halfway to 0 over 1 s, the camera above.
    fn halfway_down() -> RoofFade {
        let mut fade = RoofFade::default();
        fade.follow(true, false, 0.0);
        fade.start(true, 1.0);
        fade.step(0.5);
        assert!((fade.value - 0.5).abs() < 1e-6);
        fade
    }

    /// `GameModeCutscene::Enter` (0x00692980) calls `ShowRoofsForScene(false)` (the CALL at 0x006929F4): as the cut's mode
    /// begins under a fade halfway down, the roofs are shown at once with no fade left to step, and the value the fade had
    /// is the one given back as the scene ends.
    #[test]
    fn enter_0x00692980_shows_the_roofs_at_once_and_keeps_the_value_for_the_leave() {
        let mut fade = halfway_down();
        let kept = fade.value;
        fade.update(true, true, false, 0.0);
        assert_eq!(fade.value, 1.0);
        fade.step(0.25);
        assert_eq!(fade.value, 1.0, "no fade runs on");
        fade.show_roofs_for_scene(true);
        assert_eq!(fade.value, kept);
    }

    /// `ShowRoofsForScene(false)` (0x00640415-0x0064044A): the value is kept and the roofs are shown at once.
    #[test]
    fn show_roofs_for_scene_shows_the_roofs_at_once_as_a_scene_begins() {
        let mut fade = RoofFade::default();
        fade.follow(true, true, 0.0);
        assert_eq!(fade.value, 0.0);
        fade.show_roofs_for_scene(false);
        assert_eq!(fade.value, 1.0);
    }

    /// `ShowRoofsForScene(true)` (0x006403F9-0x0064040F): the value kept as the scene began is given back at once, whatever
    /// the value was in between.
    #[test]
    fn show_roofs_for_scene_gives_back_the_kept_value_as_a_scene_ends() {
        let mut fade = RoofFade::default();
        fade.follow(true, true, 0.0);
        fade.show_roofs_for_scene(false);
        fade.value = 0.7;
        fade.show_roofs_for_scene(true);
        assert_eq!(fade.value, 0.0);
        let mut fade = halfway_down();
        fade.show_roofs_for_scene(false);
        fade.show_roofs_for_scene(true);
        assert!((fade.value - 0.5).abs() < 1e-6, "{}", fade.value);
    }

    /// 0x00640435-0x0064044A: the fade is left stopped (length and time 0, +0xCC clear), so a fade under way is dropped:
    /// steps after either call leave the value where it is set.
    #[test]
    fn show_roofs_for_scene_drops_a_fade_under_way() {
        let mut fade = halfway_down();
        fade.show_roofs_for_scene(false);
        fade.step(0.25);
        assert_eq!(fade.value, 1.0);
        fade.show_roofs_for_scene(true);
        fade.step(10.0);
        assert!((fade.value - 0.5).abs() < 1e-6, "{}", fade.value);
    }

    /// The function writes no answer of the explore controller's (+0x9C): the camera still above after a restore starts no
    /// fade until the answer changes.
    #[test]
    fn show_roofs_for_scene_leaves_the_controllers_answer() {
        let mut fade = RoofFade::default();
        fade.follow(true, true, 0.0);
        fade.show_roofs_for_scene(false);
        assert!(fade.above);
        fade.show_roofs_for_scene(true);
        assert!(fade.above);
        fade.follow(true, false, 0.1);
        assert_eq!(fade.value, 0.0);
        fade.follow(false, false, 0.1);
        assert!(fade.value > 0.0 && fade.value < 1.0);
    }

    /// The callers' side (0x006913E0, 0x00692980 begin; 0x006910D0, 0x00692450 end): the roofs are shown as the scene
    /// begins, the explore controller's test (0x0076F5A0) is not made while it lasts (the dialog and cutscene modes'
    /// `UpdateCamera` is 0x006942C0), and the kept value is back at once as it ends.
    #[test]
    fn show_roofs_for_scene_is_called_at_a_scenes_edges_and_no_test_is_made_inside() {
        let mut fade = RoofFade::default();
        fade.update(false, true, true, 0.0);
        assert_eq!(fade.value, 0.0);
        fade.update(true, true, false, 0.1);
        assert_eq!(fade.value, 1.0);
        fade.update(true, false, false, 0.1);
        assert_eq!(fade.value, 1.0);
        assert!(fade.above);
        fade.update(true, false, false, 0.1);
        assert_eq!(fade.value, 1.0);
        fade.update(false, true, false, 0.1);
        assert_eq!(fade.value, 0.0);
    }

    /// `GameModeCutscene::Leave` (0x00692450) asks for the view's reset before its `ShowRoofsForScene(true)`: the reset
    /// reaches the fade at the explore controller's next update, which sets it by the test's answer at once (0x0076F5A0
    /// with `immediate`), over the value given back.
    #[test]
    fn show_roofs_for_scene_is_followed_by_a_reset_asked_in_the_scene() {
        let mut fade = RoofFade::default();
        fade.update(true, true, false, 0.0);
        fade.update(true, true, true, 0.1);
        assert_eq!(fade.value, 1.0);
        fade.update(false, true, false, 0.0);
        assert_eq!(fade.value, 0.0);
        assert!(fade.above);
    }

    /// `SineFade::Advance` (0x005CC4D0): a length of 0 or under, or NaN, never moves the fade.
    #[test]
    fn a_fade_without_a_length_does_not_advance() {
        for length in [0.0, -1.0, f32::NAN] {
            let mut fade = RoofFade::default();
            fade.start(true, length);
            fade.value = 0.5;
            fade.step(0.1);
            assert_eq!(fade.value, 0.5, "length {length}");
        }
    }

    /// `GameModeController::SetRoofFade` (0x00640250): a length above 0 leaves the value where it is and runs the fade
    /// (0x006402A9-0x006402BB); the first step moves it toward the end.
    #[test]
    fn set_roof_fade_with_a_length_keeps_the_value_and_runs() {
        let mut fade = RoofFade::default();
        fade.start(true, ROOF_FADE);
        assert_eq!(fade.value, 1.0);
        fade.step(ROOF_FADE / 2.0);
        assert!(fade.value > 0.0 && fade.value < 1.0, "{}", fade.value);
    }

    /// `SetRoofFade`: `on` heads for 0 (0x00640266), off for 1 (0x00640288).
    #[test]
    fn set_roof_fade_heads_for_0_on_and_1_off() {
        let mut fade = RoofFade::default();
        fade.start(true, ROOF_FADE);
        fade.step(ROOF_FADE);
        assert_eq!(fade.value, 0.0);
        fade.start(false, ROOF_FADE);
        fade.step(ROOF_FADE);
        assert_eq!(fade.value, 1.0);
    }

    /// `SetRoofFade` starts from the value it has now (+0xB0 = +0xBC, 0x0064025C): a fade turned round midway eases
    /// from where it stood, not from the far end.
    #[test]
    fn set_roof_fade_starts_from_the_value_now() {
        let mut fade = RoofFade::default();
        fade.start(true, 1.0);
        fade.step(0.5);
        let midway = fade.value;
        assert!((midway - 0.5).abs() < 1e-6, "{midway}");
        fade.start(false, 1.0);
        fade.step(0.0);
        assert!((fade.value - midway).abs() < 1e-6, "{}", fade.value);
        fade.step(0.5);
        assert!((fade.value - 0.75).abs() < 1e-6, "{}", fade.value);
    }

    /// `SetRoofFade` sets the elapsed time back to 0 (+0xC4, 0x00640278 and 0x0064029A): a fade started again after it
    /// ended runs its whole length again.
    #[test]
    fn set_roof_fade_restarts_the_elapsed_time() {
        let mut fade = RoofFade::default();
        fade.start(true, 1.0);
        fade.step(1.0);
        assert_eq!(fade.value, 0.0);
        fade.start(false, 1.0);
        fade.step(0.5);
        assert!((fade.value - 0.5).abs() < 1e-6, "{}", fade.value);
    }

    /// `SetRoofFade`: a length of 0 or a negative one lands the value on the end at once (0x006402CB-0x006402D1).
    #[test]
    fn set_roof_fade_without_a_length_lands_on_the_end_at_once() {
        for length in [0.0, -1.0] {
            let mut fade = RoofFade::default();
            fade.start(true, length);
            assert_eq!(fade.value, 0.0, "on, length {length}");
            fade.start(false, length);
            assert_eq!(fade.value, 1.0, "off, length {length}");
        }
    }

    /// The caller `UpdateRoofFade` (0x0076F5A0) passes a length of 0 when immediate: on a reset the fade is on its end in
    /// the same update, even with no time passed.
    #[test]
    fn update_roof_fade_on_a_reset_lands_at_once() {
        let mut fade = RoofFade::default();
        fade.follow(true, true, 0.0);
        assert_eq!(fade.value, 0.0);
    }

    /// `UpdateRoofFade` (0x0076F5BD-0x0076F5F0): with the state clear and the camera now above the cutoff, the fade is
    /// started toward 0 from the value it has, not jumped, and the state is set.
    #[test]
    fn update_roof_fade_rising_above_starts_a_fade_toward_0() {
        let mut fade = RoofFade::default();
        fade.follow(true, false, 0.0);
        assert!(fade.above);
        assert_eq!(fade.value, 1.0);
        fade.follow(true, false, ROOF_FADE);
        assert_eq!(fade.value, 0.0);
    }

    /// `UpdateRoofFade` (0x0076F5FD-0x0076F633): with the state set and the camera no longer above, the fade is started
    /// toward 1 from the value it has, and the state is cleared.
    #[test]
    fn update_roof_fade_dropping_below_starts_a_fade_toward_1() {
        let mut fade = RoofFade::default();
        fade.follow(true, true, 0.0);
        fade.follow(false, false, 0.0);
        assert!(!fade.above);
        assert_eq!(fade.value, 0.0);
        fade.follow(false, false, ROOF_FADE);
        assert_eq!(fade.value, 1.0);
    }

    /// `UpdateRoofFade` (0x0076F5C8, 0x0076F608, 0x0076F615): not immediate and the answer as the state already holds,
    /// `SetRoofFade` is not called; the value is left where it stands.
    #[test]
    fn update_roof_fade_with_the_answer_unchanged_starts_nothing() {
        let mut fade = RoofFade::default();
        fade.follow(true, true, 0.0);
        fade.value = 0.4;
        fade.follow(true, false, 0.1);
        assert!(fade.above);
        assert_eq!(fade.value, 0.4);

        let mut fade = RoofFade {
            value: 0.4,
            ..RoofFade::default()
        };
        fade.follow(false, false, 0.1);
        assert!(!fade.above);
        assert_eq!(fade.value, 0.4);
    }

    /// `UpdateRoofFade` immediate (0x0076F5B5-0x0076F5B9, 0x0076F5C6): above the cutoff, whatever the state, the value is
    /// 0 at once and the state set.
    #[test]
    fn update_roof_fade_immediate_above_lands_on_0_whatever_the_state() {
        for was_above in [false, true] {
            let mut fade = RoofFade::default();
            if was_above {
                fade.follow(true, true, 0.0);
            }
            fade.value = 0.5;
            fade.follow(true, true, 0.0);
            assert!(fade.above, "was above {was_above}");
            assert_eq!(fade.value, 0.0, "was above {was_above}");
        }
    }

    /// `UpdateRoofFade` immediate (0x0076F606, 0x0076F617-0x0076F633): not above, whatever the state, the value is 1 at
    /// once and the state cleared.
    #[test]
    fn update_roof_fade_immediate_below_lands_on_1_whatever_the_state() {
        for was_above in [false, true] {
            let mut fade = RoofFade::default();
            if was_above {
                fade.follow(true, true, 0.0);
            }
            fade.value = 0.5;
            fade.follow(false, true, 0.0);
            assert!(!fade.above, "was above {was_above}");
            assert_eq!(fade.value, 1.0, "was above {was_above}");
        }
    }

    /// `UpdateRoofFade` (0x0076F5A1): a fade started without immediate runs the 0.2 s at 0x00C0E040, its end reached at
    /// that length and not before.
    #[test]
    fn update_roof_fade_runs_over_roof_fade() {
        let mut fade = RoofFade::default();
        fade.follow(true, false, 0.0);
        fade.follow(true, false, ROOF_FADE * 0.9);
        assert!(fade.value > 0.0, "{}", fade.value);
        fade.follow(true, false, ROOF_FADE);
        assert_eq!(fade.value, 0.0);
    }

    /// `SineFade::Advance`: once the elapsed time has reached the length, a further advance changes nothing.
    #[test]
    fn a_finished_fade_does_not_advance_again() {
        let mut fade = RoofFade::default();
        fade.start(true, 0.2);
        fade.step(0.5);
        assert_eq!(fade.value, 0.0);
        fade.value = 0.3;
        fade.step(0.1);
        assert_eq!(fade.value, 0.3);
    }

    /// `SineFade::Advance`: the elapsed time grows by each dt and stops at the length (0x005CC4EE-0x005CC50F).
    #[test]
    fn a_fade_adds_up_its_steps_up_to_the_length() {
        let mut fade = RoofFade::default();
        fade.start(true, 1.0);
        fade.step(0.25);
        fade.step(0.25);
        assert!((fade.value - 0.5).abs() < 1e-6, "{}", fade.value);
        fade.step(10.0);
        assert_eq!(fade.value, 0.0);
    }

    /// `SineFade::Advance` through `SineEase` (0x005CBC90): from + (to - from)(sin(pi t - pi/2) + 1)/2, t elapsed over
    /// length: the start at t 0, the midpoint at a half, slower than a line early on.
    #[test]
    fn a_fade_follows_the_sine_ease() {
        let mut fade = RoofFade::default();
        fade.start(true, 2.0);
        fade.step(0.0);
        assert!((fade.value - 1.0).abs() < 1e-6, "{}", fade.value);
        fade.step(0.5);
        let expected = 1.0 - (1.0 - std::f32::consts::FRAC_1_SQRT_2) / 2.0;
        assert!((fade.value - expected).abs() < 1e-6, "{}", fade.value);
        assert!(fade.value > 0.75);
        fade.step(0.5);
        assert!((fade.value - 0.5).abs() < 1e-6, "{}", fade.value);
    }

    /// `SineFade::Advance`: the step that reaches the length lands on `to` exactly and ends the fade (0x005CC523-0x005CC533);
    /// one short of it keeps going.
    #[test]
    fn a_fade_lands_on_its_end_and_stops() {
        let mut fade = RoofFade {
            value: 0.25,
            ..RoofFade::default()
        };
        fade.start(false, 0.2);
        fade.step(0.1);
        let midway = fade.value;
        assert!(midway > 0.25 && midway < 1.0);
        fade.step(0.15);
        assert_eq!(fade.value, 1.0);
        fade.value = 0.6;
        fade.step(0.1);
        assert_eq!(fade.value, 0.6);
    }

    /// `ResetBehind` (PUSH 0x1 at 0x00771015 -> `UpdateRoofFade` 0x0076F5A0): with the reset the fade lands on the test's
    /// answer at once, a fade under way toward it included, rather than over [`ROOF_FADE`].
    #[test]
    fn reset_behind_0x00770ff0_sets_the_roof_fade_at_once() {
        let mut fade = RoofFade::default();
        fade.follow(true, false, ROOF_FADE / 4.0);
        assert!(fade.value > 0.0 && fade.value < 1.0, "{}", fade.value);
        fade.follow(true, true, 0.0);
        assert_eq!(fade.value, 0.0);
        let mut fade = RoofFade::default();
        fade.follow(false, true, 0.0);
        assert_eq!(fade.value, 1.0);
        fade.follow(true, true, 0.0);
        assert_eq!(fade.value, 0.0);
    }

    /// `CameraControllerExplore::Update` (PUSH 0 at 0x00771513): its `UpdateRoofFade` is not immediate: a change of the
    /// cutoff test's answer starts a fade over [`ROOF_FADE`] (0x00C0E040), which leaves the value where it was, passes
    /// between the ends and lands once the length has run.
    #[test]
    fn camera_controller_explore_update_0x007714b0_fades_the_roofs_over_the_fades_length() {
        let mut fade = RoofFade::default();
        fade.follow(true, false, 0.0);
        assert_eq!(fade.value, 1.0);
        fade.follow(true, false, ROOF_FADE / 2.0);
        assert!(fade.value > 0.0 && fade.value < 1.0, "{}", fade.value);
        fade.follow(true, false, ROOF_FADE / 2.0);
        assert_eq!(fade.value, 0.0);
    }

    /// `UpdateRoofFade` (0x0076F5BD, 0x0076F5FD) from the update: with the test's answer as last set (+0x9C) no new fade
    /// starts, so a fade under way runs on from where it is and lands on time.
    #[test]
    fn camera_controller_explore_update_0x007714b0_an_unchanged_answer_starts_no_fade() {
        let mut fade = RoofFade::default();
        fade.follow(true, false, ROOF_FADE / 2.0);
        let half = fade.value;
        fade.follow(true, false, 0.0);
        assert_eq!(fade.value, half);
        fade.follow(true, false, ROOF_FADE / 2.0);
        assert_eq!(fade.value, 0.0);
    }
}
