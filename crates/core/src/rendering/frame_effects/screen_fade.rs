//! The game's own two effects over the whole screen (`ScreenFade`, 0x20 bytes at `CClientExoApp` +0x154), made once at
//! the start (`ScreenFade::CreateEffects` 0x0064C630) and kept to the end:
//!
//! - **The blur behind the book** (da_blurdesaturate): in the screen list from the start, off. A book screen shown fades it
//!   in, its hide fades it out from that moment, the book-back scene's close switches it off (`SetBlurState`
//!   0x0064C420, called by `DragonAgeGUISystem::SetShowBookBack` 0x0060B1A0 and `GUIBookback::Close` 0x00717090). How the
//!   picture follows `Time`, `FadeOutStart` and `FadeDirection` is the shader's (in over 0.25 s, out over 1 s).
//! - **The colour fade** (da_colorfade): on, its `Time` held, in the screen list only while its value is not 0
//!   (`SetColorFade` 0x0064C5A0). The explore mode holds a value above 0 for 2 s, then lowers it by half a unit a second
//!   to 0 (`GameModeExplore::Update` 0x00712F90). Nothing in the game raises the value, so as shipped it never shows.

use super::effect_file::EffectFiles;
use super::{EffectId, FrameEffects};

/// The blur's file (the string at 0x00B06B7C).
pub const BLUR_EFFECT: &str = "da_blurdesaturate";
/// The colour fade's file.
pub const COLOUR_FADE_EFFECT: &str = "da_colorfade";

/// How long the explore mode leaves a colour fade as it is before it lets it go (0x0071320A).
const COLOUR_FADE_HOLD: f32 = 2.0;
/// How much of the value goes each second after that.
const COLOUR_FADE_RATE: f32 = 0.5;

/// The blur's state (`ScreenFade` +0x10); a script or a save sees none of it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum BlurState {
    /// Faded in, or fading in (0).
    In,
    /// Fading out from `FadeOutStart` (1).
    Out,
    /// Switched off (2, the constructor's 0x0064C3F0).
    #[default]
    Off,
}

/// `ScreenFade`'s state.
#[derive(Clone, Debug, Default)]
pub struct ScreenFade {
    blur: Option<EffectId>,
    blur_state: BlurState,
    colour_fade: Option<EffectId>,
    /// +0x1C.
    colour_value: f32,
    /// The explore mode's count of the fade (`GameModeExplore` +0xC0, +0xC4, +0xC8): its seconds, and the value it began
    /// at; none while no fade runs.
    explore_fade: Option<(f32, f32)>,
    /// Whether a book screen was up and the book's back shown, as last followed.
    book_seen: (bool, bool),
}

impl FrameEffects {
    /// `ScreenFade::CreateEffects` 0x0064C630, once at the start (`CClientExoApp::Initialize` 0x005DB7F0). The colour fade
    /// first: its `StartColour` (0, 0, 0, 0) and `EndColour` (0, 0, 0, 1), its `TimeToFade` 1, its `Time` held, switched
    /// on, in no list; with no such file nothing more is made (0x0064C70F). Then the blur: off, added to the screen list
    /// with the sort (0x0064C9FB).
    pub fn create_screen_fade(&mut self, files: &mut dyn EffectFiles) {
        let Some(fade) = self.make(COLOUR_FADE_EFFECT, files) else {
            return;
        };
        let effect = self.effect_mut(fade);
        effect.set_vector("StartColour", [0.0, 0.0, 0.0, 0.0]);
        effect.set_vector("EndColour", [0.0, 0.0, 0.0, 1.0]);
        effect.set_value("TimeToFade", 1.0);
        effect.hold_time();
        self.set_enabled(fade, true);
        self.screen_fade.colour_fade = Some(fade);
        if let Some(blur) = self.make(BLUR_EFFECT, files) {
            self.screen.add(blur, true, |e| self.effects[&e].program().layer);
            self.screen_fade.blur = Some(blur);
        }
    }

    /// `ScreenFade::SetBlurState` 0x0064C420: to In, unless already in, the blur switched on (its start putting its time
    /// to 0 where it was off) and `FadeDirection` 0; to Out, unless already out, `FadeOutStart` the blur's time now and
    /// `FadeDirection` 1, the blur left on; to Off, unless already off, the blur switched off. The state is stored in every
    /// case, with no blur too.
    pub fn set_blur_state(&mut self, state: BlurState) {
        let was = self.screen_fade.blur_state;
        if let Some(blur) = self.screen_fade.blur
            && state != was
        {
            match state {
                BlurState::In => {
                    self.set_enabled(blur, true);
                    self.effect_mut(blur).set_value("FadeDirection", 0.0);
                }
                BlurState::Out => {
                    let effect = self.effect_mut(blur);
                    let now = effect.time();
                    effect.set_value("FadeOutStart", now);
                    effect.set_value("FadeDirection", 1.0);
                }
                BlurState::Off => self.set_enabled(blur, false),
            }
        }
        self.screen_fade.blur_state = state;
    }

    /// The blur following the interface: a book screen coming up or going is `SetShowBookBack` 0x0060B1A0 (In on a show,
    /// Out on a hide, 0x0060B1EF), the book's back going is `GUIBookback::Close` 0x00717090 (Off, 0x007170A5). The
    /// interface's state is the host's, so its changes are found here from frame to frame.
    pub fn follow_book(&mut self, book_up: bool, back_up: bool) {
        let (was_up, was_back) = self.screen_fade.book_seen;
        if book_up != was_up {
            self.set_blur_state(if book_up { BlurState::In } else { BlurState::Out });
        }
        if was_back && !back_up {
            self.set_blur_state(BlurState::Off);
        }
        self.screen_fade.book_seen = (book_up, back_up);
    }

    pub fn blur_state(&self) -> BlurState {
        self.screen_fade.blur_state
    }

    /// The blur's effect, where its file was found.
    pub fn blur(&self) -> Option<&super::effect::Effect> {
        self.screen_fade.blur.map(|id| self.effect(id))
    }

    /// `ScreenFade::SetColorFade` 0x0064C5A0: a value leaving 0 puts the colour fade in the screen list with the sort, a
    /// value coming to 0 takes it out; then its `Time` is the value, and the value is kept.
    pub fn set_colour_fade(&mut self, value: f32) {
        if let Some(fade) = self.screen_fade.colour_fade {
            let was_zero = self.screen_fade.colour_value == 0.0;
            if value == 0.0 && !was_zero {
                self.screen.remove(fade);
            } else if value != 0.0 && was_zero {
                self.screen.add(fade, true, |e| self.effects[&e].program().layer);
            }
            self.effect_mut(fade).set_value("Time", value);
        }
        self.screen_fade.colour_value = value;
    }

    /// The colour fade's value.
    pub fn colour_fade(&self) -> f32 {
        self.screen_fade.colour_value
    }

    /// `GameModeExplore::Enter` (0x0070E820, 0x0070E8DF; combat's enter 0x0076E5B0 runs it): the mode's count of the fade
    /// zeroed, its timer (+0xC0) and its flag (+0xC4), so a fade under way is held again from the enter's first frame, from
    /// the value it then has.
    pub fn explore_enter_colour_fade(&mut self) {
        self.screen_fade.explore_fade = None;
    }

    /// One frame of the explore mode's update on the colour fade (`GameModeExplore::Update` 0x00712F90, 0x0071318F to
    /// 0x00713238; combat's update is the explore mode's): a value above 0 is held until 2 s from the first frame it is seen,
    /// then lowered by half a unit a second from where it began, to 0, where the count ends.
    pub fn explore_colour_fade(&mut self, dt: f32) {
        if self.screen_fade.colour_value <= 0.0 {
            return;
        }
        let (mut seconds, start) = self
            .screen_fade
            .explore_fade
            .unwrap_or((0.0, self.screen_fade.colour_value));
        seconds += dt;
        self.screen_fade.explore_fade = Some((seconds, start));
        if seconds >= COLOUR_FADE_HOLD {
            let mut value = start - (seconds - COLOUR_FADE_HOLD) * COLOUR_FADE_RATE;
            if value < 0.0 {
                value = 0.0;
                self.screen_fade.explore_fade = None;
            }
            self.set_colour_fade(value);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::rendering::frame_effects::effect::tests::program;
    use crate::rendering::frame_effects::effect_file::{Program, Runtime};
    use crate::rendering::frame_target::SharedTargets;
    use std::sync::Arc;

    /// The two files, the colour fade's `Time` an engine value; or none at all.
    struct Files(bool);

    impl EffectFiles for Files {
        fn load_effect_file(&mut self, name: &str, _: &mut SharedTargets) -> Option<Arc<Program>> {
            if !self.0 {
                return None;
            }
            let mut file = Program::clone(&program(name, &[("FadeDirection", 0.0), ("FadeOutStart", 0.0)]));
            if name == COLOUR_FADE_EFFECT {
                file.floats = Vec::new();
                file.runtimes = vec![("Time".to_owned(), Runtime::EffectTime)];
            }
            Some(Arc::new(file))
        }
    }

    fn started() -> FrameEffects {
        let mut e = FrameEffects::default();
        e.create_screen_fade(&mut Files(true));
        e
    }

    /// `SetBlurState` 0x0064C420 asked again for the state it is in changes nothing (0x0064C48E, 0x0064C51F); with no blur
    /// it only stores the state.
    #[test]
    fn a_state_asked_again_changes_nothing() {
        let mut e = started();
        e.set_blur_state(BlurState::In);
        e.begin_frame(0.5, false);
        e.set_blur_state(BlurState::Out);
        e.begin_frame(0.5, false);
        e.set_blur_state(BlurState::Out);
        assert_eq!(
            e.blur().and_then(|b| b.float("FadeOutStart")),
            Some(0.5),
            "not taken again"
        );
        e.set_blur_state(BlurState::Off);
        e.set_blur_state(BlurState::Off);
        assert_eq!(e.blur_state(), BlurState::Off);
        let mut bare = FrameEffects::default();
        bare.create_screen_fade(&mut Files(false));
        bare.set_blur_state(BlurState::In);
        assert_eq!((bare.blur_state(), bare.blur().is_none()), (BlurState::In, true));
    }

    /// `CreateEffects` 0x0064C630: the blur in the screen list, off; the colour fade on, held, in no list.
    #[test]
    fn the_start_lists_the_blur_off_and_the_colour_fade_nowhere() {
        let e = started();
        assert!(e.screen_effect(BLUR_EFFECT).is_some_and(|b| !b.enabled()));
        assert!(e.screen_effect(COLOUR_FADE_EFFECT).is_none());
        assert!(e.running_names().is_empty());
    }

    /// `SetColorFade` 0x0064C5A0: a value leaving 0 (a negative one too, the test being against 0) lists the colour fade
    /// with its `Time` the value; one coming to 0 takes it out; between values it stays.
    #[test]
    fn the_colour_fade_is_listed_while_its_value_is_not_zero() {
        let mut e = started();
        for (value, listed) in [(0.0, false), (-0.5, true), (0.3, true), (0.0, false)] {
            e.set_colour_fade(value);
            assert_eq!(e.colour_fade(), value);
            assert_eq!(e.running_names().contains(&COLOUR_FADE_EFFECT), listed, "{value}");
        }
        e.set_colour_fade(0.5);
        e.begin_frame(1.0, false);
        let fade = e.screen_effect(COLOUR_FADE_EFFECT).expect("listed");
        assert_eq!(fade.time(), 0.5, "held: the value, not the frame's seconds");
    }

    /// `GameModeExplore::Update` 0x00712F90: a value above 0 is held 2 s, then let go at half a unit a second to 0; a new
    /// fade holds again from its start.
    #[test]
    fn the_explore_mode_lets_a_colour_fade_go_after_two_seconds() {
        let mut e = started();
        e.explore_colour_fade(1.0);
        e.set_colour_fade(0.9);
        for _ in 0..4 {
            e.explore_colour_fade(0.5);
        }
        assert_eq!(e.colour_fade(), 0.9, "held for the first 2 s");
        e.explore_colour_fade(0.5);
        assert!((e.colour_fade() - 0.65).abs() < 1e-6);
        for _ in 0..8 {
            e.explore_colour_fade(0.5);
        }
        assert_eq!(e.colour_fade(), 0.0);
        assert!(!e.running_names().contains(&COLOUR_FADE_EFFECT));
        e.set_colour_fade(0.5);
        e.explore_colour_fade(0.1);
        assert_eq!(e.colour_fade(), 0.5, "a new fade holds again");
    }

    /// `GameModeExplore::Update` 0x00712F90 (`if (v >= 2.0f)`, 0x0071320A): the frame whose count reaches exactly 2 s sets
    /// the fade from the value it began at, so a value changed during the hold is put back at that frame.
    #[test]
    fn the_explore_mode_sets_the_colour_fade_at_exactly_two_seconds() {
        let mut e = started();
        e.set_colour_fade(0.9);
        e.explore_colour_fade(1.0);
        e.set_colour_fade(0.5);
        e.explore_colour_fade(1.0);
        assert_eq!(e.colour_fade(), 0.9, "at 2 s the start's value, less nothing");
    }

    /// `GameModeExplore::Enter` 0x0070E820 (0x0070E8DF) zeroes the count of the fade: a fade under way when explore or
    /// combat is entered is held another 2 s, then let go from the value it had at the enter.
    #[test]
    fn the_explore_enter_counts_a_fade_under_way_again() {
        let mut e = started();
        e.set_colour_fade(0.9);
        e.explore_colour_fade(1.5);
        e.set_colour_fade(0.6);
        e.explore_enter_colour_fade();
        e.explore_colour_fade(1.5);
        assert_eq!(
            e.colour_fade(),
            0.6,
            "3 s since the first frame, but 1.5 s since the enter: held"
        );
        e.explore_colour_fade(1.0);
        assert!((e.colour_fade() - 0.35).abs() < 1e-6, "let go from the enter's value");
    }
}
